//! Which connected GitHub account `git` signs in with, for a repository on
//! github.com reached over HTTPS.
//!
//! With several accounts connected (see [`crate::account`]), fetch, pull,
//! push and clone use the right one for each repository without the person
//! switching anything: the one they chose for that repository (see
//! [`crate::identity`]), else the account named like its owner, else
//! the first one GitHub says can write to it (or read it, to bring changes).
//! Its token goes to that one `git` run through a credential helper that
//! reads it from the environment, with the person's own helpers set aside
//! for github.com, so git never stores it and it never shows in a command
//! line. When no account fits, or git refuses the token, git runs as
//! always, with the person's own credentials.
//!
//! Addresses with a user name in them (`https://me@github.com/...`) and SSH
//! addresses are left alone: the person chose how to sign in there.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::account::{self, Account, AccountError, Connection};
use crate::forge::parse_remote_url;

/// The account and token for one `git` run.
#[derive(Clone, PartialEq, Eq)]
pub struct GitAuth {
    pub login: String,
    token: String,
}

impl std::fmt::Debug for GitAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitAuth")
            .field("login", &self.login)
            .field("token", &"…")
            .finish()
    }
}

/// Environment variables the helper reads.
const LOGIN_VAR: &str = "RUMBO_GIT_LOGIN";
const TOKEN_VAR: &str = "RUMBO_GIT_TOKEN";

/// The `git -c` settings that hand the token to git for github.com only:
/// the empty value clears the person's helpers for it (so nothing stores
/// the token), then the helper answers `get` from the environment.
const HELPER_ARGS: [&str; 4] = [
    "-c",
    "credential.https://github.com.helper=",
    "-c",
    "credential.https://github.com.helper=!f() { if [ \"$1\" = get ]; then echo \"username=$RUMBO_GIT_LOGIN\"; echo \"password=$RUMBO_GIT_TOKEN\"; fi; }; f",
];

impl GitAuth {
    #[cfg(test)]
    pub(crate) fn new(login: &str, token: &str) -> Self {
        Self {
            login: login.to_string(),
            token: token.to_string(),
        }
    }

    /// Adds the helper settings (before the git subcommand) and the token.
    pub(crate) fn apply(&self, cmd: &mut std::process::Command) {
        cmd.args(HELPER_ARGS)
            .env(LOGIN_VAR, &self.login)
            .env(TOKEN_VAR, &self.token);
    }
}

/// How long the connected accounts are reused before asking again.
const CONNECTION_TTL: Duration = Duration::from_secs(120);

struct Cache {
    connection: Option<(Instant, Vec<String>, Connection)>,
    /// `owner/name` (lower case) and whether to write: the login chosen.
    chosen: BTreeMap<(String, bool), Option<String>>,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache {
    connection: None,
    chosen: BTreeMap::new(),
});

/// `owner/name` of an HTTPS address on github.com without a user name in it.
pub fn github_https_repo(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let rest = trimmed
        .get(..8)
        .filter(|s| s.eq_ignore_ascii_case("https://"))
        .map(|_| &trimmed[8..])?;
    let authority = rest.split('/').next()?;
    if authority.contains('@') {
        return None;
    }
    let parsed = parse_remote_url(trimmed)?;
    (parsed.host == account::HOST).then_some(parsed.path)
}

/// The account to sign in with for `owner/name`, from `accounts` (best
/// first, see [`Connection::for_owner`]), asking GitHub with `can` when the
/// owner is not one of them.
fn choose(repo: &str, accounts: &[Account], can: &dyn Fn(&Account) -> bool) -> Option<Account> {
    let owner = repo.split('/').next().unwrap_or_default();
    if let Some(a) = accounts
        .iter()
        .find(|a| a.login.eq_ignore_ascii_case(owner))
    {
        return Some(a.clone());
    }
    accounts.iter().find(|a| can(a)).cloned()
}

fn as_chosen<'a>(connection: &'a Connection, login: Option<&str>) -> Option<&'a Account> {
    let login = login?;
    let mut accounts = connection.accounts.iter();
    accounts.find(|a| a.login.eq_ignore_ascii_case(login))
}

/// Whether `account` may push to (`write`) or read `owner/name`; `None`
/// when GitHub could not be reached.
pub(crate) fn allowed(account: &Account, repo: &str, write: bool) -> Option<bool> {
    let v = match account::api_object(account, &format!("repos/{repo}")) {
        Ok(v) => v,
        Err(AccountError::Network(_)) => return None,
        Err(_) => return Some(false),
    };
    let permission = if write { "push" } else { "pull" };
    let answer = v
        .get("permissions")
        .and_then(|p| p.get(permission))
        .and_then(|p| p.as_bool());
    Some(answer.unwrap_or(!write))
}

/// Whether two connections have the same accounts.
fn same_accounts(a: &Connection, b: &Connection) -> bool {
    a.accounts
        .iter()
        .map(Account::id)
        .eq(b.accounts.iter().map(Account::id))
}

fn connection(logins: &[String]) -> Connection {
    {
        let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((when, saved, c)) = &cache.connection
            && when.elapsed() < CONNECTION_TTL
            && saved == logins
        {
            return c.clone();
        }
    }
    let c = account::connection(logins);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    // An account came or went: "none fits" (or the one that did) may no
    // longer be true.
    if cache
        .connection
        .as_ref()
        .is_some_and(|(_, _, old)| !same_accounts(old, &c))
    {
        cache.chosen.clear();
    }
    cache.connection = Some((Instant::now(), logins.to_vec(), c.clone()));
    c
}

