//! Connecting to GitHub to list the person's repositories and
//! organizations, so they can pick one to clone.
//!
//! Several accounts can be connected at once (a personal one and a work
//! one, say), in two ways:
//! 1. `gh`, when it is installed and logged in to github.com. Rumbo keeps
//!    nothing: `gh` owns the logins, and the lists come from `gh api`. Every
//!    login `gh` has counts; for one that is not `gh`'s active login, its
//!    token is read with `gh auth token --user` and handed to that one `gh`
//!    run, never kept.
//! 2. Tokens, from GitHub's browser sign-in (the device flow, when Rumbo has
//!    an OAuth App client ID) or pasted by the person. Each is kept only in
//!    the system's credential store (Windows Credential Manager, macOS
//!    Keychain, Secret Service), one entry per login, and the lists come
//!    from api.github.com. Credential stores cannot list their entries
//!    everywhere, so the caller keeps the logins (no tokens) in the
//!    settings and passes them in.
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
/// Rumbo's OAuth App, for the browser sign-in without `gh` (device flow).
/// A client ID is not a secret: it only tells GitHub which app is asking.
/// `RUMBO_GITHUB_CLIENT_ID` at build time points a build at another app.
pub const CLIENT_ID: Option<&str> = match option_env!("RUMBO_GITHUB_CLIENT_ID") {
    Some(id) => Some(id),
    None => Some("Ov23liZawDMC647GbVIr"),
};
const SCOPES: &str = "repo read:org";
/// Credential store service.
const SERVICE: &str = "rumbo";
/// The entries of the single token kept before several accounts: the token
/// and its login.
const OLD_TOKEN: &str = "github.com";
const OLD_LOGIN: &str = "github.com:login";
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
    /// `gh`'s active login (the one `gh pr` and `gh api` use by default).
    /// Always false for a token kept by Rumbo.
    pub active: bool,
}

impl Account {
    /// Stays the same between runs: `gh:LOGIN` or `token:LOGIN`.
    pub fn id(&self) -> String {
        match self.via {
            Via::Gh => format!("gh:{}", self.login),
            Via::Token(_) => format!("token:{}", self.login),
        }
    }

    pub fn is_token(&self) -> bool {
        matches!(self.via, Via::Token(_))
    }
}

/// Who is connected right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub gh_installed: bool,
    /// `gh`'s active login first, then its other logins, then Rumbo's
    /// tokens.
    pub accounts: Vec<Account>,
}

impl Connection {
    pub fn find(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id() == id)
    }

    /// A `gh` login for `login` that is not limited: an account already
    /// connected through `gh`, so a token for it is not needed.
    pub fn full_gh_login(&self, login: &str) -> Option<&Account> {
        self.accounts
            .iter()
            .find(|a| a.via == Via::Gh && !a.limited && a.login.eq_ignore_ascii_case(login))
    }

    /// The account with `id` (the last one used) when it is still
    /// connected, else the first.
    pub fn preferred(&self, id: Option<&str>) -> Option<&Account> {
        id.and_then(|id| self.find(id))
            .or_else(|| self.accounts.first())
    }

    /// The accounts to try for a repository of `owner`, best first: the one
    /// with that login, then the rest in their usual order. (An organization
    /// owner matches no login; the first account that can read the
    /// repository is the one to use.)
    pub fn for_owner(&self, owner: &str) -> Vec<Account> {
        let mut list = self.accounts.clone();
        list.sort_by_key(|a| !a.login.eq_ignore_ascii_case(owner));
        list
    }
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
    /// The person's own repositories.
    Me,
    /// Other people's repositories the person was invited to.
    Shared,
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
    /// Creating a repository: the owner already has one with that name.
    NameTaken,
    Other(String),
}

impl std::fmt::Display for AccountError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AccountError::Unauthorized => f.write_str("unauthorized"),
            AccountError::Denied => f.write_str("denied"),
            AccountError::NameTaken => f.write_str("name already exists"),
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
pub fn connection(logins: &[String]) -> Connection {
    let runner = Runner::from_env();
    // The fake never touches the real credential store.
    let store: Option<&dyn Store> = match runner {
        Runner::Real => Some(&SystemStore),
        Runner::Fake(_) => None,
    };
    connection_with(&runner, store, logins)
}

