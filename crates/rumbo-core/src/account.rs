//! Connecting to GitHub to list the person's repositories and
//! organizations, so they can pick one to clone.
//!
//! Two ways, in this order:
//! 1. `gh`, when it is installed and logged in to github.com. Rumbo keeps
//!    nothing: `gh` owns the login, and the lists come from `gh api`.
//! 2. A token, from GitHub's browser sign-in (the device flow, when Rumbo has
//!    an OAuth App client ID) or pasted by the person. It is kept only in the
//!    system's credential store (Windows Credential Manager, macOS Keychain,
//!    Secret Service) and the lists come from api.github.com.
//!
//! Nothing here runs unless the person connects or opens the list.

use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::forge::{Kind, Runner, ToolStatus, parse_time, tool_status};

pub const HOST: &str = "github.com";
const API: &str = "https://api.github.com";
/// Where to create a token with the scopes Rumbo needs.
pub const TOKEN_URL: &str =
    "https://github.com/settings/tokens/new?scopes=repo,read:org&description=Rumbo";
/// The OAuth App used for the browser sign-in without `gh`. Not a secret.
/// Set at build time; without it the browser sign-in is not offered.
pub const CLIENT_ID: Option<&str> = option_env!("RUMBO_GITHUB_CLIENT_ID");
const SCOPES: &str = "repo read:org";
/// Credential store entry: service and user name.
const STORE: (&str, &str) = ("rumbo", "github.com");
/// Pages of 100 read at most per list.
const MAX_PAGES: usize = 10;

/// How Rumbo reaches GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Via {
    Gh,
    Token(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub login: String,
    pub via: Via,
    /// `gh` signed in with a fine-grained token, which only reaches the
    /// owner and repositories chosen when it was made: organizations can be
    /// missing. Signing in again in the browser fixes it.
    pub limited: bool,
}

/// What can connect right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub gh_installed: bool,
    pub account: Option<Account>,
}

/// A repository of the person or of one of their organizations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoInfo {
    /// `owner/name`.
    pub full_name: String,
    pub name: String,
    pub owner: String,
    pub description: String,
    pub private: bool,
    pub fork: bool,
    pub archived: bool,
    pub clone_url: String,
    /// Last push, in seconds since 1970.
    pub pushed: Option<u64>,
}

/// Whose repositories to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// The person's own and the ones they collaborate on.
    Me,
    Org(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountError {
    /// GitHub refused the login (a revoked or expired token).
    Unauthorized,
    /// GitHub could not be reached.
    Network(String),
    /// The credential store could not be used.
    Store(String),
    /// The person did not allow access, or the code expired.
    Denied,
    Other(String),
}

impl std::fmt::Display for AccountError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AccountError::Unauthorized => f.write_str("unauthorized"),
            AccountError::Denied => f.write_str("denied"),
            AccountError::Network(e) | AccountError::Store(e) | AccountError::Other(e) => {
                f.write_str(e)
            }
        }
    }
}

fn work_dir() -> PathBuf {
    std::env::temp_dir()
}

// The connection.

/// Who is connected, checking `gh` first, then the stored token. Reads the
/// token from the credential store; checks it with GitHub only when it is
/// first saved.
pub fn connection() -> Connection {
    connection_with(&Runner::from_env())
}

pub fn connection_with(runner: &Runner) -> Connection {
    let status = tool_status(runner, &work_dir(), Kind::GitHub);
    let gh_installed = !matches!(status, ToolStatus::Missing);
    if let ToolStatus::Installed(hosts) = &status
        && let Some(login) = hosts
            .iter()
            .find(|h| h.host == HOST && h.ok)
            .and_then(|h| h.login.clone())
    {
        return Connection {
            gh_installed,
            account: Some(Account {
                login,
                via: Via::Gh,
                limited: gh_token_is_fine_grained(runner),
            }),
        };
    }
    // The fake never touches the real credential store.
    let account = match runner {
        Runner::Real => stored_token().and_then(|token| {
            let login = stored_login()?;
            Some(Account {
                login,
                via: Via::Token(token),
                limited: false,
            })
        }),
        Runner::Fake(_) => None,
    };
    Connection {
        gh_installed,
        account,
    }
}

/// Whether `gh`'s login for github.com is a fine-grained token. `gh auth
/// status` shows only the token's prefix (`github_pat_****`); Rumbo never
/// reads the token itself.
fn gh_token_is_fine_grained(runner: &Runner) -> bool {
    runner
        .run(
            Kind::GitHub,
            &work_dir(),
            &["auth", "status", "--hostname", HOST].map(String::from),
        )
        .is_ok_and(|out| token_line_is_fine_grained(&format!("{}\n{}", out.stdout, out.stderr)))
}

