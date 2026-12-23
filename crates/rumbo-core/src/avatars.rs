//! Authors' pictures from GitHub, for the commit nodes of the graph.
//!
//! Only when the person is connected to GitHub (see [`crate::account`]) and
//! the repository lives on github.com. The pictures of a repository's
//! authors come from its latest commits on GitHub (one API call per 100
//! commits, at most [`PAGES`]); an author with a GitHub "noreply" email gets
//! theirs straight from the address. Pictures are kept in the system cache
//! folder, so each one is downloaded once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::account::{self, Account, AccountError, Connection};
use crate::forge::parse_remote_url;

/// Pages of 100 commits read to find the authors' pictures.
pub const PAGES: usize = 3;
/// Size the pictures are asked for, in pixels (twice the node, for sharp
/// screens).
const SIZE: u32 = 64;

/// `owner/name` of a remote address on github.com.
pub fn github_repo(remote_url: &str) -> Option<String> {
    let url = parse_remote_url(remote_url)?;
    (url.host == account::HOST).then_some(url.path)
}

/// The picture address of a GitHub "noreply" email:
/// `123+octo@users.noreply.github.com` or `octo@users.noreply.github.com`.
pub fn noreply_avatar(email: &str) -> Option<String> {
    let user = email
        .trim()
        .to_lowercase()
        .strip_suffix("@users.noreply.github.com")?
        .to_string();
    match user.split_once('+') {
        Some((id, _)) if id.chars().all(|c| c.is_ascii_digit()) && !id.is_empty() => Some(format!(
            "https://avatars.githubusercontent.com/u/{id}?s={SIZE}&v=4"
        )),
        _ if !user.is_empty() && !user.contains('+') => {
            Some(format!("https://github.com/{user}.png?size={SIZE}"))
        }
        _ => None,
    }
}

/// The picture address of a GitHub account or organization.
pub fn owner_avatar(owner: &str) -> Option<String> {
    let valid = !owner.is_empty()
        && owner
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    valid.then(|| format!("https://github.com/{owner}.png?size={SIZE}"))
}

/// Picture addresses by author email (lower case) for the latest commits of
/// `owner/name` on GitHub, asking with the first connected account that can
/// read the repository: the one named like its owner first. Empty when none
/// can (or nobody is connected): no pictures, and no error either.
pub fn repo_avatars_any(connection: &Connection, repo: &str) -> HashMap<String, String> {
    let owner = repo.split('/').next().unwrap_or_default();
    connection
        .for_owner(owner)
        .iter()
        .find_map(|a| repo_avatars(a, repo).ok())
        .unwrap_or_default()
}

/// Picture addresses by author email (lower case) for the latest commits of
/// `owner/name` on GitHub. An error when `account` cannot read the
/// repository at all.
pub fn repo_avatars(
    account: &Account,
    repo: &str,
) -> Result<HashMap<String, String>, AccountError> {
    let mut found = HashMap::new();
    for page in 1..=PAGES {
        let path = format!("repos/{repo}/commits?per_page=100&page={page}");
        let items = match account::api_page(account, &path) {
            Ok(items) => items,
            Err(e) if page == 1 => return Err(e),
            Err(_) => break,
        };
        let count = items.len();
        for (email, url) in items.iter().filter_map(avatar_of_commit) {
            found.entry(email).or_insert(url);
        }
        if count < 100 {
            break;
        }
    }
    Ok(found)
}

/// The author email and picture address of one commit from GitHub's API.
fn avatar_of_commit(v: &Value) -> Option<(String, String)> {
    let email = v
        .get("commit")?
        .get("author")?
        .get("email")?
        .as_str()?
        .trim()
        .to_lowercase();
    let url = v.get("author")?.get("avatar_url")?.as_str()?;
    let sep = if url.contains('?') { '&' } else { '?' };
    Some((email, format!("{url}{sep}s={SIZE}")))
}

fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("rumbo")
        .join("avatars")
}

/// The cached file for a picture address.
fn cache_file(dir: &Path, url: &str) -> PathBuf {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    dir.join(format!("{h:016x}.png"))
}

/// The picture at `url` as a local file, downloading it the first time.
pub fn cached(url: &str) -> Option<PathBuf> {
    let dir = cache_dir();
    let file = cache_file(&dir, url);
    if file.is_file() {
        return Some(file);
    }
    let bytes = account::download(url).ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&file, bytes).ok()?;
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noreply_addresses() {
        assert_eq!(
            noreply_avatar("123+octo@users.noreply.github.com").as_deref(),
            Some("https://avatars.githubusercontent.com/u/123?s=64&v=4")
        );
        assert_eq!(
            noreply_avatar("octo@users.noreply.github.com").as_deref(),
            Some("https://github.com/octo.png?size=64")
        );
        assert_eq!(noreply_avatar("ana@example.com"), None);
    }

    #[test]
    fn repositories_on_github() {
        assert_eq!(
            github_repo("https://github.com/octo/app.git").as_deref(),
            Some("octo/app")
        );
        assert_eq!(
            github_repo("git@github.com:octo/app.git").as_deref(),
            Some("octo/app")
        );
        assert_eq!(github_repo("https://gitlab.com/octo/app.git"), None);
    }

    #[test]
    fn avatar_from_an_api_commit() {
        let v: Value = serde_json::from_str(
            r#"{"commit":{"author":{"email":"Ana@Example.com"}},
                "author":{"avatar_url":"https://avatars.githubusercontent.com/u/9?v=4"}}"#,
        )
        .unwrap();
        assert_eq!(
            avatar_of_commit(&v),
            Some((
                "ana@example.com".to_string(),
                "https://avatars.githubusercontent.com/u/9?v=4&s=64".to_string()
            ))
        );
        // A commit whose author has no GitHub account.
        let none: Value =
            serde_json::from_str(r#"{"commit":{"author":{"email":"x@y.z"}},"author":null}"#)
                .unwrap();
        assert_eq!(avatar_of_commit(&none), None);
    }

    #[test]
    fn owners_pictures() {
        assert_eq!(
            owner_avatar("octo-org").as_deref(),
            Some("https://github.com/octo-org.png?size=64")
        );
        assert_eq!(owner_avatar("../octo"), None);
        assert_eq!(owner_avatar(""), None);
    }
}
