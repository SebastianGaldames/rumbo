//! Rumbo settings, stored as `settings.toml` in the system config folder
//! (for example `%APPDATA%\rumbo` on Windows, `~/.config/rumbo` on Linux).
//! Nothing is ever written inside a repository.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// How many recent repositories are remembered.
pub const MAX_RECENT: usize = 10;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// Follow the system light or dark mode.
    #[default]
    System,
    Light,
    Dark,
}

/// A Jira Cloud site and the email its API token belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct JiraAccount {
    /// Base address, such as `https://acme.atlassian.net`.
    pub site: String,
    pub email: String,
    /// The person's name in Jira, to show who is connected.
    pub name: String,
}

/// A group of repositories that belong together, e.g. `api`, `web` and
/// `mobile` of one product.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub name: String,
    /// Folder the project was opened from, if it came from one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<PathBuf>,
    pub repos: Vec<PathBuf>,
    /// When the project was last opened, as Unix seconds.
    pub last_opened: u64,
}

/// Tabs of one group open when Rumbo closed: a project's or the loose
/// repositories'.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionGroup {
    /// The project's folder; `None` for a project without one (see
    /// `project_name`) and for the loose repositories.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_root: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// The repository tabs, in order.
    pub repos: Vec<PathBuf>,
    /// The loose repositories listed in their summary, open or not, in
    /// order. Empty for a project (its list is the project's).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub listed: Vec<PathBuf>,
    /// The tab showing; `None` is the project's summary.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<PathBuf>,
}

impl SessionGroup {
    pub fn is_project(&self) -> bool {
        self.project_root.is_some() || self.project_name.is_some()
    }
}

/// What was open when Rumbo closed, to open it again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub groups: Vec<SessionGroup>,
    /// The group showing.
    pub active: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// Language code such as `en` or `es`; `None` follows the system.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Whether Rumbo updates itself (checks GitHub when it opens, downloads
    /// and installs signed new versions); `None` until the person is asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
    /// GitHub logins connected with a token kept by Rumbo. Only the names:
    /// the tokens live in the system's credential store, which cannot list
    /// its entries on every system.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub github_accounts: Vec<String>,
    /// The GitHub account last used to browse repositories (`gh:LOGIN` or
    /// `token:LOGIN`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github_last: Option<String>,
    /// The Jira Cloud site connected with an API token, and whose. The
    /// token lives in the system's credential store.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jira: Option<JiraAccount>,
    /// How a branch made from a task is named, with `{key}` and `{title}`;
    /// `None` is Rumbo's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_format: Option<String>,
    /// The projects and tabs open when Rumbo last closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<Session>,
    /// Most recent first.
    pub recent_repos: Vec<PathBuf>,
    pub projects: Vec<Project>,
    /// Color index of each branch, per repository path, so a branch keeps its
    /// color between runs.
    pub branch_colors: BTreeMap<String, BTreeMap<String, usize>>,
}

