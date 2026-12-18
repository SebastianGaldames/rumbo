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
        Pencil,
        GitMerge,
        GitCompare,
        GitPullRequest,
        FileDiff,
        FileCode,
        Download,
        FolderPlus,
        Lock
    ]
);

/// The default component icons plus [`ExtraIcons`].
pub struct AppAssets;

/// The app icon (`assets/icon`), shown in the top bar.
pub const APP_ICON: &str = "app/rumbo.png";
const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icon/rumbo.png");

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == APP_ICON {
            return Ok(Some(Cow::Borrowed(APP_ICON_PNG)));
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
pub const LOCAL: IconName = IconName::Laptop;
pub const REMOTE: IconName = IconName::Cloud;
pub const TAG: IconName = IconName::Tag;
pub const EXPAND: IconName = IconName::Maximize2;
pub const SHRINK: IconName = IconName::Minimize2;
pub const SAVE: IconName = IconName::Save;
pub const EDIT: IconName = IconName::Pencil;
pub const MERGE: IconName = IconName::GitMerge;
pub const COMPARE: IconName = IconName::GitCompare;
pub const PULL_REQUEST: IconName = IconName::GitPullRequest;
pub const CHANGES_ONLY: IconName = IconName::FileDiff;
pub const WHOLE_FILE: IconName = IconName::FileCode;
pub const CLONE: IconName = IconName::Download;
pub const NEW_REPO: IconName = IconName::FolderPlus;
pub const PRIVATE: IconName = IconName::Lock;