/// The account and token for a `git` run against `url`. `logins` are the
/// tokens' logins kept in the settings; `write` is for a push.
pub fn for_url(url: &str, logins: &[String], write: bool) -> Option<GitAuth> {
    for_url_as(url, logins, write, None)
}

/// [`for_url`], with the login the person chose for the repository. One
/// that is not connected any more does not count.
fn for_url_as(url: &str, logins: &[String], write: bool, chosen: Option<&str>) -> Option<GitAuth> {
    let repo = github_https_repo(url)?;
    let connection = connection(logins);
    if connection.accounts.is_empty() {
        return None;
    }
    if let Some(account) = as_chosen(&connection, chosen) {
        let token = account::token_of(account).ok()?;
        return Some(GitAuth {
            login: account.login.clone(),
            token,
        });
    }
    let key = (repo.to_lowercase(), write);
    let known = CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .chosen
        .get(&key)
        .cloned();
    let account = match known {
        Some(None) => return None,
        Some(Some(login)) => connection
            .accounts
            .iter()
            .find(|a| a.login == login)
            .cloned()?,
        None => {
            let owner = repo.split('/').next().unwrap_or_default();
            let unreached = Cell::new(false);
            let found = choose(&repo, &connection.for_owner(owner), &|a| {
                allowed(a, &repo, write).unwrap_or_else(|| {
                    unreached.set(true);
                    false
                })
            });
            // Without an answer from GitHub, ask again next time.
            if !unreached.get() {
                CACHE
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .chosen
                    .insert(key, found.as_ref().map(|a| a.login.clone()));
            }
            found?
        }
    };
    let token = account::token_of(&account).ok()?;
    Some(GitAuth {
        login: account.login,
        token,
    })
}

/// [`for_url`] for the address of `remote` in `repo`, or of its upstream's
/// remote (else `origin`) when `remote` is `None`.
pub fn for_repo(
    repo: &Path,
    remote: Option<&str>,
    logins: &[String],
    write: bool,
) -> Option<GitAuth> {
    let remote = match remote {
        Some(r) => r.to_string(),
        None => crate::sync::upstream(repo)
            .map(|u| u.remote)
            .unwrap_or_else(|| "origin".into()),
    };
    let url = crate::write::run(repo, &["remote", "get-url", &remote]).ok()?;
    let chosen = crate::identity::chosen_login(repo);
    for_url_as(url.trim(), logins, write, chosen.as_deref())
}

/// Forgets the choice for `url` after git refused its token, so the next
/// run asks GitHub again.
pub fn forget(url_or_repo: &str) {
    let key = github_https_repo(url_or_repo)
        .unwrap_or_else(|| url_or_repo.to_string())
        .to_lowercase();
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .chosen
        .retain(|(r, _), _| *r != key);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::Via;

    fn acct(login: &str) -> Account {
        Account {
            login: login.into(),
            via: Via::Token("t".into()),
            limited: false,
            active: false,
        }
    }

    #[test]
    fn only_https_github_without_user() {
        assert_eq!(
            github_https_repo("https://github.com/Octo/Shop.git").as_deref(),
            Some("Octo/Shop")
        );
        assert_eq!(
            github_https_repo("HTTPS://github.com/octo/shop").as_deref(),
            Some("octo/shop")
        );
        assert_eq!(github_https_repo("https://me@github.com/octo/shop"), None);
        assert_eq!(github_https_repo("git@github.com:octo/shop.git"), None);
        assert_eq!(github_https_repo("https://gitlab.com/octo/shop"), None);
        assert_eq!(github_https_repo("C:\\repos\\shop"), None);
    }

    #[test]
    fn the_owner_first_then_who_can() {
        let accounts = [acct("work"), acct("me")];
        let asked = std::cell::Cell::new(0);
        let chosen = choose("ME/blog", &accounts, &|_| {
            asked.set(asked.get() + 1);
            false
        });
        assert_eq!(chosen.unwrap().login, "me");
        assert_eq!(asked.get(), 0, "the owner's account needs no question");
        let chosen = choose("acme/api", &accounts, &|a| a.login == "me");
        assert_eq!(chosen.unwrap().login, "me");
        assert!(choose("acme/api", &accounts, &|_| false).is_none());
    }

    #[test]
    fn the_one_chosen_for_the_repository_wins_while_connected() {
        let connection = Connection {
            gh_installed: true,
            accounts: vec![acct("me"), acct("friend")],
        };
        let login = |c| as_chosen(&connection, c).map(|a| a.login.as_str());
        assert_eq!(login(Some("Friend")), Some("friend"));
        assert_eq!(login(Some("gone")), None);
        assert_eq!(login(None), None);
    }

    #[test]
    fn the_helper_gives_the_token_and_keeps_nothing() {
        let repo = crate::test_repo::TempRepo::new("git-auth");
        let auth = GitAuth::new("octo", "secret-123");
        let mut cmd = std::process::Command::new("git");
        cmd.arg("-C").arg(&repo.0);
        auth.apply(&mut cmd);
        cmd.args(["credential", "fill"])
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        {
            use std::io::Write as _;
            let mut stdin = child.stdin.take().unwrap();
            stdin
                .write_all(b"protocol=https\nhost=github.com\npath=octo/shop.git\n\n")
                .unwrap();
        }
        let out = child.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(text.contains("username=octo"), "{text}");
        assert!(text.contains("password=secret-123"), "{text}");
        assert!(!format!("{auth:?}").contains("secret"));
    }
}