impl Settings {
    /// Default location of the settings file, if the system has a config
    /// folder. The `RUMBO_SETTINGS` environment variable points it elsewhere
    /// (handy for tests and screenshots).
    pub fn default_path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("RUMBO_SETTINGS") {
            return Some(PathBuf::from(path));
        }
        dirs::config_dir().map(|d| d.join("rumbo").join("settings.toml"))
    }

    /// Loads settings from the default location. A missing or broken file
    /// gives the defaults, so a bad edit never keeps the app from starting.
    pub fn load() -> Self {
        Self::default_path()
            .map(|p| Self::load_from(&p))
            .unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| Self::from_toml(&text).ok())
            .unwrap_or_default()
    }

    /// Saves to the default location.
    pub fn save(&self) -> io::Result<()> {
        let path = Self::default_path()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no config folder"))?;
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, self.to_toml())
    }

    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }

    /// Moves `repo` to the top of the recent list, keeping at most
    /// [`MAX_RECENT`] entries.
    pub fn add_recent(&mut self, repo: PathBuf) {
        self.recent_repos.retain(|r| *r != repo);
        self.recent_repos.insert(0, repo);
        self.recent_repos.truncate(MAX_RECENT);
    }

    /// Adds a project, or updates the one opened from the same folder (or
    /// with the same name when it has no folder). Returns its index.
    pub fn upsert_project(&mut self, project: Project) -> usize {
        let same = |p: &Project| match (&p.root, &project.root) {
            (Some(a), Some(b)) => a == b,
            (None, None) => p.name == project.name,
            _ => false,
        };
        match self.projects.iter().position(same) {
            Some(i) => {
                self.projects[i] = project;
                i
            }
            None => {
                self.projects.push(project);
                self.projects.len() - 1
            }
        }
    }

    /// Index of the project opened from `root`, or named `name` when it has
    /// no folder.
    pub fn find_project(&self, root: Option<&Path>, name: Option<&str>) -> Option<usize> {
        self.projects.iter().position(|p| match (root, &p.root) {
            (Some(a), Some(b)) => a == b,
            (None, None) => name == Some(p.name.as_str()),
            _ => false,
        })
    }

    /// Index of the first project that contains `repo`.
    pub fn project_of(&self, repo: &Path) -> Option<usize> {
        self.projects
            .iter()
            .position(|p| p.repos.iter().any(|r| r == repo))
    }

    /// Projects, most recently opened first, as indices.
    pub fn projects_by_recency(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.projects.len()).collect();
        order.sort_by(|&a, &b| {
            self.projects[b]
                .last_opened
                .cmp(&self.projects[a].last_opened)
                .then_with(|| self.projects[a].name.cmp(&self.projects[b].name))
        });
        order
    }

    /// Saved branch colors of a repository.
    pub fn colors_of(&self, repo: &Path) -> BTreeMap<String, usize> {
        self.branch_colors
            .get(&repo_key(repo))
            .cloned()
            .unwrap_or_default()
    }

    /// Stores branch colors of a repository. Returns whether they changed.
    pub fn set_colors(&mut self, repo: &Path, colors: BTreeMap<String, usize>) -> bool {
        let key = repo_key(repo);
        if self.branch_colors.get(&key) == Some(&colors) {
            return false;
        }
        if colors.is_empty() {
            self.branch_colors.remove(&key);
        } else {
            self.branch_colors.insert(key, colors);
        }
        true
    }
}

impl Settings {
    /// Adds a GitHub login connected with a token (once, ignoring case).
    pub fn add_github_account(&mut self, login: &str) {
        if !self
            .github_accounts
            .iter()
            .any(|l| l.eq_ignore_ascii_case(login))
        {
            self.github_accounts.push(login.to_string());
        }
    }

    /// Drops a GitHub login, and forgets it as the last one used.
    pub fn remove_github_account(&mut self, login: &str) {
        self.github_accounts
            .retain(|l| !l.eq_ignore_ascii_case(login));
        if self
            .github_last
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(&format!("token:{login}")))
        {
            self.github_last = None;
        }
    }
}