/// [`connection`] with a chosen runner and credential store. `logins` are
/// the logins of the tokens kept in `store`.
pub fn connection_with(
    runner: &Runner,
    store: Option<&dyn Store>,
    logins: &[String],
) -> Connection {
    let status = tool_status(runner, &work_dir(), Kind::GitHub);
    let gh_installed = !matches!(status, ToolStatus::Missing);
    let mut accounts = Vec::new();
    if let ToolStatus::Installed(hosts) = &status
        && let Some(host) = hosts.iter().find(|h| h.host == HOST && h.ok)
    {
        if let Some(login) = &host.login {
            accounts.push(Account {
                login: login.clone(),
                via: Via::Gh,
                limited: gh_token_is_fine_grained(runner),
                active: true,
            });
        }
        for login in &host.others {
            accounts.push(Account {
                login: login.clone(),
                via: Via::Gh,
                limited: false,
                active: false,
            });
        }
    }
    if let Some(store) = store {
        for login in logins {
            let Some(token) = store.get(&token_key(login)) else {
                continue;
            };
            // One entry per GitHub account: `gh`'s login wins, unless it is
            // a limited one (then Rumbo's token sees more).
            match accounts
                .iter()
                .position(|a| a.via == Via::Gh && a.login.eq_ignore_ascii_case(login))
            {
                Some(i) if !accounts[i].limited => continue,
                Some(i) => {
                    accounts.remove(i);
                }
                None => {}
            }
            accounts.push(Account {
                login: login.clone(),
                via: Via::Token(token),
                limited: false,
                active: false,
            });
        }
    }
    Connection {
        gh_installed,
        accounts,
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

// The credential store.

/// Where tokens are kept: the system's credential store, or a fake in
/// tests.
pub trait Store {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str) -> Result<(), AccountError>;
    /// Removing an entry that is not there is fine.
    fn delete(&self, key: &str) -> Result<(), AccountError>;
}

/// The system's credential store (through `keyring`).
pub struct SystemStore;

fn entry(user: &str) -> Result<keyring::Entry, AccountError> {
    keyring::Entry::new(SERVICE, user).map_err(|e| AccountError::Store(e.to_string()))
}

impl Store for SystemStore {
    fn get(&self, key: &str) -> Option<String> {
        entry(key).ok()?.get_password().ok()
    }

    fn set(&self, key: &str, value: &str) -> Result<(), AccountError> {
        entry(key)?
            .set_password(value)
            .map_err(|e| AccountError::Store(e.to_string()))
    }

    fn delete(&self, key: &str) -> Result<(), AccountError> {
        match entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(AccountError::Store(e.to_string())),
        }
    }
}

/// The entry of one login's token: `github.com/LOGIN`. (A slash cannot be
/// part of a login, so it never meets the old entries.)
fn token_key(login: &str) -> String {
    format!("{HOST}/{}", login.to_lowercase())
}

/// Checks a token with GitHub and keeps it in the credential store, next to
/// the other accounts' (replacing only one of the same login). The caller
/// adds the login to its list.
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
    keep_token(&SystemStore, &login, &token)
}

fn keep_token(store: &dyn Store, login: &str, token: &str) -> Result<Account, AccountError> {
    store.set(&token_key(login), token)?;
    Ok(Account {
        login: login.to_string(),
        via: Via::Token(token.to_string()),
        limited: false,
        active: false,
    })
}

/// Removes one login's token (a `gh` login is left alone: it is `gh`'s).
/// The caller drops the login from its list.
pub fn forget_token(login: &str) -> Result<(), AccountError> {
    forget_token_in(&SystemStore, login)
}

fn forget_token_in(store: &dyn Store, login: &str) -> Result<(), AccountError> {
    store.delete(&token_key(login))
}

/// Moves the single token kept before several accounts into its login's
/// entry and removes the old entries. Returns the login, for the caller's
/// list, when there was one to move.
pub fn migrate_old_token() -> Option<String> {
    match Runner::from_env() {
        Runner::Real => migrate_old_token_in(&SystemStore),
        Runner::Fake(_) => None,
    }
}

fn migrate_old_token_in(store: &dyn Store) -> Option<String> {
    let token = store.get(OLD_TOKEN)?;
    let login = store.get(OLD_LOGIN)?;
    keep_token(store, &login, &token).ok()?;
    let _ = store.delete(OLD_TOKEN);
    let _ = store.delete(OLD_LOGIN);
    Some(login)
}

