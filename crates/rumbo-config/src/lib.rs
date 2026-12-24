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

/// The RON themes: a window of glass, over the light or the dark colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RonTheme {
    Glass,
    DarkGlass,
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

/// The Jira a folder uses: a connected account and some of its projects.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct JiraLink {
    /// A project's folder, or a repository opened without one.
    pub place: PathBuf,
    pub site: String,
    pub email: String,
    /// Keys of its Jira projects (`WEB`), at least one.
    pub projects: Vec<String>,
    /// The board last shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board: Option<u64>,
}

/// What the person's AI can ask for, in the order it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiStep {
    Card,
    Branch,
    Commit,
    Push,
    /// Opening one.
    Pr,
    /// Merging them, and deleting the merged branches.
    Merge,
    Comment,
    /// Title, description, base, draft or ready.
    Edit,
    /// Approving or asking for changes.
    Review,
    /// Running the checks that failed again.
    Rerun,
    /// Closing without merging, and opening again.
    Close,
    /// Deleting the branch of one merged before.
    Delete,
}

impl AiStep {
    pub const ALL: [Self; 12] = [
        Self::Card,
        Self::Branch,
        Self::Commit,
        Self::Push,
        Self::Pr,
        Self::Merge,
        Self::Comment,
        Self::Edit,
        Self::Review,
        Self::Rerun,
        Self::Close,
        Self::Delete,
    ];
}