fn token_line_is_fine_grained(status: &str) -> bool {
    status.lines().any(|l| {
        l.trim_start_matches([' ', '-'])
            .starts_with("Token: github_pat_")
    })
}

fn entry(user: &str) -> Result<keyring::Entry, AccountError> {
    keyring::Entry::new(STORE.0, user).map_err(|e| AccountError::Store(e.to_string()))
}

fn stored_token() -> Option<String> {
    entry(STORE.1).ok()?.get_password().ok()
}

fn stored_login() -> Option<String> {
    entry(&format!("{}:login", STORE.1))
        .ok()?
        .get_password()
        .ok()
}

/// Checks a token with GitHub and keeps it in the credential store.
pub fn save_token(token: &str) -> Result<Account, AccountError> {
    let token = token.trim().to_string();
    if token.is_empty() {
        return Err(AccountError::Unauthorized);
    }
    let user = http_get(&token, &format!("{API}/user"))?.0;
    let login = user
        .get("login")
        .and_then(Value::as_str)
        .ok_or_else(|| AccountError::Other("GitHub did not say who you are".into()))?
        .to_string();
    let store = |user: &str, value: &str| {
        entry(user)?
            .set_password(value)
            .map_err(|e| AccountError::Store(e.to_string()))
    };
    store(STORE.1, &token)?;
    store(&format!("{}:login", STORE.1), &login)?;
    Ok(Account {
        login,
        via: Via::Token(token),
        limited: false,
    })
}

/// Removes the stored token (a `gh` login is left alone: it is `gh`'s).
pub fn forget_token() -> Result<(), AccountError> {
    for user in [STORE.1.to_string(), format!("{}:login", STORE.1)] {
        match entry(&user)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(AccountError::Store(e.to_string())),
        }
    }
    Ok(())
}

// Signing in with `gh`.

/// Finds the one-time code `gh auth login --web` prints: `ABCD-1234`.
pub fn code_in(line: &str) -> Option<String> {
    line.split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .find(|w| {
            let b = w.as_bytes();
            b.len() == 9
                && b[4] == b'-'
                && w.chars()
                    .filter(|c| *c != '-')
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        })
        .map(str::to_string)
}

/// Runs `gh auth login --web` for github.com. `on_code` receives the
/// one-time code to type at <https://github.com/login/device>. Returns when
/// `gh` finishes, or kills it when `cancel` is set.
pub fn gh_login(cancel: &AtomicBool, on_code: &(dyn Fn(String) + Sync)) -> Result<(), String> {
    let mut cmd = Command::new("gh");
    cmd.args([
        "auth",
        "login",
        "--web",
        "--hostname",
        HOST,
        "--git-protocol",
        "https",
        "--clipboard=false",
    ])
    .current_dir(work_dir())
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .env("GH_NO_UPDATE_NOTIFIER", "1")
    .env("NO_COLOR", "1")
    .env("GH_SPINNER_DISABLED", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let stderr = child.stderr.take().expect("stderr is piped");
    let lines = std::thread::scope(|scope| {
        let reader = scope.spawn(|| {
            let mut seen = Vec::new();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(code) = code_in(&line) {
                    on_code(code);
                }
                seen.push(line);
            }
            seen
        });
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
            }
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
        reader.join().unwrap_or_default()
    });
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else if cancel.load(Ordering::Relaxed) {
        Err("cancelled".into())
    } else {
        Err(lines.join("\n"))
    }
}