/// Key under which per-repository data is stored.
fn repo_key(repo: &Path) -> String {
    repo.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let s = Settings::from_toml("").unwrap();
        assert_eq!(s, Settings::default());
        assert_eq!(s.theme, ThemeChoice::System);
        assert_eq!(s.language, None);
    }

    #[test]
    fn round_trip() {
        let mut s = Settings {
            theme: ThemeChoice::Dark,
            language: Some("es".into()),
            ..Default::default()
        };
        s.add_recent(PathBuf::from("repos/one"));
        let text = s.to_toml();
        assert!(text.contains("theme = \"dark\""));
        assert!(text.contains("language = \"es\""));
        assert_eq!(Settings::from_toml(&text).unwrap(), s);
    }

    #[test]
    fn unknown_keys_and_partial_files_load() {
        let s = Settings::from_toml("theme = \"light\"\nfuture_option = 1\n").unwrap();
        assert_eq!(s.theme, ThemeChoice::Light);
        assert!(s.recent_repos.is_empty());
        assert!(Settings::from_toml("theme = \"purple\"").is_err());
    }

    #[test]
    fn jira_and_branch_format() {
        let mut s = Settings::default();
        let text = s.to_toml();
        assert!(!text.contains("jira") && !text.contains("branch_format"));
        s.jira = Some(JiraAccount {
            site: "https://acme.atlassian.net".into(),
            email: "ana@acme.com".into(),
            name: "Ana".into(),
        });
        s.branch_format = Some("feature/{key}-{title}".into());
        let text = s.to_toml();
        assert!(text.contains("[jira]"));
        assert!(!text.contains("token"));
        assert_eq!(Settings::from_toml(&text).unwrap(), s);
    }

    #[test]
    fn github_accounts() {
        let mut s = Settings::default();
        assert!(!s.to_toml().contains("github"));
        s.add_github_account("octo");
        s.add_github_account("Octo");
        s.add_github_account("octo-work");
        s.github_last = Some("token:octo-work".into());
        assert_eq!(s.github_accounts, ["octo", "octo-work"]);
        let text = s.to_toml();
        assert!(text.contains("github_accounts"));
        assert_eq!(Settings::from_toml(&text).unwrap(), s);
        s.remove_github_account("OCTO-WORK");
        assert_eq!(s.github_accounts, ["octo"]);
        assert_eq!(s.github_last, None);
    }

    #[test]
    fn recent_list_moves_to_top_and_is_capped() {
        let mut s = Settings::default();
        for i in 0..15 {
            s.add_recent(PathBuf::from(format!("r{i}")));
        }
        assert_eq!(s.recent_repos.len(), MAX_RECENT);
        assert_eq!(s.recent_repos[0], PathBuf::from("r14"));
        s.add_recent(PathBuf::from("r10"));
        assert_eq!(s.recent_repos[0], PathBuf::from("r10"));
        assert_eq!(s.recent_repos.len(), MAX_RECENT);
    }

    #[test]
    fn save_and_load_file() {
        let path = std::env::temp_dir()
            .join(format!("rumbo-config-test-{}", std::process::id()))
            .join("settings.toml");
        let mut s = Settings {
            theme: ThemeChoice::Light,
            language: Some("en".into()),
            recent_repos: vec![PathBuf::from("a")],
            ..Default::default()
        };
        s.set_colors(
            Path::new("C:\\repos\\a b"),
            [("feature/x".into(), 3)].into(),
        );
        s.upsert_project(Project {
            name: "Shop".into(),
            root: Some(PathBuf::from("shop")),
            repos: vec![PathBuf::from("shop/api"), PathBuf::from("shop/web")],
            last_opened: 5,
        });
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), s);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
    }

    #[test]
    fn projects_are_upserted_and_found() {
        let mut s = Settings::default();
        let project = |name: &str, root: &str, t| Project {
            name: name.into(),
            root: Some(PathBuf::from(root)),
            repos: vec![PathBuf::from(root).join("api")],
            last_opened: t,
        };
        assert_eq!(s.upsert_project(project("Shop", "shop", 1)), 0);
        assert_eq!(s.upsert_project(project("Notes", "notes", 3)), 1);
        assert_eq!(s.upsert_project(project("Shop 2", "shop", 2)), 0);
        assert_eq!(s.projects.len(), 2);
        assert_eq!(s.projects[0].name, "Shop 2");
        assert_eq!(s.projects_by_recency(), [1, 0]);
        assert_eq!(s.project_of(&PathBuf::from("notes").join("api")), Some(1));
        assert_eq!(s.project_of(Path::new("elsewhere")), None);
    }

    #[test]
    fn session_round_trip() {
        let mut s = Settings::default();
        assert!(!s.to_toml().contains("session"));
        s.upsert_project(Project {
            name: "Shop".into(),
            root: Some(PathBuf::from("shop")),
            repos: vec![PathBuf::from("shop/api")],
            last_opened: 1,
        });
        s.session = Some(Session {
            groups: vec![
                SessionGroup {
                    project_root: Some(PathBuf::from("shop")),
                    project_name: None,
                    repos: vec![PathBuf::from("shop/api")],
                    listed: Vec::new(),
                    active: None,
                },
                SessionGroup {
                    repos: vec![PathBuf::from("notes")],
                    listed: vec![PathBuf::from("notes"), PathBuf::from("blog")],
                    active: Some(PathBuf::from("notes")),
                    ..Default::default()
                },
            ],
            active: 1,
        });
        let text = s.to_toml();
        let back = Settings::from_toml(&text).unwrap();
        assert_eq!(back, s);
        let groups = &back.session.unwrap().groups;
        assert!(groups[0].is_project() && !groups[1].is_project());
        assert_eq!(s.find_project(Some(Path::new("shop")), None), Some(0));
        assert_eq!(s.find_project(None, Some("Shop")), None);
    }

    #[test]
    fn branch_colors_per_repo() {
        let mut s = Settings::default();
        let repo = Path::new("repos/one");
        assert!(s.colors_of(repo).is_empty());
        let colors: BTreeMap<String, usize> = [("a".to_string(), 2)].into();
        assert!(s.set_colors(repo, colors.clone()));
        assert!(!s.set_colors(repo, colors.clone()));
        assert_eq!(s.colors_of(repo), colors);
        assert!(s.colors_of(Path::new("repos/two")).is_empty());
        let text = s.to_toml();
        assert_eq!(Settings::from_toml(&text).unwrap(), s);
        assert!(s.set_colors(repo, BTreeMap::new()));
        assert!(s.branch_colors.is_empty());
    }
}