/// What the AI may do without asking in one folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiPlace {
    pub place: PathBuf,
    pub steps: Vec<AiStep>,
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
    /// A RON theme, used instead of `theme`. Apart from it so that a Rumbo
    /// from before them still reads the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ron_theme: Option<RonTheme>,
    /// How solid the glass of the RON themes is, in percent; `None` is
    /// Rumbo's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glass_opacity: Option<u32>,
    /// The person turned "Text first" off: glass everywhere, as clear as
    /// they want.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub glass_free: bool,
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
    /// The Jira Cloud sites connected with an API token, and whose. The
    /// tokens live in the system's credential store.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub jira_accounts: Vec<JiraAccount>,
    /// The Jira each folder uses.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub jira_links: Vec<JiraLink>,
    /// What the person's AI may do without asking, in every folder opened
    /// in Rumbo that has no choice of its own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ai_alone: Vec<AiStep>,
    /// Folders (as in `jira_links`) with a choice of their own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ai_places: Vec<AiPlace>,
    /// The AI program that suggests commit messages (`claude`, `copilot`,
    /// `codex`), or `off`; `None` is the first one ready.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit_ai: Option<String>,
    /// The one their changes go to without asking each time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit_ai_unasked: Option<String>,
    /// The branches and commits it plans are made without asking.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub commit_ai_auto: bool,
    /// The language (`en`, `es`) an AI writes commits and pull requests in;
    /// `None` follows the ones there are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit_language: Option<String>,
    /// The same for Jira cards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_language: Option<String>,
    /// Before the steps were apart: read into `ai_places`.
    #[serde(skip_serializing)]
    ai_auto: Vec<PathBuf>,
    #[serde(skip_serializing)]
    ai_auto_online: Vec<PathBuf>,
    /// The only site older settings had: read into `jira_accounts`.
    #[serde(skip_serializing)]
    jira: Option<JiraAccount>,
    /// The task board shows its cards as a list instead of columns.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub board_list: bool,
    /// How a branch made from a task is named, with `{key}` and `{title}`;
    /// `None` is Rumbo's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_format: Option<String>,
    /// What can go before the name of a branch made from a task (`fix` in
    /// `fix/PROJ-123`); `None` is Rumbo's list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_prefixes: Option<Vec<String>>,
    /// The prefix used last, empty for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_prefix: Option<String>,
    /// Merging a pull request leaves its branch, as chosen last time.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pr_keep_branch: bool,
    /// The left column of a repository is folded into a strip of icons.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub left_folded: bool,
    /// Width of the graph's branch column, when dragged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_labels: Option<u32>,
    /// Percent of the height the files not staged take in the changes
    /// panel, when dragged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes_split: Option<u32>,
    /// The code editor that opens repositories (its command, such as
    /// `code`); `None` is the first one installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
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

    /// A file that cannot be understood is copied to `settings.toml.bak`
    /// first: the next save writes over it.
    pub fn load_from(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::default();
        };
        let parsed = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|text| Self::from_toml(text).ok());
        parsed.unwrap_or_else(|| {
            let _ = fs::write(path.with_extension("toml.bak"), &bytes);
            Self::default()
        })
    }

    /// Saves to the default location.
    pub fn save(&self) -> io::Result<()> {
        let path = Self::default_path()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no config folder"))?;
        self.save_to(&path)
    }

    /// Writes a new file and puts it in place of the old one, so a crash
    /// half way never leaves the settings cut short.
    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // The real file when the settings are a link to it.
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let new = path.with_extension(format!("toml.{}.tmp", std::process::id()));
        fs::write(&new, text)?;
        fs::rename(&new, &path).inspect_err(|_| {
            let _ = fs::remove_file(&new);
        })
    }

    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        let mut s: Self = toml::from_str(text)?;
        if let Some(old) = s.jira.take() {
            s.add_jira_account(old);
        }
        let online = std::mem::take(&mut s.ai_auto_online);
        for place in std::mem::take(&mut s.ai_auto) {
            let steps = match online.contains(&place) {
                // The others came later: nobody chose them then.
                true => vec![
                    AiStep::Card,
                    AiStep::Branch,
                    AiStep::Commit,
                    AiStep::Push,
                    AiStep::Pr,
                ],
                false => vec![AiStep::Branch, AiStep::Commit],
            };
            s.ai_places.push(AiPlace { place, steps });
        }
        Ok(s)
    }

    /// Adds a connected Jira account, or updates it.
    pub fn add_jira_account(&mut self, account: JiraAccount) {
        self.jira_accounts
            .retain(|a| a.site != account.site || a.email != account.email);
        self.jira_accounts.push(account);
    }

    /// Takes a Jira account out, and out of the folders that used it.
    pub fn remove_jira_account(&mut self, site: &str, email: &str) {
        self.jira_accounts
            .retain(|a| a.site != site || a.email != email);
        self.jira_links
            .retain(|l| l.site != site || l.email != email);
    }

    pub fn jira_link(&self, place: &Path) -> Option<&JiraLink> {
        self.jira_links.iter().find(|l| l.place == place)
    }

    pub fn set_jira_link(&mut self, link: JiraLink) {
        self.remove_jira_link(&link.place);
        self.jira_links.push(link);
    }

    pub fn remove_jira_link(&mut self, place: &Path) {
        self.jira_links.retain(|l| l.place != place);
    }

    /// What the AI may do alone in a folder: its own choice, or else the
    /// one for every folder.
    pub fn ai_steps(&self, place: &Path) -> &[AiStep] {
        self.ai_own(place).unwrap_or(&self.ai_alone)
    }

    /// The folder's own choice, if it has one.
    pub fn ai_own(&self, place: &Path) -> Option<&[AiStep]> {
        let own = self.ai_places.iter().find(|p| p.place == place)?;
        Some(&own.steps)
    }

    /// Changes a step for every folder (`None`) or for one, which then has
    /// a choice of its own.
    pub fn set_ai_step(&mut self, place: Option<&Path>, step: AiStep, on: bool) {
        let mut steps = match place {
            Some(p) => self.ai_steps(p).to_vec(),
            None => self.ai_alone.clone(),
        };
        steps.retain(|s| *s != step);
        if on {
            steps.push(step);
        }
        steps.sort_unstable();
        match place {
            Some(p) => {
                self.follow_ai_alone(p);
                self.ai_places.push(AiPlace {
                    place: p.to_path_buf(),
                    steps,
                });
            }
            None => self.ai_alone = steps,
        }
    }

    /// The folder goes back to the choice for every folder.
    pub fn follow_ai_alone(&mut self, place: &Path) {
        self.ai_places.retain(|p| p.place != place);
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
    fn ron_theme() {
        let mut s = Settings::default();
        let text = s.to_toml();
        assert!(!text.contains("ron_theme") && !text.contains("glass"));
        s.ron_theme = Some(RonTheme::DarkGlass);
        s.glass_opacity = Some(75);
        s.glass_free = true;
        let text = s.to_toml();
        assert!(text.contains("ron_theme = \"dark-glass\""));
        assert_eq!(Settings::from_toml(&text).unwrap(), s);
    }

    #[test]
    fn jira_accounts_links_and_branch_format() {
        let mut s = Settings::default();
        let text = s.to_toml();
        assert!(!text.contains("jira") && !text.contains("branch_format"));
        let account = |site: &str| JiraAccount {
            site: format!("https://{site}.atlassian.net"),
            email: "ana@acme.com".into(),
            name: "Ana".into(),
        };
        s.add_jira_account(account("acme"));
        s.add_jira_account(account("home"));
        s.add_jira_account(account("home"));
        assert_eq!(s.jira_accounts.len(), 2);
        let link = |place: &str, site: &str| JiraLink {
            place: place.into(),
            site: account(site).site,
            email: "ana@acme.com".into(),
            projects: vec!["WEB".into(), "API".into()],
            board: None,
        };
        s.set_jira_link(link("work", "home"));
        s.set_jira_link(link("work", "acme"));
        s.set_jira_link(link("mine", "home"));
        s.branch_format = Some("feature/{key}-{title}".into());
        s.branch_prefixes = Some(vec!["fix".into()]);
        let work = Path::new("work");
        s.set_ai_step(None, AiStep::Commit, true);
        s.set_ai_step(None, AiStep::Card, true);
        assert_eq!(s.ai_steps(work), [AiStep::Card, AiStep::Commit]);
        assert!(s.ai_own(work).is_none());
        // Its own choice starts from the general one and is apart from then on.
        s.set_ai_step(Some(work), AiStep::Card, false);
        s.set_ai_step(None, AiStep::Push, true);
        assert_eq!(s.ai_steps(work), [AiStep::Commit]);
        s.set_ai_step(Some(work), AiStep::Commit, false);
        assert!(s.ai_steps(work).is_empty() && s.ai_own(work).is_some());
        s.follow_ai_alone(work);
        assert_eq!(s.ai_steps(work).len(), 3);
        s.set_ai_step(Some(work), AiStep::Pr, true);
        s.branch_prefix = Some(String::new());
        let text = s.to_toml();
        assert!(!text.contains("token"));
        assert_eq!(Settings::from_toml(&text).unwrap(), s);
        assert_eq!(
            s.jira_link(Path::new("work")).unwrap().site,
            account("acme").site
        );
        s.remove_jira_account(&account("acme").site, "ana@acme.com");
        assert!(s.jira_link(Path::new("work")).is_none());
        assert!(s.jira_link(Path::new("mine")).is_some());
    }

    #[test]
    fn reads_the_single_jira_of_older_settings() {
        let old =
            "[jira]\nsite = \"https://acme.atlassian.net\"\nemail = \"a@b.c\"\nname = \"Ana\"\n";
        let s = Settings::from_toml(old).unwrap();
        assert_eq!(s.jira_accounts.len(), 1);
        assert_eq!(s.jira_accounts[0].name, "Ana");
        assert!(s.to_toml().contains("[[jira_accounts]]"));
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

    #[test]
    fn older_automatic_choices_are_kept() {
        let s = Settings::from_toml("ai_auto = ['a', 'b']\nai_auto_online = ['b']").unwrap();
        assert_eq!(s.ai_steps(Path::new("a")), [AiStep::Branch, AiStep::Commit]);
        assert_eq!(s.ai_steps(Path::new("b")), &AiStep::ALL[..5]);
        assert!(s.ai_steps(Path::new("c")).is_empty());
        assert_eq!(Settings::from_toml(&s.to_toml()).unwrap(), s);
    }

    #[test]
    fn a_broken_file_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("rumbo-config-broken-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");
        fs::write(&path, "theme = \"dark\"\nrecent_repos = [").unwrap();
        let settings = Settings::load_from(&path);
        assert_eq!(settings, Settings::default());
        settings.save_to(&path).unwrap();
        settings.save_to(&path).unwrap();
        let kept = fs::read_to_string(dir.join("settings.toml.bak")).unwrap();
        assert!(kept.contains("recent_repos = ["));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }
}
