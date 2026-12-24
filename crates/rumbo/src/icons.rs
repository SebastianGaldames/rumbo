//! Icons beyond the toolkit's default set: a few Lucide icons from the
//! toolkit's catalog, embedded on their own (not the whole catalog).

use std::borrow::Cow;

use gpui_kit::assets::{Assets, IconName, icon_assets};
use gpui_kit::{AssetSource, Result, SharedString};

icon_assets!(
    ExtraIcons,
    [
        Laptop,
        Cloud,
        Tag,
        Maximize2,
        Minimize2,
        Save,
        GitCommitHorizontal,
        Pencil,
        GitMerge,
        GitCompare,
        GitPullRequest,
        FileDiff,
        FileCode,
        Download,
        FolderPlus,
        Lock,
        GitBranchPlus,
        Archive,
        ArchiveRestore,
        Trash,
        Building2,
        Users,
        Globe,
        KeyRound,
        Monitor,
        SquareKanban,
        SquareTerminal,
        RotateCw,
        CloudDownload,
        CodeXml,
        List,
        Table2,
        GitBranch,
        CirclePlay,
        Sparkles
    ]
);

/// The default component icons plus [`ExtraIcons`].
pub struct AppAssets;

/// The app icon (`assets/icon`), shown in the top bar.
/// The app icon in a few sizes, each drawn ahead of time so it stays sharp
/// (scaling the large image down while drawing leaves jagged edges).
/// Pick the one about twice the size it is shown at.
pub const APP_ICON_SMALL: &str = "app/rumbo-48.png";
pub const APP_ICON_MEDIUM: &str = "app/rumbo-64.png";
pub const APP_ICON_LARGE: &str = "app/rumbo-128.png";
const APP_ICONS: [(&str, &[u8]); 3] = [
    (
        APP_ICON_SMALL,
        include_bytes!("../../../assets/icon/png/rumbo-48.png"),
    ),
    (
        APP_ICON_MEDIUM,
        include_bytes!("../../../assets/icon/png/rumbo-64.png"),
    ),
    (
        APP_ICON_LARGE,
        include_bytes!("../../../assets/icon/png/rumbo-128.png"),
    ),
];

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = APP_ICONS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

/// Icons of the extra set, by use.
pub const LIST: IconName = IconName::List;
pub const TABLE: IconName = IconName::Table2;
pub const BRANCH: IconName = IconName::GitBranch;
pub const RUNS: IconName = IconName::CirclePlay;
pub const SUGGEST: IconName = IconName::Sparkles;
pub const LOCAL: IconName = IconName::Laptop;
pub const REMOTE: IconName = IconName::Cloud;
pub const TAG: IconName = IconName::Tag;
pub const EXPAND: IconName = IconName::Maximize2;
pub const SHRINK: IconName = IconName::Minimize2;
pub const SAVE: IconName = IconName::Save;
pub const COMMIT: IconName = IconName::GitCommitHorizontal;
pub const EDIT: IconName = IconName::Pencil;
pub const MERGE: IconName = IconName::GitMerge;
pub const COMPARE: IconName = IconName::GitCompare;
pub const PULL_REQUEST: IconName = IconName::GitPullRequest;
pub const CHANGES_ONLY: IconName = IconName::FileDiff;
pub const WHOLE_FILE: IconName = IconName::FileCode;
pub const CLONE: IconName = IconName::Download;
pub const NEW_REPO: IconName = IconName::FolderPlus;
pub const PRIVATE: IconName = IconName::Lock;
pub const NEW_BRANCH: IconName = IconName::GitBranchPlus;
pub const STASH: IconName = IconName::Archive;
pub const POP: IconName = IconName::ArchiveRestore;
pub const DISCARD_ALL: IconName = IconName::Trash;
pub const ORG: IconName = IconName::Building2;
pub const SHARED: IconName = IconName::Users;
pub const BROWSER: IconName = IconName::Globe;
pub const TOKEN: IconName = IconName::KeyRound;
pub const SYSTEM_THEME: IconName = IconName::Monitor;
pub const TASKS: IconName = IconName::SquareKanban;
pub const TERMINAL: IconName = IconName::SquareTerminal;
pub const RELOAD: IconName = IconName::RotateCw;
pub const FETCH: IconName = IconName::CloudDownload;
pub const CODE: IconName = IconName::CodeXml;