// Signing in with the browser, without `gh` (device flow).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCode {
    pub user_code: String,
    pub verification_uri: String,
    device_code: String,
    interval: u64,
    expires_in: u64,
}

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(concat!("Rumbo/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn net(e: ureq::Error) -> AccountError {
    AccountError::Network(e.to_string())
}

fn post_form(url: &str, form: &[(&str, &str)]) -> Result<Value, AccountError> {
    let mut response = agent()
        .post(url)
        .header("Accept", "application/json")
        .send_form(form.iter().copied())
        .map_err(net)?;
    let text = response.body_mut().read_to_string().map_err(net)?;
    serde_json::from_str(&text).map_err(|e| AccountError::Other(e.to_string()))
}

/// Asks GitHub for a code the person types in the browser.
pub fn device_start() -> Result<DeviceCode, AccountError> {
    let client_id = CLIENT_ID.ok_or_else(|| AccountError::Other("no client id".into()))?;
    let v = post_form(
        "https://github.com/login/device/code",
        &[("client_id", client_id), ("scope", SCOPES)],
    )?;
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    Ok(DeviceCode {
        user_code: text("user_code").ok_or(AccountError::Other(v.to_string()))?,
        verification_uri: text("verification_uri")
            .unwrap_or_else(|| "https://github.com/login/device".into()),
        device_code: text("device_code").ok_or(AccountError::Other(v.to_string()))?,
        interval: v.get("interval").and_then(Value::as_u64).unwrap_or(5),
        expires_in: v.get("expires_in").and_then(Value::as_u64).unwrap_or(900),
    })
}

/// Waits until the person allows access in the browser, then keeps the
/// token like [`save_token`].
pub fn device_wait(code: &DeviceCode, cancel: &AtomicBool) -> Result<Account, AccountError> {
    let client_id = CLIENT_ID.ok_or_else(|| AccountError::Other("no client id".into()))?;
    let deadline = Instant::now() + Duration::from_secs(code.expires_in);
    let mut interval = code.interval.max(1);
    while Instant::now() < deadline {
        for _ in 0..interval * 5 {
            if cancel.load(Ordering::Relaxed) {
                return Err(AccountError::Denied);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let v = post_form(
            "https://github.com/login/oauth/access_token",
            &[
                ("client_id", client_id),
                ("device_code", &code.device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )?;
        if let Some(token) = v.get("access_token").and_then(Value::as_str) {
            return save_token(token);
        }
        match v.get("error").and_then(Value::as_str) {
            Some("authorization_pending") => {}
            Some("slow_down") => interval += 5,
            Some("expired_token" | "access_denied") => return Err(AccountError::Denied),
            _ => return Err(AccountError::Other(v.to_string())),
        }
    }
    Err(AccountError::Denied)
}

// Lists.

/// GETs `url` with the token: the JSON and the next page's address.
fn http_get(token: &str, url: &str) -> Result<(Value, Option<String>), AccountError> {
    let mut response = agent()
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("Authorization", &format!("Bearer {token}"))
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(net)?;
    let status = response.status().as_u16();
    let next = response
        .headers()
        .get("link")
        .and_then(|l| l.to_str().ok())
        .and_then(next_link);
    let text = response.body_mut().read_to_string().map_err(net)?;
    match status {
        200..=299 => serde_json::from_str(&text)
            .map(|v| (v, next))
            .map_err(|e| AccountError::Other(e.to_string())),
        401 => Err(AccountError::Unauthorized),
        _ => Err(AccountError::Other(format!(
            "GitHub answered {status}: {text}"
        ))),
    }
}

/// The `rel="next"` address of a `Link` header.
fn next_link(header: &str) -> Option<String> {
    header.split(',').find_map(|part| {
        let (url, rel) = part.split_once(';')?;
        rel.contains("rel=\"next\"").then(|| {
            url.trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_string()
        })
    })
}

/// Items of every page of an API list (at most [`MAX_PAGES`]).
fn api_list(account: &Account, runner: &Runner, path: &str) -> Result<Vec<Value>, AccountError> {
    let sep = if path.contains('?') { '&' } else { '?' };
    let path = format!("{path}{sep}per_page=100");
    match &account.via {
        Via::Gh => {
            let out = runner
                .run(
                    Kind::GitHub,
                    &work_dir(),
                    &["api".to_string(), "--paginate".to_string(), path],
                )
                .map_err(AccountError::Other)?;
            if !out.success {
                let text = out.combined();
                return Err(if text.contains("401") {
                    AccountError::Unauthorized
                } else if crate::problem::explain(&text) == crate::problem::Problem::Network {
                    AccountError::Network(text)
                } else {
                    AccountError::Other(text)
                });
            }
            Ok(json_stream(&out.stdout))
        }
        Via::Token(token) => {
            let mut items = Vec::new();
            let mut url = Some(format!("{API}/{path}"));
            for _ in 0..MAX_PAGES {
                let Some(u) = url.take() else { break };
                let (value, next) = http_get(token, &u)?;
                items.extend(value.as_array().cloned().unwrap_or_default());
                url = next;
            }
            Ok(items)
        }
    }
}

/// The items of one page of an API list (no following of further pages:
/// for lists that can be very long, such as a repository's commits).
pub(crate) fn api_page(account: &Account, path: &str) -> Result<Vec<Value>, AccountError> {
    match &account.via {
        Via::Gh => {
            let out = Runner::from_env()
                .run(
                    Kind::GitHub,
                    &work_dir(),
                    &["api".to_string(), path.to_string()],
                )
                .map_err(AccountError::Other)?;
            if !out.success {
                return Err(AccountError::Other(out.combined()));
            }
            Ok(json_stream(&out.stdout))
        }
        Via::Token(token) => {
            let (value, _) = http_get(token, &format!("{API}/{path}"))?;
            Ok(value.as_array().cloned().unwrap_or_default())
        }
    }
}

/// Downloads a public file (an avatar picture) without any login.
pub(crate) fn download(url: &str) -> Result<Vec<u8>, AccountError> {
    let mut response = agent().get(url).call().map_err(net)?;
    if !response.status().is_success() {
        return Err(AccountError::Other(format!("{url}: {}", response.status())));
    }
    response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_vec()
        .map_err(net)
}

/// The items of one or more JSON arrays printed one after another (what
/// `gh api --paginate` prints for lists).
pub fn json_stream(text: &str) -> Vec<Value> {
    serde_json::Deserializer::from_str(text)
        .into_iter::<Value>()
        .map_while(Result::ok)
        .flat_map(|v| match v {
            Value::Array(items) => items,
            other => vec![other],
        })
        .collect()
}

/// Repositories the person reaches as a member of an organization.
const MEMBER_REPOS: &str = "user/repos?affiliation=organization_member&sort=pushed";

/// The organizations the person belongs to. `user/orgs` leaves out the ones
/// that limit which apps may see their members (common with `gh`'s
/// login), so the owners of the person's organization repositories count
/// too.
pub fn orgs(account: &Account) -> Result<Vec<String>, AccountError> {
    orgs_with(account, &Runner::from_env())
}

fn orgs_with(account: &Account, runner: &Runner) -> Result<Vec<String>, AccountError> {
    let listed = api_list(account, runner, "user/orgs").unwrap_or_default();
    let mut names: Vec<String> = listed
        .iter()
        .filter_map(|o| o.get("login").and_then(Value::as_str).map(str::to_string))
        .collect();
    for repo in api_list(account, runner, MEMBER_REPOS)? {
        let owner = repo.get("owner");
        let is_org =
            owner.and_then(|o| o.get("type")).and_then(Value::as_str) == Some("Organization");
        if let Some(login) = owner.and_then(|o| o.get("login")).and_then(Value::as_str)
            && is_org
            && !names.iter().any(|n| n.eq_ignore_ascii_case(login))
        {
            names.push(login.to_string());
        }
    }
    names.sort_by_key(|n| n.to_lowercase());
    Ok(names)
}

/// Repositories of the person, or of an organization, most recent first.
pub fn repos(account: &Account, owner: &Owner) -> Result<Vec<RepoInfo>, AccountError> {
    repos_with(account, &Runner::from_env(), owner)
}

fn repos_with(
    account: &Account,
    runner: &Runner,
    owner: &Owner,
) -> Result<Vec<RepoInfo>, AccountError> {
    let mut repos: Vec<RepoInfo> = match owner {
        Owner::Me => api_list(
            account,
            runner,
            "user/repos?affiliation=owner,collaborator&sort=pushed",
        )?
        .iter()
        .filter_map(parse_repo)
        .collect(),
        Owner::Org(org) => {
            // The ones the person reaches as a member, plus the rest the
            // organization shows (when it lets this login list them).
            let mut found: Vec<RepoInfo> = api_list(account, runner, MEMBER_REPOS)?
                .iter()
                .filter_map(parse_repo)
                .filter(|r| r.owner.eq_ignore_ascii_case(org))
                .collect();
            let listed = api_list(account, runner, &format!("orgs/{org}/repos?sort=pushed"))
                .unwrap_or_default();
            for r in listed.iter().filter_map(parse_repo) {
                if !found.iter().any(|f| f.full_name == r.full_name) {
                    found.push(r);
                }
            }
            found
        }
    };
    repos.sort_by_key(|r| std::cmp::Reverse(r.pushed));
    Ok(repos)
}

pub fn parse_repo(v: &Value) -> Option<RepoInfo> {
    let text = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    let full_name = text("full_name");
    if full_name.is_empty() {
        return None;
    }
    Some(RepoInfo {
        name: text("name"),
        owner: v
            .get("owner")
            .and_then(|o| o.get("login"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        description: text("description"),
        private: flag("private"),
        fork: flag("fork"),
        archived: flag("archived"),
        clone_url: text("clone_url"),
        pushed: v
            .get("pushed_at")
            .and_then(Value::as_str)
            .and_then(parse_time),
        full_name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_one_time_code() {
        assert_eq!(
            code_in("! One-time code (B840-70F7) copied to clipboard").as_deref(),
            Some("B840-70F7")
        );
        assert_eq!(
            code_in("! First copy your one-time code: ABCD-1234").as_deref(),
            Some("ABCD-1234")
        );
        assert_eq!(
            code_in("Open this URL: https://github.com/login/device"),
            None
        );
        assert_eq!(code_in("abcd-1234"), None);
    }

    #[test]
    fn notices_a_fine_grained_gh_login() {
        let status = "github.com\n  ✓ Logged in to github.com account octo (keyring)\n  - Token: github_pat_*****\n";
        assert!(token_line_is_fine_grained(status));
        assert!(!token_line_is_fine_grained("  - Token: gho_************\n"));
    }

    #[test]
    fn reads_concatenated_pages() {
        let items = json_stream("[{\"a\":1},{\"a\":2}][{\"a\":3}]\n");
        assert_eq!(items.len(), 3);
        assert!(json_stream("").is_empty());
    }

    #[test]
    fn next_page_from_link_header() {
        let h = "<https://api.github.com/user/repos?page=2>; rel=\"next\", \
                 <https://api.github.com/user/repos?page=5>; rel=\"last\"";
        assert_eq!(
            next_link(h).as_deref(),
            Some("https://api.github.com/user/repos?page=2")
        );
        assert_eq!(next_link("<x>; rel=\"prev\""), None);
    }

    #[test]
    fn parses_a_repository() {
        let v: Value = serde_json::from_str(
            r#"{"full_name":"octo/app","name":"app","owner":{"login":"octo"},
                "description":null,"private":true,"fork":false,"archived":false,
                "clone_url":"https://github.com/octo/app.git",
                "pushed_at":"2026-12-01T10:00:00Z"}"#,
        )
        .unwrap();
        let r = parse_repo(&v).unwrap();
        assert_eq!(r.full_name, "octo/app");
        assert_eq!(r.owner, "octo");
        assert!(r.private);
        assert_eq!(r.description, "");
        assert!(r.pushed.is_some());
        assert!(parse_repo(&serde_json::json!({})).is_none());
    }

    #[test]
    fn lists_through_fake_gh() {
        let dir = std::env::temp_dir().join(format!("rumbo-account-{}", std::process::id()));
        let gh = dir.join("gh");
        std::fs::create_dir_all(&gh).unwrap();
        std::fs::write(
            gh.join("auth.json"),
            r#"{"hosts":{"github.com":[{"state":"success","active":true,"host":"github.com","login":"octo"}]}}"#,
        )
        .unwrap();
        std::fs::write(
            gh.join("api-user-orgs.json"),
            r#"[{"login":"zeta"}][{"login":"Alpha"}]"#,
        )
        .unwrap();
        let runner = Runner::Fake(dir.clone());
        let c = connection_with(&runner);
        assert!(c.gh_installed);
        let account = c.account.unwrap();
        assert_eq!(account.login, "octo");
        assert_eq!(account.via, Via::Gh);
        let orgs = api_list(&account, &runner, "user/orgs").unwrap();
        assert_eq!(orgs.len(), 2);

        // An organization missing from `user/orgs` still shows up through
        // the repositories the person reaches as a member.
        std::fs::write(gh.join("api-user-orgs.json"), "[]").unwrap();
        std::fs::write(
            gh.join("api-user-repos.json"),
            r#"[{"full_name":"acme/api","name":"api","owner":{"login":"acme","type":"Organization"},
                 "clone_url":"https://github.com/acme/api.git","pushed_at":"2026-12-01T10:00:00Z"},
                {"full_name":"octo/own","name":"own","owner":{"login":"octo","type":"User"},
                 "clone_url":"https://github.com/octo/own.git"}]"#,
        )
        .unwrap();
        assert_eq!(
            orgs_with(&account, &runner).unwrap(),
            vec!["acme".to_string()]
        );
        let acme = repos_with(&account, &runner, &Owner::Org("acme".into())).unwrap();
        assert_eq!(acme.len(), 1);
        assert_eq!(acme[0].full_name, "acme/api");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
