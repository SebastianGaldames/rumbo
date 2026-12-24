//! Who commits and pushes in a repository, when the person has several
//! GitHub accounts connected that can write to it.
//!
//! The choice is written in the repository's own Git settings (`user.name`
//! and `user.email`, plus `rumbo.account` with the login), so it holds for
//! every commit made there, from Rumbo or not, and nowhere else. What those
//! settings had before is kept beside it and comes back with "as in Git".
//! Pushes sign in with the chosen account's token (see [`crate::git_auth`]).

use std::path::Path;

use serde_json::Value;

use crate::account::{self, Account, Connection};
use crate::git_auth;
use crate::write::run;
use crate::{Error, read};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub login: String,
    pub name: String,
    pub email: String,
}

/// The repository's choice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    /// `None`: as in the person's Git.
    pub chosen: Option<Person>,
    /// The email Git uses here without a choice; empty when it has none.
    pub git_email: String,
}

const ACCOUNT: &str = "rumbo.account";
/// The setting, and where what it had is kept.
const KEPT: [(&str, &str); 2] = [
    ("user.name", "rumbo.previousname"),
    ("user.email", "rumbo.previousemail"),
];

/// The accounts that can push to `repo` (`owner/name`), asked to GitHub all
/// at once. One that could not be asked is left out.
pub fn who_can(connection: &Connection, repo: &str) -> Vec<Person> {
    let person = |a: &Account| {
        if git_auth::allowed(a, repo, true) != Some(true) {
            return None;
        }
        person_from(&a.login, &account::api_object(a, "user").ok()?)
    };
    std::thread::scope(|s| {
        let asked: Vec<_> = connection
            .accounts
            .iter()
            .map(|a| s.spawn(move || person(a)))
            .collect();
        asked.into_iter().filter_map(|t| t.join().ok()?).collect()
    })
}

/// The person of an account, with the address GitHub gives everyone when
/// theirs is private.
fn person_from(login: &str, user: &Value) -> Option<Person> {
    let text = |key: &str| {
        let text = user[key].as_str().unwrap_or_default().trim();
        (!text.is_empty()).then(|| text.to_string())
    };
    let email = match text("email") {
        Some(email) => email,
        None => format!("{}+{login}@users.noreply.github.com", user["id"].as_u64()?),
    };
    Some(Person {
        login: login.to_string(),
        name: text("name").unwrap_or_else(|| login.to_string()),
        email,
    })
}

/// The login chosen for this repository. Cheap: does not run `git`.
pub fn chosen_login(repo: &Path) -> Option<String> {
    read::setting(repo, ACCOUNT)
}

pub fn of(repo: &Path) -> Identity {
    let get = |key: &str| read::setting(repo, key);
    let Some(login) = chosen_login(repo) else {
        return Identity {
            chosen: None,
            git_email: get("user.email").unwrap_or_default(),
        };
    };
    let everywhere = || {
        let text = run(repo, &["config", "--global", "user.email"]).unwrap_or_default();
        text.trim().to_string()
    };
    Identity {
        git_email: get(KEPT[1].1).unwrap_or_else(everywhere),
        chosen: Some(Person {
            name: get("user.name").unwrap_or_else(|| login.clone()),
            email: get("user.email").unwrap_or_default(),
            login,
        }),
    }
}

/// Commits here go as `person` from now on, or as in Git with `None`.
pub fn choose(repo: &Path, person: Option<&Person>) -> Result<(), Error> {
    let local = |args: &[&str]| run(repo, &[&["config", "--local"], args].concat());
    let set = |key: &str, value: &str| local(&["--replace-all", key, value]).map(drop);
    // Fails when it is not there, which is what is wanted.
    let unset = |key: &str| drop(local(&["--unset-all", key]));
    let had = |key: &str| {
        let value = local(&["--get", key]).ok()?;
        Some(value.trim_end_matches(['\r', '\n']).to_string())
    };
    let chosen = had(ACCOUNT).is_some();
    match person {
        Some(p) => {
            if !chosen {
                for (key, kept) in KEPT {
                    match had(key) {
                        Some(value) => set(kept, &value)?,
                        None => unset(kept),
                    }
                }
            }
            // First, so that whatever fails next can be taken back.
            set(ACCOUNT, &p.login)?;
            set("user.name", &p.name)?;
            set("user.email", &p.email)
        }
        None if chosen => {
            for (key, kept) in KEPT {
                match had(kept) {
                    Some(value) => set(key, &value)?,
                    None => unset(key),
                }
                unset(kept);
            }
            local(&["--unset-all", ACCOUNT]).map(drop)
        }
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TempRepo;
    use serde_json::json;

    fn friend() -> Person {
        Person {
            login: "friend".into(),
            name: "A Friend".into(),
            email: "7+friend@users.noreply.github.com".into(),
        }
    }

    #[test]
    fn a_private_email_becomes_githubs() {
        let user = json!({ "id": 7, "name": "A Friend", "email": null });
        assert_eq!(person_from("friend", &user), Some(friend()));
        let user = json!({ "id": 7, "name": "", "email": "f@example.com" });
        let p = person_from("friend", &user).unwrap();
        assert_eq!((&*p.name, &*p.email), ("friend", "f@example.com"));
        assert_eq!(person_from("friend", &json!({})), None);
    }

    #[test]
    fn commits_go_as_the_chosen_one_and_back() {
        let repo = TempRepo::new("identity");
        let author = |name: &str| {
            repo.write("a.txt", name);
            repo.git(&["add", "."]);
            crate::write::commit(&repo.0, name, false).unwrap();
            repo.git(&["log", "-1", "--format=%an <%ae>"])
                .trim()
                .to_string()
        };
        let mine = author("first");
        let before = of(&repo.0);
        assert_eq!(before.chosen, None);
        let mut other = friend();
        choose(&repo.0, Some(&other)).unwrap();
        assert_eq!(chosen_login(&repo.0).as_deref(), Some("friend"));
        assert_eq!(
            author("second"),
            "A Friend <7+friend@users.noreply.github.com>"
        );
        // From one to another: what was there first is still what comes back.
        other.login = "third".into();
        other.email = "t@example.com".into();
        choose(&repo.0, Some(&other)).unwrap();
        let now = of(&repo.0);
        assert_eq!(now.chosen, Some(other));
        assert_eq!(now.git_email, before.git_email);
        choose(&repo.0, None).unwrap();
        assert_eq!(of(&repo.0), before);
        assert_eq!(author("last"), mine);
        assert!(
            !repo
                .git(&["config", "--local", "--list"])
                .contains("rumbo.")
        );
    }
}