/// For a `gh` login that is not the active one: its token, read from `gh`
/// for one run and never kept. `None` for every other account.
fn gh_token_for(account: &Account, runner: &Runner) -> Result<Option<String>, AccountError> {
    if account.via != Via::Gh || account.active {
        return Ok(None);
    }
    let out = runner
        .run(
            Kind::GitHub,
            &work_dir(),
            &[
                "auth",
                "token",
                "--hostname",
                HOST,
                "--user",
                &account.login,
            ]
            .map(String::from),
        )
        .map_err(AccountError::Other)?;
    let token = out.stdout.trim().to_string();
    if !out.success || token.is_empty() {
        return Err(AccountError::Unauthorized);
    }
    Ok(Some(token))
}

/// Runs `gh` as `account` (with its own token when it is not `gh`'s active
/// login) and reads the JSON it prints.
fn gh_api(account: &Account, runner: &Runner, args: &[String]) -> Result<Vec<Value>, AccountError> {
    let token = gh_token_for(account, runner)?;
    let out = runner
        .run_with(Kind::GitHub, &work_dir(), args, token.as_deref())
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

pub(crate) fn agent() -> ureq::Agent {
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
        Via::Gh => gh_api(
            account,
            runner,
            &["api".to_string(), "--paginate".to_string(), path],
        ),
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
        Via::Gh => gh_api(
            account,
            &Runner::from_env(),
            &["api".to_string(), path.to_string()],
        ),
        Via::Token(token) => {
            let (value, _) = http_get(token, &format!("{API}/{path}"))?;
            Ok(value.as_array().cloned().unwrap_or_default())
        }
    }
}

/// One object from the API (`repos/OWNER/NAME`, say).
pub(crate) fn api_object(account: &Account, path: &str) -> Result<Value, AccountError> {
    match &account.via {
        Via::Gh => gh_api(
            account,
            &Runner::from_env(),
            &["api".to_string(), path.to_string()],
        )?
        .into_iter()
        .next()
        .ok_or_else(|| AccountError::Other(format!("{path}: empty answer"))),
        Via::Token(token) => http_get(token, &format!("{API}/{path}")).map(|(v, _)| v),
    }
}

