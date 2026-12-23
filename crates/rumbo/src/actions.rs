//! Keyboard actions and their default keys. `Mod` is Cmd on macOS and Ctrl
//! elsewhere.

use gpui_kit::{App, KeyBinding, actions};

actions!(
    rumbo,
    [
        OpenFolder,
        CloneRepo,
        ShowAbout,
        CreateRepo,
        AddGithubAccount,
        PopStash,
        ManageGithubAccounts,
        NewTab,
        CloseTab,
        NextTab,
        PrevTab,
        Reload,
        SearchCommits,
        SelectPrev,
        SelectNext,
        OpenItem,
        ClosePanel,
        ShowChanges,
        ShowBranches,
        ShowPullRequests,
        CreatePullRequest,
        ShowStash,
        ShowTasks,
        ShowRuns,
        ShowBoard,
        Tab1,
        Tab2,
        Tab3,
        Tab4,
        Tab5,
        Tab6,
        Tab7,
        Tab8,
        Tab9,
        CommandPalette,
        ShowShortcuts,
        SwitchBranch,
        NewBranch,
        ToggleStage,
        StageAll,
        Commit,
        Amend,
        Discard,
        Fetch,
        Pull,
        Push,
        PushTags,
        SaveStash,
        MergeBranch,
        RebaseBranch,
        CompareBranches,
        ShowConflicts,
        PrevConflict,
        NextConflict,
        UseMine,
        UseTheirs,
        UseBoth,
        ToggleDiffSize,
        SaveFile,
    ]
);

/// `Mod` plus a key: Cmd on macOS, Ctrl elsewhere.
#[cfg(target_os = "macos")]
macro_rules! m {
    ($key:literal) => {
        concat!("cmd-", $key)
    };
}
#[cfg(target_os = "macos")]
pub(crate) use m;
#[cfg(not(target_os = "macos"))]
macro_rules! m {
    ($key:literal) => {
        concat!("ctrl-", $key)
    };
}
#[cfg(not(target_os = "macos"))]
pub(crate) use m;

pub fn bind_keys(cx: &mut App) {
    let repo = Some("RepoView");
    cx.bind_keys([
        KeyBinding::new(m!("o"), OpenFolder, None),
        KeyBinding::new(m!("shift-o"), CloneRepo, None),
        KeyBinding::new(m!("shift-n"), CreateRepo, None),
        KeyBinding::new(m!("t"), NewTab, None),
        KeyBinding::new(m!("w"), CloseTab, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PrevTab, None),
        KeyBinding::new("f5", Reload, None),
        KeyBinding::new(m!("1"), Tab1, None),
        KeyBinding::new(m!("2"), Tab2, None),
        KeyBinding::new(m!("3"), Tab3, None),
        KeyBinding::new(m!("4"), Tab4, None),
        KeyBinding::new(m!("5"), Tab5, None),
        KeyBinding::new(m!("6"), Tab6, None),
        KeyBinding::new(m!("7"), Tab7, None),
        KeyBinding::new(m!("8"), Tab8, None),
        KeyBinding::new(m!("9"), Tab9, None),
        KeyBinding::new(m!("f"), SearchCommits, repo),
        KeyBinding::new("up", SelectPrev, repo),
        KeyBinding::new("down", SelectNext, repo),
        KeyBinding::new("enter", OpenItem, repo),
        KeyBinding::new("escape", ClosePanel, repo),
        KeyBinding::new(m!("alt-1"), ShowChanges, repo),
        KeyBinding::new(m!("alt-2"), ShowBranches, repo),
        KeyBinding::new(m!("alt-3"), ShowPullRequests, repo),
        KeyBinding::new(m!("alt-4"), ShowStash, repo),
        KeyBinding::new(m!("alt-5"), ShowTasks, repo),
        KeyBinding::new(m!("alt-6"), ShowRuns, repo),
        KeyBinding::new(m!("shift-j"), ShowBoard, None),
        KeyBinding::new(m!("/"), ShowShortcuts, None),
        KeyBinding::new(m!("k"), CommandPalette, repo),
        KeyBinding::new(m!("b"), SwitchBranch, repo),
        KeyBinding::new(m!("shift-b"), NewBranch, repo),
        KeyBinding::new(m!("shift-a"), StageAll, repo),
        KeyBinding::new(m!("enter"), Commit, repo),
        KeyBinding::new(m!("shift-enter"), Amend, repo),
        KeyBinding::new(m!("shift-backspace"), Discard, repo),
        KeyBinding::new(m!("shift-f"), Fetch, repo),
        KeyBinding::new(m!("shift-l"), Pull, repo),
        KeyBinding::new(m!("shift-p"), Push, repo),
        KeyBinding::new(m!("shift-s"), SaveStash, repo),
        KeyBinding::new("alt-up", PrevConflict, repo),
        KeyBinding::new("alt-down", NextConflict, repo),
        KeyBinding::new("alt-1", UseMine, repo),
        KeyBinding::new("alt-2", UseTheirs, repo),
        KeyBinding::new("alt-3", UseBoth, repo),
        KeyBinding::new(m!("shift-m"), ToggleDiffSize, repo),
        KeyBinding::new(m!("s"), SaveFile, repo),
        // Only while the list of changed files has the focus, so a space
        // typed in the commit message stays a space.
        KeyBinding::new("space", ToggleStage, Some("ChangesList")),
    ]);
}