/// The token of `account`, for one `git` run (see [`crate::git_auth`]):
/// Rumbo's own, or the one `gh` keeps for that login, read now and never
/// kept.
pub(crate) fn token_of(account: &Account) -> Result<String, AccountError> {
    match &account.via {
        Via::Token(token) => Ok(token.clone()),
        Via::Gh => {
            let out = Runner::from_env()
                .run(
                    Kind::GitHub,
                    &work_dir(),
                    &[
                        "auth",
                        "token",
                        "--hostname",
                        HOST,
                        "--user",
                        &account.login,
                    ]
                    .map(String::from),
                )
                .map_err(AccountError::Other)?;
            let token = out.stdout.trim().to_string();
            if !out.success || token.is_empty() {
                return Err(AccountError::Unauthorized);
            }
            Ok(token)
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
        Owner::Me => api_list(account, runner, "user/repos?affiliation=owner&sort=pushed")?
            .iter()
            .filter_map(parse_repo)
            .filter(|r| r.owner.eq_ignore_ascii_case(&account.login))
            .collect(),
        // Invited as a collaborator: other people's repositories (an
        // organization's show under that organization).
        Owner::Shared => api_list(
            account,
            runner,
            "user/repos?affiliation=collaborator&sort=pushed",
        )?
        .iter()
        .filter(|v| {
            v.get("owner")
                .and_then(|o| o.get("type"))
                .and_then(Value::as_str)
                != Some("Organization")
        })
        .filter_map(parse_repo)
        .filter(|r| !r.owner.eq_ignore_ascii_case(&account.login))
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

/// A repository to make on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRepo {
    pub name: String,
    pub description: String,
    pub private: bool,
}

/// Creates an empty repository on GitHub, of the person (`Owner::Me`) or of
/// one of their organizations, and returns it.
pub fn create_repo(
    account: &Account,
    owner: &Owner,
    repo: &NewRepo,
) -> Result<RepoInfo, AccountError> {
    create_repo_with(account, &Runner::from_env(), owner, repo)
}

fn create_repo_with(
    account: &Account,
    runner: &Runner,
    owner: &Owner,
    repo: &NewRepo,
) -> Result<RepoInfo, AccountError> {
    let path = match owner {
        Owner::Org(org) => format!("orgs/{org}/repos"),
        Owner::Me | Owner::Shared => "user/repos".to_string(),
    };
    let created = match &account.via {
        Via::Gh => {
            let mut args = vec![
                "api".to_string(),
                "--method".to_string(),
                "POST".to_string(),
                path,
                "-f".to_string(),
                format!("name={}", repo.name),
                "-F".to_string(),
                format!("private={}", repo.private),
            ];
            if !repo.description.is_empty() {
                args.push("-f".to_string());
                args.push(format!("description={}", repo.description));
            }
            gh_api(account, runner, &args).map_err(name_taken)?
        }
        Via::Token(token) => {
            let body = serde_json::json!({
                "name": repo.name,
                "description": repo.description,
                "private": repo.private,
            });
            vec![http_post(token, &format!("{API}/{path}"), &body)?]
        }
    };
    created
        .first()
        .and_then(parse_repo)
        .ok_or_else(|| AccountError::Other("GitHub did not return the new repository".into()))
}

/// GitHub's "name already exists on this account", in either form.
fn name_taken(e: AccountError) -> AccountError {
    match e {
        AccountError::Other(text) if text.contains("already exists") => AccountError::NameTaken,
        other => other,
    }
}

/// POSTs JSON with the token and reads the JSON answer.
fn http_post(token: &str, url: &str, body: &Value) -> Result<Value, AccountError> {
    let mut response = agent()
        .post(url)
        .header("Accept", "application/vnd.github+json")
        .header("Authorization", &format!("Bearer {token}"))
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("Content-Type", "application/json")
        .send(body.to_string())
        .map_err(net)?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(net)?;
    match status {
        200..=299 => serde_json::from_str(&text).map_err(|e| AccountError::Other(e.to_string())),
        401 => Err(AccountError::Unauthorized),
        _ => Err(name_taken(AccountError::Other(format!(
            "GitHub answered {status}: {text}"
        )))),
    }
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

    /// A credential store in memory.
    #[derive(Default)]
    struct MemStore(std::sync::Mutex<std::collections::HashMap<String, String>>);

    impl Store for MemStore {
        fn get(&self, key: &str) -> Option<String> {
            self.0.lock().unwrap().get(key).cloned()
        }
        fn set(&self, key: &str, value: &str) -> Result<(), AccountError> {
            self.0
                .lock()
                .unwrap()
                .insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), AccountError> {
            self.0.lock().unwrap().remove(key);
            Ok(())
        }
    }

    fn fake_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rumbo-account-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("gh")).unwrap();
        dir
    }

    #[test]
    fn tokens_of_several_accounts() {
        let store = MemStore::default();
        keep_token(&store, "octo", "t1").unwrap();
        keep_token(&store, "Octo-Work", "t2").unwrap();
        // Saving one again replaces only that one.
        keep_token(&store, "octo", "t1b").unwrap();
        // No `gh` in this fake folder.
        let dir = std::env::temp_dir().join(format!("rumbo-account-nogh-{}", std::process::id()));
        let runner = Runner::Fake(dir);
        let logins = vec![
            "octo".to_string(),
            "Octo-Work".to_string(),
            "gone".to_string(),
        ];
        let c = connection_with(&runner, Some(&store), &logins);
        assert!(!c.gh_installed);
        assert_eq!(c.accounts.len(), 2);
        assert_eq!(c.accounts[0].via, Via::Token("t1b".into()));
        assert_eq!(c.accounts[1].login, "Octo-Work");
        assert_eq!(c.accounts[1].id(), "token:Octo-Work");

        forget_token_in(&store, "octo").unwrap();
        let c = connection_with(&runner, Some(&store), &logins);
        assert_eq!(c.accounts.len(), 1);
        assert_eq!(c.accounts[0].login, "Octo-Work");
    }

    #[test]
    fn moves_the_old_single_token() {
        let store = MemStore::default();
        assert_eq!(migrate_old_token_in(&store), None);
        store.set(OLD_TOKEN, "old").unwrap();
        store.set(OLD_LOGIN, "octo").unwrap();
        assert_eq!(migrate_old_token_in(&store).as_deref(), Some("octo"));
        assert_eq!(store.get(&token_key("octo")).as_deref(), Some("old"));
        assert_eq!(store.get(OLD_TOKEN), None);
        assert_eq!(store.get(OLD_LOGIN), None);
        // Nothing left to move the second time.
        assert_eq!(migrate_old_token_in(&store), None);
    }

    #[test]
    fn every_gh_login_and_the_tokens() {
        let dir = fake_dir("multi");
        let gh = dir.join("gh");
        std::fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/fixtures/forge/gh/auth-two-accounts.json"
            ),
            gh.join("auth.json"),
        )
        .unwrap();
        std::fs::write(gh.join("api-user-orgs.json"), r#"[{"login":"home"}]"#).unwrap();
        let work = gh.join("users").join("octo-work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("api-user-orgs.json"), r#"[{"login":"acme"}]"#).unwrap();

        let store = MemStore::default();
        keep_token(&store, "pasted", "t").unwrap();
        // The same account through `gh` and a token shows once, as `gh`.
        keep_token(&store, "Octo-Work", "t2").unwrap();
        let runner = Runner::Fake(dir.clone());
        let logins = ["pasted".to_string(), "Octo-Work".to_string()];
        let c = connection_with(&runner, Some(&store), &logins);
        let ids: Vec<String> = c.accounts.iter().map(Account::id).collect();
        assert_eq!(ids, ["gh:octo-dev", "gh:octo-work", "token:pasted"]);
        assert!(c.full_gh_login("OCTO-WORK").is_some());
        assert!(c.full_gh_login("pasted").is_none());
        assert!(c.accounts[0].active);
        assert!(!c.accounts[1].active);

        // The active login reads through `gh` as is; the other one with its
        // own token for that run.
        let home = api_list(&c.accounts[0], &runner, "user/orgs").unwrap();
        assert_eq!(home[0]["login"], "home");
        let work = api_list(&c.accounts[1], &runner, "user/orgs").unwrap();
        assert_eq!(work[0]["login"], "acme");

        // Picking an account.
        assert_eq!(
            c.preferred(Some("gh:octo-work")).unwrap().login,
            "octo-work"
        );
        assert_eq!(
            c.preferred(Some("token:missing")).unwrap().login,
            "octo-dev"
        );
        assert_eq!(c.preferred(None).unwrap().login, "octo-dev");
        let order: Vec<String> = c
            .for_owner("Octo-Work")
            .into_iter()
            .map(|a| a.login)
            .collect();
        assert_eq!(order, ["octo-work", "octo-dev", "pasted"]);
        let order: Vec<String> = c.for_owner("acme").into_iter().map(|a| a.login).collect();
        assert_eq!(order, ["octo-dev", "octo-work", "pasted"]);
        let _ = std::fs::remove_dir_all(&dir);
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
        let c = connection_with(&runner, None, &[]);
        assert!(c.gh_installed);
        let account = c.accounts[0].clone();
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

    #[test]
    fn own_and_shared_repos_and_creating_one() {
        let dir = fake_dir("create");
        let gh = dir.join("gh");
        std::fs::write(
            gh.join("auth.json"),
            r#"{"hosts":{"github.com":[{"state":"success","active":true,"host":"github.com","login":"octo"}]}}"#,
        )
        .unwrap();
        std::fs::write(
            gh.join("api-user-repos.json"),
            r#"[{"full_name":"octo/own","name":"own","owner":{"login":"octo","type":"User"},
                 "clone_url":"https://github.com/octo/own.git"},
                {"full_name":"ana/shared","name":"shared","owner":{"login":"ana","type":"User"},
                 "clone_url":"https://github.com/ana/shared.git"},
                {"full_name":"acme/api","name":"api","owner":{"login":"acme","type":"Organization"},
                 "clone_url":"https://github.com/acme/api.git"}]"#,
        )
        .unwrap();
        let runner = Runner::Fake(dir.clone());
        let account = connection_with(&runner, None, &[]).accounts[0].clone();
        let names = |owner: Owner| -> Vec<String> {
            repos_with(&account, &runner, &owner)
                .unwrap()
                .into_iter()
                .map(|r| r.full_name)
                .collect()
        };
        assert_eq!(names(Owner::Me), ["octo/own"]);
        assert_eq!(names(Owner::Shared), ["ana/shared"]);

        let new = NewRepo {
            name: "fresh".into(),
            description: String::new(),
            private: true,
        };
        let made = create_repo_with(&account, &runner, &Owner::Org("acme".into()), &new).unwrap();
        assert_eq!(made.full_name, "acme/fresh");
        assert!(made.private);
        let log = std::fs::read_to_string(gh.join("created.log")).unwrap();
        assert!(log.contains("orgs/acme/repos") && log.contains("private=true"));

        std::fs::write(
            gh.join("create-error.txt"),
            "gh: name already exists on this account (HTTP 422)",
        )
        .unwrap();
        assert_eq!(
            create_repo_with(&account, &runner, &Owner::Me, &new),
            Err(AccountError::NameTaken)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
