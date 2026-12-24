# Rumbo UI strings, English.

## Top bar
open-folder = Open folder
opening = Opening…
# Label of the button that switches to the other language, in that language.
no-project = No folder
switch-project = Switch project
project-summary = Summary
start-tab = Start
new-tab = New tab
close-tab = Close tab
fetch = Fetch
pull = Pull
push = Push
later-milestone = Coming in a later version
detached = no branch
reload = Reload

## Start screen
start-open = Open…
start-clone = Clone…
start-create = Create…
start-tagline = A simple client for Git. Open a repository, or a folder with several, to begin.
start-projects = Projects
start-recent = Recent repositories
start-empty = Nothing here yet. Open a repository, or a folder that holds repositories to group them as a project.
project-repo-count = { $count ->
    [one] 1 repository
   *[other] { $count } repositories
}
opened-ago = opened { $when }
no-repos-found = No repositories found in this folder or two levels below it.

## Left column
section-changes = Changes
section-branches = Branches
section-tags = Tags
section-prs = Pull requests
section-stash = Stash
filter-branches = Filter branches
branches-local = Local
branches-remote = Remote
branches-show-more = +{ $count } more
branches-show-fewer = Show fewer
no-tags = No tags yet.
nothing-to-commit = Nothing to commit.
merged = merged
current = current

## Graph
uncommitted = { $count ->
    [one] Uncommitted changes (1)
   *[other] Uncommitted changes ({ $count })
}
folded-commits = { $count } commits
search-commits = Search commits: message, author or id
search-results = { $count ->
    [one] 1 commit found
   *[other] { $count } commits found
}
search-none = No commit matches.

## Detail panel
detail-author = Author
detail-date = Date
detail-commit = Commit
detail-parents = Parents
detail-files = Files
pick-file = Choose a file to see what changed.
diff-binary = Binary file: no text to compare.
diff-too-large = Too large to compare ({ $size } MB).
diff-skipped = { $count ->
    [one] 1 unchanged line
   *[other] { $count } unchanged lines
}
diff-same = No differences.
close-panel = Close panel
change-added = added
change-modified = modified
change-deleted = deleted
change-renamed = renamed
change-untracked = new
change-conflicted = conflict
renamed-from = from { $path }

## Project summary
summary-repo = Repository
summary-branch = Branch
summary-base = Compared to main
summary-remote = Remote
summary-changes = Changes
summary-ahead-behind = { $ahead } ahead · { $behind } behind
summary-on-base = on main
summary-remove = Remove from the list
summary-close = Close
summary-close-tip = Close this folder and all its tabs
summary-close-loose-tip = Close the repositories without a folder and their tabs
summary-editor = Editor
summary-terminal = Terminal
summary-reload = Refresh
summary-reload-tip = Read each repository's status again, without contacting the remote
update-ask-title = Update Rumbo automatically?
update-ask-body = When it opens, Rumbo will check GitHub for a new version, download it in the background (only if it is signed by the project) and install it when it closes. Nothing about you is sent. You can change this anytime in Settings.
update-ask-yes = Yes, update by itself
update-ask-no = No, thanks
update-ready = Rumbo { $version } is ready: it installs when Rumbo closes.
update-restart = Restart to update
settings-updates = Updates
settings-updates-on = Automatic
settings-updates-off = Off
settings-updates-about = Version { $version }. When it opens, it looks for a new version, downloads it and installs it when it closes.
settings-updates-checking = Looking for a new version…
settings-updates-downloading = Downloading Rumbo { $version }…
settings-updates-latest = You have the latest version ({ $version }).
settings-updates-failed = Could not check for or download a new version. It will try again the next time Rumbo opens.
settings-updates-manual = Version { $version }. This copy does not update itself (built from source, installed with the .msi or with the system's package manager): download new versions from GitHub.
summary-empty = No repositories listed. Open them from "+" and they show here.
open-repo-page = Open { $name } in the browser
open-editor = Open in { $editor }
open-editor-none = No code editor was found on this computer
open-editor-failed = { $editor } could not be opened: { $error }
choose-account = Choose who commits and pushes here
account-now = Commits and pushes here go as { $name } ({ $email })
account-git = As in your Git
account-chosen = From now on, commits and pushes in this repository go as { $name } ({ $email }).
account-back = This repository uses the name and email of your Git again.
account-failed = The account could not be changed
choose-editor = Choose an editor
open-terminal-repo = Open a terminal in this repository
open-terminal-folder = Open a terminal in the project's folder
terminal-failed = Could not open a terminal: { $error }
fetch-all = Fetch all

## Errors and empty states
not-a-repo = This folder is not a repository.
git-not-run = Could not run git: { $error }
read-failed = Could not read the repository: { $error }
no-commits = This repository has no commits yet.

## Branch status
status-ahead = { $count ->
    [one] 1 commit ahead of { $base }
   *[other] { $count } commits ahead of { $base }
}
status-behind = { $count ->
    [one] 1 commit behind { $base }
   *[other] { $count } commits behind { $base }
}
status-on-base = You're on the base branch
status-no-base = No base branch (main or master)
status-sync = { $push } to push · { $pull } to pull
status-no-upstream = No remote branch
status-no-changes = No pending changes
status-changed-files = { $count ->
    [one] 1 changed file
   *[other] { $count } changed files
}

## Relative time
time-just-now = just now
time-minutes = { $n } min ago
time-hours = { $n } h ago
time-days = { $n } d ago
time-months = { $n } mo ago
time-years = { $n } y ago

## Changes and commit
changes-staged = Staged
changes-unstaged = Not staged
changes-none-staged = Nothing staged yet. Check the files or blocks you want in the commit.
changes-none-unstaged = No changes left to stage.
changes-split = Drag up or down to give one list more room. Double click: back to the middle
stage-all = Stage all
unstage-all = Unstage all
stage-file = Stage file
unstage-file = Unstage file
stage-hunk = Stage this block
unstage-hunk = Unstage this block
new-file-whole = New file: it is staged whole
discard = Discard
discard-file = Discard the file's changes
discard-new-file = Delete the new file
discard-hunk = Discard this block
discard-all = Discard all changes not staged
confirm-discard-all-title = Discard all changes not staged?
confirm-discard-all-body = { $count ->
    [one] 1 file goes back to how it was (a new file is deleted).
   *[other] { $count } files go back to how they were (new files are deleted).
} Staged changes are kept. This cannot be undone.
discard-only-unstaged = Only changes that are not staged can be discarded. Unstage the file first.
confirm-discard-file-title = Discard the changes to { $file }?
confirm-discard-file-body = The changes not staged in this file are lost and cannot be recovered.
confirm-discard-new-title = Delete { $file }?
confirm-discard-new-body = It is a new file Git does not keep yet. It is deleted from the folder and cannot be recovered.
confirm-discard-hunk-title = Discard this block?
confirm-discard-hunk-body = The lines of this block go back to how they were. The change cannot be recovered.
commit-summary = Commit summary (required)
commit-description = Description (optional)
commit-amend = Amend the last commit
commit-button = Commit
commit-button-count = { $count ->
    [one] Commit 1 file
   *[other] Commit { $count } files
}
commit-amend-button = Amend commit
commit-need-summary = Write a summary for the commit.
commit-need-staged = Stage at least one file to commit.
commit-no-head = There are no commits to amend yet.
commit-hint = { $keys } to commit
amend-hint = The last commit is replaced with this message and what is staged.
commit-done = Committed: { $summary }
commit-amended = Commit amended: { $summary }
working = Working…
cancel = Cancel
ok = Got it
delete = Delete
rename = Rename

## Branches and tags
branch-new = New branch
branch-new-title = Create branch
branch-new-from = From { $from }
branch-name = Branch name
branch-switch-after = Switch to the new branch
branch-create = Create branch
branch-created = Branch { $name } created
branch-switch = Switch to this branch
branch-switch-to = Switch to { $name }
branch-switched = You are now on { $name }
branch-switched-carry = You are now on { $name }. Your uncommitted changes came along.
branch-switched-stash = You are now on { $name }. Your changes were saved in a stash: "Pop" brings them back.
switch-changes-title = Switch to { $name }?
switch-changes-body = You have { $count ->
    [one] one uncommitted change
   *[other] { $count } uncommitted changes
}. Rumbo can save them in a stash first (an automatic one, which "Pop" brings back later), or bring them along to { $name }.
switch-stash = Stash and switch
switch-carry = Bring them along
auto-stash-message = Automatic stash: { $from } before switching to { $to }
branch-create-here = Create branch here…
branch-create-from = Create branch from here…
branch-rename = Rename…
branch-rename-title = Rename branch { $name }
branch-renamed = The branch is now called { $name }
branch-delete = Delete…
branch-delete-title = Delete branch { $name }?
branch-delete-body = It is deleted in this repository only. Its commits stay on the other branches that have them.
branch-delete-unmerged-title = Branch { $name } has work no other branch has
branch-delete-unmerged-body = It has commits that are on no other branch. If you delete it anyway, those commits may be lost.
branch-delete-force = Delete anyway
branch-deleted = Branch { $name } deleted
branch-remote-label = remote
name-empty = Type a name.
name-invalid = That name does not work: no spaces or ~ ^ : ? * [ \, not starting with "-" and not ending in "/" or ".".
name-exists = One with that name already exists.
tag-create-here = Create tag here…
tag-new-title = Create tag
tag-on = On { $commit }
tag-name = Tag name (for example v1.0)
tag-annotated = Annotated tag (with a message)
tag-message = Tag message
tag-create = Create tag
tag-created = Tag { $name } created
tag-delete = Delete tag…
tag-delete-title = Delete tag { $name }?
tag-delete-body = It is deleted in this repository only; if it was already pushed to a remote, it stays there.
tag-deleted = Tag { $name } deleted
copy-commit-id = Copy commit id

## Git errors
error-title-stage = Could not stage
error-title-unstage = Could not unstage
error-title-discard = Could not discard
error-title-commit = The commit was not made
error-title-switch = Did not switch to { $name }
error-title-branch = Could not finish the branch operation
error-title-tag = Could not finish the tag operation
problem-local-changes = You have uncommitted changes in these files that this operation would overwrite. Commit them, save them in a stash or discard them first. Nothing was changed.
problem-untracked = There are new files this operation would overwrite. Move, commit or delete them first. Nothing was changed.
problem-not-merged = The branch has commits that are on no other branch.
problem-exists = A branch or tag with that name already exists.
problem-invalid-name = That name is not allowed for a branch or tag.
problem-branch-in-use = You cannot delete the branch you are on (or one open in another worktree). Switch branches first.
problem-nothing-to-commit = Nothing is staged for the commit.
problem-identity = Git does not know your name and email. Set them with "git config --global user.name" and "user.email".
problem-patch = The file changed meanwhile and the block no longer fits. It was read again: try once more.
problem-locked = Another Git program is using this repository. Wait for it to finish and try again.
problem-unmerged = A merge or rebase is half done, with unresolved conflicts.
problem-signing = Signing failed. Check your signing setup (GPG or SSH).
problem-hook = A hook of the repository (a script that checks each commit) stopped it. This is what it said:
problem-unknown = Git could not finish the operation.
problem-auth = The server did not accept your login. Rumbo never stores passwords: git uses your own. Run "git fetch" once in a terminal so git can ask for your credentials (or set up Git Credential Manager), then try again.
problem-ssh = The server refused your SSH key, or it does not trust the server yet. Check your key with "ssh -T git@<server>" in a terminal (it also lets you accept the server the first time), then try again.
problem-network = Could not reach the server. Check your internet connection or VPN, and the remote's address ("git remote -v").
problem-remote-not-found = The remote repository does not exist, or you do not have access to it. Check its address with "git remote -v".
problem-no-upstream = This branch does not follow a remote branch yet. Push it once to publish it.
problem-no-remote = This repository has no remote. Add one with "git remote add origin <address>".
problem-push-rejected = The remote has commits you do not have. Pull first, then push again.
problem-pull-diverged = Both your branch and the remote have new commits. Choose merge or rebase.
problem-dirty = You have uncommitted changes. Commit them or save them in a stash first.
problem-detached = No branch is checked out. Switch to a branch first.
files-affected = Files:
show-raw = Show git's original text
hide-raw = Hide the original text

## Command palette
palette-placeholder = Search an action, branch or commit…
palette-branches-placeholder = Switch to branch…
palette-actions = Actions
palette-branches = Branches
palette-commits = Commits
palette-empty = Nothing matches.
action-stage-all = Stage all
action-commit = Commit
action-amend = Amend the last commit
action-discard = Discard the chosen changes
action-new-branch = Create branch…
action-switch-branch = Switch branch…
action-show-changes = Show uncommitted changes
action-search = Search commits
action-reload = Reload
action-shortcuts = Keyboard shortcuts
palette-merge-placeholder = Merge which branch into the current one…
palette-rebase-placeholder = Rebase the current branch onto…
palette-compare-placeholder = Compare the current branch with…
action-fetch = Fetch
action-pull = Pull
action-push = Push
action-push-tags = Push tags
action-merge = Merge a branch into the current one…
action-rebase = Rebase the current branch onto…
action-compare = Compare branches…
action-stash = Save changes in a stash
action-pop-stash = Pop the latest stash
action-conflicts = Show conflicts

## Keyboard shortcuts
shortcuts-title = Keyboard shortcuts
shortcuts-general = General
shortcuts-navigation = Navigation
shortcuts-changes = Changes and commit
shortcuts-branches = Branches
sc-open = Open repository or folder
sc-new-tab = New tab
sc-close-tab = Close tab
sc-next-tab = Next / previous tab
sc-goto-tab = Go to tab N (1 to 9)
sc-palette = Command palette
sc-shortcuts = Keyboard shortcuts
sc-reload = Reload
sc-sections = Changes, Branches, Pull requests, Stash, Tasks (1 to 5)
sc-move = Move through commits or files
sc-open-item = Open details
sc-close-panel = Close panel
sc-search = Search commits
sc-toggle-stage = Stage or unstage the chosen file or block
sc-stage-all = Stage all
sc-commit = Commit
sc-amend = Amend the last commit (twice: review, then confirm)
sc-discard = Discard the file's or block's changes (asks first)
sc-switch-branch = Switch branch
sc-new-branch = Create branch
shortcuts-conflicts = Conflicts
sc-fetch = Fetch
sc-pull = Pull
sc-push = Push
sc-stash = Save a stash
sc-conflict-move = Previous / next conflict
sc-use-mine = Use mine
sc-use-theirs = Use theirs
sc-use-both = Use both
tag-push = Push the tag

## Sync (fetch, pull, push)
fetch-tip = Bring new commits and branches from the remote (changes none of yours)
pull-tip = Bring the new commits of this branch's remote into it
push-tip = Send your new commits on this branch to the remote
toolbar-new-branch = New branch
toolbar-new-branch-tip = Create a branch from the selected commit, or from the current one
toolbar-stash = Stash
toolbar-stash-tip = Put your uncommitted changes aside in a stash
toolbar-pop = Pop
toolbar-pop-tip = Apply and delete the latest stash: { $message }
toolbar-pop-none = No stashes to bring back
fetch-all-tip = Fetch what is new on the remote for every repository
busy-fetch = Fetching…
busy-pull = Pulling…
busy-push = Pushing…
busy-merge = Merging…
busy-rebase = Rebasing…
busy-continue = Finishing…
busy-abort = Cancelling…
fetch-nothing = Nothing new on the remote.
fetch-done = { $count ->
    [one] Fetched: 1 branch or tag is new or moved
   *[other] Fetched: { $count } branches or tags are new or moved
}{ $removed ->
    [0] .
    [one] , and 1 deleted remote branch was removed.
   *[other] , and { $removed } deleted remote branches were removed.
}
fetch-row-waiting = Waiting to fetch…
fetch-row-nothing = Fetched: nothing new
fetch-row-done = { $count ->
    [one] Fetched: 1 branch or tag updated
   *[other] Fetched: { $count } branches or tags updated
}
fetch-row-no-remote = No remote to fetch from
fetch-row-auth = Could not log in to the server
fetch-row-network = Could not reach the server
fetch-row-not-found = The remote repository was not found
fetch-row-failed = Could not fetch
pull-up-to-date = Already up to date with the remote.
pull-done = { $count ->
    [one] Pulled 1 commit from { $from }.
   *[other] Pulled { $count } commits from { $from }.
}
pull-diverged-title = Both sides have new commits
pull-diverged-body = Your branch and the remote each have commits the other lacks, and your git settings do not say how to join them. Merge keeps both histories with a merge commit; rebase redoes your commits on top of the remote's. If unsure, choose merge. (To decide once and for all: git config --global pull.rebase false, or true.)
pull-merge = Merge
pull-rebase = Rebase
push-nothing = Nothing to push: { $target } already has all your commits.
push-done = { $count ->
    [0] Pushed to { $target }.
    [one] Pushed 1 commit to { $target }.
   *[other] Pushed { $count } commits to { $target }.
}
push-tags-done = Tags pushed to { $remote }.
push-tag-done = Tag { $name } pushed to { $remote }.
push-rejected-title = The remote has commits you do not have
push-rejected-body = Someone pushed to this branch since you last pulled, so the remote refused your commits (Rumbo never overwrites the remote). Pull those changes first, then push again.
pull-first = Pull now
publish = Publish
publish-title = Publish { $branch } to { $remote }?
publish-body = { $branch } does not exist on { $remote } yet. It will be created there { $count ->
    [0] at your current commit
    [one] with your 1 new commit
   *[other] with your { $count } new commits
}, and later pushes and pulls will use it.

## Merge and rebase
merge = Merge
rebase = Rebase
branch-merge-into = Merge into { $current }
branch-rebase-onto = Rebase { $current } onto this
branch-compare = Compare with the current branch
branch-compare-other = Compare with another branch…
merge-title = Merge { $name } into { $current }?
merge-body = The commits of { $name } that { $current } lacks come into { $current }. If both changed the same lines, Rumbo shows the conflicts so you choose what stays, and you can cancel the merge until it is finished.
rebase-title = Rebase { $current } onto { $name }?
rebase-body = Your commits on { $current } that { $name } lacks are redone, one by one, on top of { $name }. They get new ids: if you already pushed them, prefer a merge. If there are conflicts you resolve them commit by commit, and you can cancel the rebase until it is finished.
merge-done = Merged { $name } into { $current }.
merge-up-to-date = { $current } already has everything from { $name }.
rebase-done = { $current } is now on top of { $name }.
rebase-up-to-date = { $current } is already on top of { $name }.
error-title-fetch = Could not fetch
error-title-pull = Could not pull
error-title-push = Could not push
error-title-merge = Could not merge
error-title-rebase = Could not rebase
error-title-continue = Could not finish
error-title-abort = Could not cancel
error-title-conflict = Could not save the resolution
error-title-stash = The stash operation failed
stopped-with-conflicts = { $count ->
    [one] Stopped with conflicts in 1 file. Choose what stays.
   *[other] Stopped with conflicts in { $count } files. Choose what stays.
}

## Conflicts
banner-merge = Merging { $name }
banner-merge-remote = Pulling: merging { $name } from the remote
conflict-remote-branch = { $name } (remote)
banner-rebase = Rebasing { $name }
banner-cherry-pick = Cherry-pick in progress
banner-revert = Revert in progress
banner-stash = Conflicts from applying a stash
banner-conflicts = { $count ->
    [one] 1 file with conflicts
   *[other] { $count } files with conflicts
}
banner-ready-merge = No conflicts left: finish the merge to make its commit.
banner-ready-rebase = No conflicts left: continue the rebase.
banner-ready-cherry-pick = No conflicts left: continue the cherry-pick.
banner-ready-revert = No conflicts left: continue the revert.
banner-ready-stash = No conflicts left.
banner-resolve = Resolve conflicts
continue-merge = Finish the merge
continue-rebase = Continue the rebase
continue-cherry-pick = Continue the cherry-pick
continue-revert = Continue the revert
continue-stash = Done
abort-merge = Cancel the merge
abort-rebase = Cancel the rebase
abort-cherry-pick = Cancel the cherry-pick
abort-revert = Cancel the revert
abort-stash = Undo the stash changes
abort-merge-title = Cancel the merge?
abort-merge-body = Everything goes back to how it was before the merge started. The conflict resolutions you made are lost.
abort-rebase-title = Cancel the rebase?
abort-rebase-body = Your branch goes back to how it was before the rebase started. The conflict resolutions you made are lost.
abort-cherry-pick-title = Cancel the cherry-pick?
abort-cherry-pick-body = Everything goes back to how it was before the cherry-pick started.
abort-revert-title = Cancel the revert?
abort-revert-body = Everything goes back to how it was before the revert started.
abort-stash-title = Undo the stash's changes?
abort-stash-body = The files of the stash go back to the last commit and the resolutions you made are lost. The stash is kept, so you can apply it again.
finished-merge = Merge finished.
finished-rebase = Rebase finished.
finished-cherry-pick = Cherry-pick finished.
finished-revert = Revert finished.
finished-stash = Conflicts resolved.
aborted-merge = Merge cancelled: everything is as before.
aborted-rebase = Rebase cancelled: your branch is as before.
aborted-cherry-pick = Cherry-pick cancelled.
aborted-revert = Revert cancelled.
aborted-stash = The stash's changes were undone; the stash is kept.
conflicts-title = Conflicts
conflicts-files-left = { $count ->
    [one] 1 file still has conflicts
   *[other] { $count } files still have conflicts
}
conflicts-none-left = No conflicts left
conflict-pick-file = Choose a file with conflicts.
conflict-block = Conflict { $n } of { $total }
conflict-pending-blocks = { $count ->
    [0] All { $total } resolved
    [one] 1 of { $total } left in this file
   *[other] { $count } of { $total } left in this file
}
conflict-mine = Mine
conflict-theirs = Theirs
conflict-use-mine = Use mine
conflict-use-theirs = Use theirs
conflict-use-both = Use both
conflict-edit = Edit by hand
conflict-edit-file = Edit the whole file
conflict-whole-mine = Use my whole version
conflict-whole-theirs = Use their whole version
conflict-mark-resolved = Mark as resolved
conflict-resolved = Resolved
conflict-undo = Undo
conflict-side-empty = (nothing)
conflict-your-commit = your commit
conflict-onto = the branch underneath
conflict-folder = your folder
conflict-stash = the stash
conflict-no-markers = This file has no conflict marks: it may be binary, not in UTF-8, or one side deleted it. Keep one side's version, or edit it outside Rumbo and mark it as resolved.
conflict-changed = The file changed outside Rumbo, so nothing was written. Here it is as it is now: choose again.
conflict-file-resolved = { $name } resolved.
conflict-edit-block-title = Edit conflict { $n }
conflict-edit-file-title = Edit { $name }
conflict-edit-block-hint = Write what this part should say. Both sides are below to start from.
conflict-edit-file-hint = Remove the <<<<<<<, ======= and >>>>>>> marks when you are done; once none are left the file counts as resolved.
conflict-keys = { $move } move · { $pick } mine, theirs, both
save = Save

## Stash
stash-empty = No stashes saved.
stash-save-title = Save changes in a stash
stash-save-context = Your uncommitted changes are put aside and the folder goes back to the last commit. Apply the stash later to get them back.
stash-message = Message (optional)
stash-untracked = Include new files
stash-save = Save in stash
stash-saved = Changes saved in a stash.
stash-nothing = There are no changes to save.
stash-apply = Apply
stash-pop = Apply and delete
stash-view = View changes
stash-drop = Delete…
stash-drop-title = Delete the stash "{ $name }"?
stash-drop-body = Its changes are lost for good.
stash-applied = Stash applied; it is still saved.
stash-popped = Stash applied and deleted.
stash-dropped = Stash deleted.

## Compare and file history
compare-title = Compare branches
compare-pick = Choose a branch
compare-pick-both = Choose two branches to compare.
compare-swap = Swap
compare-summary = { $a } has { $ahead } commits that { $b } lacks; { $b } has { $behind } that { $a } lacks.
compare-only = Only in { $name } · { $count }
compare-none = None.
compare-files = Files that differ · { $count }
compare-same-files = The files are the same.
file-history = File history
history-title = History of { $name }
history-count = { $count ->
    [one] 1 commit changed it
   *[other] { $count } commits changed it
}
history-empty = No commit changed this file yet.

## Pull requests (GitHub through gh, GitLab through glab)
action-show-prs = Show pull requests
action-create-pr = Create pull request…
pr-filter-open = Open
pr-other-account = GitHub CLI is using the account { $login }. If this repository belongs to another of your accounts, switch to it:
pr-switch-account = Use { $login }
pr-switch-title = Switch GitHub CLI to { $login }?
pr-switch-body = GitHub CLI (gh) will use this account from now on, in Rumbo and everywhere else (terminals, other apps). You can switch back the same way, or with "gh auth switch".
pr-switch-ok = Switch account
pr-switch-failed = Could not switch the account
pr-filter-mine = Mine
pr-refresh = Refresh pull requests
pr-none-open = No open pull requests.
pr-none-mine = You have no open pull requests.
prs-no-remote = This repository has no remote, so it has no pull requests.
prs-not-forge = The remote ({ $host }) is not on GitHub or GitLab. Pull requests work with GitHub and GitLab only.
prs-not-installed = To see { $forge } pull requests, install { $tool } ({ $url }) and log in once in a terminal:
prs-not-logged-in = { $tool } is installed but not logged in to { $host }. Run this once in a terminal, then refresh:
pr-state-open = Open
pr-state-draft = Draft
pr-state-closed = Closed
pr-state-merged = Merged
pr-checks-passing = Checks passed
pr-checks-failing = Checks failed
pr-checks-cancelled = Checks cancelled
pr-checks-pending = Checks running
pr-review-approved = Approved
pr-review-changes = Changes requested
pr-review-required = Review required
pr-approvals = { $count ->
    [one] 1 approval
   *[other] { $count } approvals
}
pr-opened-by = Opened by { $author } { $when }
pr-open-browser = Open in browser
pr-checkout = Check out branch
pr-checkout-tip = Switch to { $branch } here, like switching branches
pr-tab-commits = Commits ({ $count })
pr-tab-files = Files ({ $count })
pr-no-description = No description.
pr-no-commits = No commits.
pr-no-files = No changed files.
pr-commits-hint = Click a commit to find it in the graph (if it was fetched).
pr-tab-talk = Conversation ({ $count })
pr-tab-checks = Checks ({ $count })
pr-comment = Comment
pr-comment-placeholder = Write a comment (Markdown)
pr-approve = Approve
pr-ask-changes = Request changes
pr-ask-changes-tip = Write what should change first
pr-own = This one is yours: only someone else can approve it.
pr-said-approved = Approved
pr-said-changes = Requested changes
pr-said-reviewed = Reviewed
pr-conflicts = Has conflicts
pr-no-checks = No checks.
pr-check-ok = Passed
pr-check-failed = Failed
pr-check-cancelled = Cancelled
pr-check-skipped = Skipped
pr-check-running = Running
pr-retry = Try again
pr-rerun = Run again what did not pass
pr-more = More
pr-merge = Merge
pr-ready = Ready for review
pr-to-draft = Turn into a draft
pr-edit = Edit title and description
pr-edit-title = Edit #{ $number }
pr-edit-save = Save
pr-close = Close without merging
pr-close-title = Close #{ $number } without merging?
pr-close-body = Its changes will not go in. The branch stays, and you can open it again.
pr-reopen = Open again
pr-delete-branch = Delete branch
pr-delete-branch-title = Delete { $branch }?
pr-delete-branch-body = It is deleted on the remote and on this computer. Its commits are already in the base branch. Pull requests that go into it are pointed to the base branch first.
pr-delete-branch-unmerged = It is deleted only on the remote. Its changes were never merged: if you have the branch on this computer, it stays.
pr-merge-title = Merge #{ $number }
pr-merge-about = The changes of { $head } go into { $base } for everyone.
pr-merge-conflicts = It has conflicts with { $base }. Check out its branch, merge { $base } into it, solve them and push.
pr-merge-blocked = A rule of { $base } is not met yet, such as a review or a check: it may be refused.
pr-merge-behind = { $base } has newer commits: it may ask you to update the branch first.
pr-merge-checks-failing = Some checks failed.
pr-merge-checks-cancelled = Some checks were cancelled before they ended.
pr-merge-checks-pending = Some checks are still running.
pr-merge-commit = Keep every commit, joined by a merge commit
pr-merge-squash = Join them into a single commit
pr-merge-rebase = Copy the commits on top of the base, without a merge commit
pr-merge-delete = Then delete { $branch }, on the remote and here
pr-merge-above = On top of this one: { $list }. Before deleting the branch, Rumbo points them to { $base }.
pr-merge-above-copied = With this way of merging, { $list } may show repeated changes or conflicts. Keeping every commit avoids it.
pr-merged = #{ $number } is now in { $base }
pr-queued = #{ $number } will be merged into { $base } when its turn comes
pr-moved = Pointed to the base branch: { $list }
pr-branch-deleted = Branch deleted
pr-branch-deleted-remote = Branch deleted on the remote. The one on this computer stays: it may have commits of its own, or be in use.
pr-branch-not-deleted = The branch was not deleted
pr-branch-not-ours = The branch was not deleted: it is a main branch or belongs to another copy of the repository.
pr-branch-moved = The branch was not deleted: it has newer commits.
pr-branch-needed = The branch was not deleted: { $list } goes into it.
pr-done-comment = Comment sent to #{ $number }
pr-done-approve = You approved #{ $number }
pr-done-changes = You requested changes on #{ $number }
pr-done-close = #{ $number } closed
pr-done-reopen = #{ $number } open again
pr-done-ready = #{ $number } is ready for review
pr-done-draft = #{ $number } is a draft now
pr-done-edit = #{ $number } updated
pr-done-rerun = The checks are running again
pr-action-failed = It could not be done on #{ $number }
busy-pr = Working on the pull request…
forge-own-pr = You cannot approve or request changes on your own pull request.
forge-not-mergeable = It cannot be merged as it is: it may have conflicts, be a draft, or lack a review or a check.
forge-head-changed = Its branch got new commits since you opened it. Look at them and try again.
busy-checkout = Checking out…
busy-create-pr = Creating…
pr-checked-out = Switched to { $branch }
pr-checked-out-carry = Switched to { $branch } (your uncommitted changes came along)
error-title-pr-checkout = Could not check out #{ $number }
pr-create-title = Create pull request
mr-create-title = Create merge request
pr-publish-first-title = Publish the branch first?
pr-publish-first-body = { $branch } is not on { $remote } yet. A pull request needs the branch there, so it will be published first.
pr-publish-and-continue = Publish and continue
pr-push-first-title = Push your commits first?
pr-push-first-body = { $count ->
    [one] 1 commit is
   *[other] { $count } commits are
} not on { $target } yet, so the pull request would not include { $count ->
    [one] it
   *[other] them
}.
pr-push-and-continue = Push and continue
pr-continue-without-push = Continue without pushing
pr-form-from = From
pr-form-title = Title
pr-form-title-placeholder = What this change does
pr-form-body = Description
pr-form-body-placeholder = Why, what changed, how to try it (Markdown)
pr-form-draft = Create as draft
pr-form-note = It goes into { $base }. Reviewers, labels and the rest can be set on the website.
pr-form-create = Create
pr-form-title-empty = Write a title.
pr-form-same-branch = Pick a base branch other than the current one.
pr-created = Pull request #{ $number } created
mr-created = Merge request !{ $number } created
pr-created-no-number = Pull request created
mr-created-no-number = Merge request created
pr-create-failed = Could not create the pull request
mr-create-failed = Could not create the merge request
forge-not-installed = { $tool } is not installed. Get it from { $url } and log in once in a terminal.
forge-not-logged-in = { $tool } is not logged in, or its login expired. Run this in a terminal, then try again:
forge-network = Could not reach { $forge }. Check your internet connection and try again.
forge-no-permission = Your account does not have permission to do this in this repository.
forge-not-found = Not found. It may have been deleted, or your account cannot see it.
forge-already-exists = A pull request for this branch already exists.
forge-not-pushed = The branch is not on the remote, or it has nothing new compared to the base branch.
forge-unknown = { $tool } could not do it. Its own message is below.
pr-open-existing = Open the existing one
show-raw-tool = Show the tool's original message
hide-raw-tool = Hide the original message

## Branch column and drag and drop
label-tag = Tag
label-current = Current branch
label-local = On this computer
label-remote = On { $remote } · { $host }
label-remote-only = Only on the remote
remote-local-folder = local folder
dnd-merge = Merge { $name } into { $target }
dnd-merge-switch = Switch to { $target } and merge { $name } there
dnd-rebase = Rebase { $name } onto { $target }
dnd-rebase-switch = Switch to { $name } and rebase it onto { $target }
dnd-compare = Compare { $name } with { $target }
dnd-create-pr = Create a pull request from { $name }
dnd-pr-switch-body = To create the pull request, Rumbo first switches to { $name } (your uncommitted changes come along if they don't clash). Then it checks the branch is on the remote.
dnd-switch-and-continue = Switch and continue
switch-first = Rumbo first switches to { $name }; if your uncommitted changes clash with that branch, it doesn't switch and tells you.

## Large diffs and editing
diff-changes-only = Changes only
diff-whole-file = Whole file
diff-expand = Enlarge the diff
diff-shrink = Back to normal size
diff-open-file = Open this file large
edit-block = Edit this block
edit-block-title = Editing block { $number } · lines { $from }–{ $to }
edit-block-hint = Change the block as you like and save. What you leave replaces those lines of the file.
edit-cancel = Cancel editing
edit-save = Save
edit-save-tip = Save the file ({ $keys })
edit-unsaved = Unsaved
edit-saved = Saved { $file }
edit-save-failed = Could not save
edit-binary = This file is not text: it can't be edited here.
edit-not-utf8 = This file is not UTF-8: Rumbo doesn't edit it, so its encoding stays as it is.
edit-too-large = The file is too large to edit here ({ $size } MB).
edit-missing = The file is no longer in the folder.
edit-changed = The file changed since you opened it: the block is not the same any more. Open it again and retry.
edit-io = Could not read or write the file: { $error }
unsaved-title = You have unsaved edits in { $file }
unsaved-body = If you go on without saving, they are lost. What should Rumbo do?
unsaved-discard = Discard
unsaved-save = Save
unsaved-close-body = Closing the tab discards what you didn't save.
unsaved-close = Close anyway
unsaved-quit-body = Closing Rumbo discards what you didn't save.
edit-conflict-title = { $file } changed on disk
edit-conflict-body = Another program changed it while you were editing. Which version do you keep?
edit-conflict-reload = Use the one on disk
edit-conflict-overwrite = Save mine
sc-expand-diff = Enlarge or shrink the diff
sc-save = Save the file you're editing
action-expand-diff = Enlarge the diff
action-save = Save file

# Cloning and creating repositories
clone-title = Clone a repository
clone-ok = Clone
clone-busy = Cloning…
clone-url = Repository address
clone-url-placeholder = https://github.com/user/project.git or git@…
clone-url-empty = Type the address of the repository to clone.
clone-starting = Connecting…
clone-not-found = No repository was found at that address, or you do not have access to it. Check that it is spelled right.
create-title = Create a repository
create-ok = Create
create-busy = Creating…
repo-parent = Save in
repo-parent-change = Change…
repo-name = Folder name
repo-name-placeholder = my-project
repo-name-missing = Type the folder name.
repo-will-be = It will be in { $path }
repo-name-invalid = "{ $name }" cannot be a folder name. Avoid / \ : * ? " < > | and spaces or dots at the end.
repo-parent-missing = The chosen folder no longer exists. Pick another with "Change…".
repo-folder-not-empty = There is already a folder "{ $name }" with files in it. Choose another name or an empty folder.
repo-already-repo = "{ $name }" is already a repository. Open it with "Open…".
action-clone = Clone a repository
action-create-repo = Create a repository
action-github-add = Add a GitHub account
action-github-accounts = Manage GitHub accounts
sc-clone = Clone a repository
sc-create = Create a repository

# About
about-title = About Rumbo
about-version = Version { $version }
about-license = Open source, MIT license. No accounts, no AI, no telemetry.
about-code = View the code
about-notices = Third-party licenses
action-about = About Rumbo

# Connect to GitHub
clone-from-github = From GitHub
clone-from-address = From an address
gh-pick-one = Choose a repository from the list.
gh-connect-why = Connect to GitHub to see your repositories and your organizations' ones, and clone them with one click.
gh-connect = Connect to GitHub
gh-connect-gh-tip = Uses GitHub CLI (gh): the login stays in gh and Rumbo keeps nothing.
gh-connect-browser-tip = Sign in to GitHub in your browser.
gh-no-gh = Needs GitHub CLI (gh) installed. Install it from cli.github.com or use a token.
gh-token-placeholder = ghp_… or github_pat_…
gh-token-use = Connect
gh-token-note = Kept only in the system's secure store.
gh-token-create = Create a token
gh-waiting-steps = This code is already copied and GitHub is open in your browser. Paste it there and authorize:
gh-open-github = Open GitHub
gh-waiting = Waiting for you to allow it in the browser…
gh-via-gh = with gh
gh-via-token = with a token
gh-disconnect = Disconnect
gh-filter = Filter repositories
gh-no-repos = No repositories here.
gh-no-match = No repository matches the filter.
gh-archived = archived
gh-error-unauthorized = GitHub no longer accepts that connection (the token was revoked or expired). Connect again.
gh-error-network = GitHub could not be reached. Check your internet connection.
gh-error-denied = The connection was not allowed, or the code expired. Try again.
gh-error-store = The system's secure store could not be used: { $error }
gh-error-token-invalid = GitHub did not accept that token. Check that it is complete and has not expired.
gh-login-again = Sign in again
gh-login-again-tip = Sign in to GitHub again in your browser (for another account, or to allow more organizations).
gh-login = Sign in with GitHub
gh-limited = Your GitHub CLI login uses a fine-grained token: it only reaches the account and repositories chosen when it was made, so organizations can be missing. Sign in from the browser to see everything. If an organization shows "Request" when you authorize, ask for access, or grant it if you are an admin.
gh-add-account = Add account
gh-add-title = Add a GitHub account
gh-add-why = Connect another GitHub account (for example, a work one) to see its repositories too.
gh-add-gh-tip = Signs in to another account in GitHub CLI (gh). gh then uses it as its active account.
gh-back = Back
gh-remove = Remove
gh-remove-tip = This account belongs to GitHub CLI (gh)
gh-remove-gh = This account belongs to GitHub CLI (gh), so it is removed there: run "gh auth logout --hostname github.com --user { $login }" in a terminal.
gh-disconnect-tip = Forget this account's token (only this account; the others stay)

## Rumbo menu and settings
menu-settings = Settings
menu-accounts = Accounts
settings-title = Settings
settings-theme = Theme
settings-theme-system = System
settings-theme-light = Light
settings-theme-dark = Dark
settings-ron = RON themes
settings-ron-style = Glass
settings-ron-about = The window lets through, blurred, what is behind it.
settings-ron-glass = Glass
settings-ron-dark-glass = Dark Glass
settings-ron-opacity = Opacity
settings-ron-opacity-about = Lower shows more of what is behind; higher makes the window more solid.
settings-ron-text = Text first
settings-ron-text-about = Never goes below the opacity text needs to be read with ease, and keeps cards, code and the commit message solid. Turn it off for glass there too.
settings-language = Language
app-page-tip = Accounts, settings and about Rumbo
app-page-back-tip = Back to your repositories (Esc)
accounts-why = Rumbo uses them to list your repositories, fetch and push, and show the authors' pictures. All your accounts are available; the default one comes first when you clone or create a repository.
accounts-in-use = Default
accounts-use = Make default
accounts-use-tip = It will come first when you clone or create a repository. The others stay available

## Jira and tasks
jira-connect-why = Connect your Jira Cloud site to see your cards and create branches from them.
jira-site = Site
jira-site-placeholder = acme.atlassian.net
jira-email = Email of your Atlassian account
jira-email-placeholder = you@company.com
jira-token = API token
jira-token-placeholder = Paste the token
jira-token-note = Kept only in the system's secure store.
jira-connect = Connect to Jira
jira-open-site = Open Jira
jira-disconnect-tip = Forget the token of this site (Jira keeps it until you revoke it there)
jira-error-unauthorized = Jira did not accept that email and token. Check that the token is complete and belongs to that email.
jira-error-network = Could not reach Jira. Check your internet connection.
jira-error-site = That site does not exist. Check its name (the part before .atlassian.net).
jira-error-site-format = Write the site as it appears in your browser, for example acme.atlassian.net.
jira-error-missing = Fill in the email and the token.
jira-error-other = Jira could not be used right now. Try again in a moment.
settings-tasks = Branches from tasks
settings-branch-format-hint = Use { $key } for the card's key and { $title } for its title.
settings-branch-example-title = Fix the login

# Start screen cards, clone and create on GitHub.
gh-error-name-taken = That GitHub account or organization already has a repository with that name. Choose another name.
gh-way-gh = With GitHub in the browser
gh-way-gh-why = Rumbo shows you a code: copy it, paste it on github.com and authorize. The login stays in GitHub CLI (gh), which also works for pull requests; Rumbo keeps nothing.
gh-way-gh-go = Sign in in the browser
gh-way-browser = In the browser, without gh
gh-way-browser-why = You authorize Rumbo on github.com, without gh. The access is kept only in the system's secure store.
gh-way-browser-off = Not available in this version of Rumbo. Use gh or a token.
gh-way-browser-go = Sign in without gh
gh-way-token = With a personal token
gh-owner-mine = Mine
gh-owner-shared = Shared with me
gh-no-orgs = None
gh-side-accounts = Accounts
gh-side-repos = Repositories
gh-side-orgs = Organizations
create-only-here = Only on this computer
create-on-github = On GitHub too
create-github-none = No GitHub account is connected. Connect one to create the repository there too.
create-owner = Owner on GitHub
create-owner-personal = { $login } (personal)
create-visibility = Visibility
create-private = Private
create-public = Public
create-description = Description (optional)
create-description-placeholder = What this repository is for
create-local-failed = { $repo } was created on GitHub, but the folder could not be made here: { $error } You can clone it with “Clone”.
gh-already-gh = { $login } was already connected through GitHub CLI (gh), so Rumbo keeps using that login and kept no other.
gh-waiting-code = Asking GitHub for a code…
gh-copy-code = Copy code
settings-theme-about = “System” follows your computer's light or dark mode.
settings-language-about = Rumbo's language. Changes right away.
settings-tasks-about = When you create a branch from a Jira card, Rumbo names it with this format. Pick one; there is nothing to type.
settings-branch-key-title = Key and title
settings-branch-key = Key only
settings-branch-custom = Custom
jira-section = Jira

# Rewriting history: reset and squash.

reset-hard = Discard all
reset-hard-title = Discard everything?
reset-hard-body = The changes of those commits and every uncommitted change in the folder are lost. This cannot be undone from Rumbo.
reset-done = The branch is now at { $commit }.
reset-already-here = The branch is already at this commit.
rewrite-published = Careful: { $count ->
        [one] 1 of these commits is
       *[other] { $count } of these commits are
    } already on the remote. Pushing the branch afterwards will be rejected, since it would need a forced push, and Rumbo never forces one. Do it only if those commits were not shared.
error-title-reset = Could not move the branch
squash-title = Join { $count } commits into one
squash-message = Message of the new commit (the messages of the { $count } commits; edit it as you like)
squash-ok = Join
squash-done = Commits joined into one.
squash-staged = You have staged changes: they would end up in the joined commit. Commit them or unstage them first.
error-title-squash = Could not join the commits
stash-waiting = { $count ->
    [one] 1 change is saved in the stash.
   *[other] { $count } changes are saved in the stash.
}
reset-menu = Reset { $branch } to this commit
reset-soft-menu = Soft: keep changes staged
reset-mixed-menu = Mixed: keep changes unstaged
reset-hard-menu = Hard: discard all changes…
reset-confirm-title = Move the branch?
reset-confirm = Move
squash-marked = Join { $count } commits (squash)…
squash-hint = Join commits: mark them with Ctrl or Shift + click
squash-not-in-a-row = The marked commits must be in a row, with no other commits between them.
squash-body = The { $count } marked commits of { $branch } become a single commit with the same changes. The commits after them are put back on top unchanged, and your uncommitted changes are left alone.
squash-only-one = Mark at least two commits in a row to join them.
squash-first = One of the marked commits is the repository's first: commits cannot be joined from there.
squash-not-on-branch = The marked commits must be on the current branch. Switch to their branch to join them.
squash-merges = There is a merge among or after the marked commits. For now commits can only be joined in a history without merges.

## Tasks and the board
section-tasks = Tasks
tasks-refresh = Read my cards again
tasks-none = You have no pending cards in Jira.
task-branch = Create a branch for this card
task-branch-in = Create a branch in { $repo }
task-open = Open in Jira
task-of-branch = This branch's card: open the board
task-offer-title = Move { $key } along?
task-offer-body = The branch is ready. The card is in “{ $status }” in Jira; choose where to move it, or cancel to leave it there.
board = Board
board-tip = Jira board
board-reload = Refresh
board-none = The chosen Jira projects have no boards you can see.
board-more = This board has more cards than Rumbo shows. See them all in Jira.
board-move-to = Move to { $column }
board-moved = { $key } is now in { $column }.
board-move-not-allowed = Jira does not allow moving { $key } to { $column } from where it is.
action-show-tasks = Show my tasks
action-board = Open the Jira board
sc-board = Jira board
task-new = New card
task-new-with-branch = New card and its branch
task-new-add = Add
task-new-remove = Remove
task-new-unsaved = What you wrote on the card will be lost. Cancel again to discard it.
task-new-missed = { $key } was created, but this could not be added:
    { $list }
task-title = What needs to be done
task-title-empty = Write a title for the card.
task-create = Create
task-creating = Creating the card in Jira…
task-created = { $key } was created in Jira.
task-loading = Loading…
task-mine = Assign it to me
task-also-branch = Create its branch in { $repo } too
task-in-column = It goes to the “{ $column }” column.
task-no-projects = You cannot create cards in any project of this Jira site.
branch-with-task = Create a Jira card for this branch too…
jira-add = Connect another Jira account
jira-links = Which Jira each folder uses
jira-links-about = Each folder shows only the cards of the projects you choose for it. The same Jira can serve several folders.
jira-link-title = Jira of { $name }
jira-link-about = Choose the account and one or more of its projects. The board, the tasks and the branches of this folder will use them.
jira-link-save = Save
jira-link-none = This Jira account has no projects you can see.
jira-link-empty = Choose at least one project.
jira-link-remove = Stop using Jira in this folder
jira-link-off = Without Jira
jira-link-choose = Choose Jira…
jira-link-change = Change…
jira-link-change-tip = Change which Jira this folder uses
tasks-no-jira = { $name } has no Jira yet.
task-delete = Delete card…
task-delete-title = Delete { $key }?
task-delete-body = “{ $title }” is deleted from Jira for everyone and cannot be recovered.
task-delete-branch = It has a branch in this repository: { $name }.
task-delete-ok = Delete card
task-delete-only = Card only
task-delete-with-branch = Card and branch
task-deleted = { $key } was deleted from Jira.
task-delete-missing = { $key } is no longer in Jira, or you cannot see it.
task-delete-not-allowed = Your Jira account is not allowed to delete { $key }. A project administrator can give you that permission.
branch-delete-task = It is the branch of card { $key }. If you delete the card too, it goes from Jira for everyone and cannot be recovered.
branch-delete-only = Branch only
branch-delete-with-task = Branch and card
branch-delete-leaving = You are on that branch: Rumbo switches to { $base } first.
board-view-columns = Board
board-view-list = List
task-not-allowed = Jira does not let you do this on this card, or it no longer exists.
task-file-too-big = The file is too big: up to 100 MB, or less if your Jira says so.
task-unsaved = You have changes not saved. Save them, or close again to discard them.
task-save = Save
task-saving = Saving in Jira…
task-edit = Edit
task-parent = Part of
task-unassigned = Unassigned
task-description = Description
task-no-description = No description.
task-description-placeholder = What this card is about
task-description-help = You can use **bold**, *italics*, lists with - and links.
task-description-rich = It has images, mentions, tables or colors that would be lost if edited here. Edit it in Jira.
task-files = Files
task-no-files = No files.
task-add-file = Add files
task-subtasks = Subtasks
task-add-subtask = Add subtask
task-subtask-placeholder = What has to be done
task-no-subtasks = This Jira project does not have subtasks.
task-links = Linked cards
task-add-link = Link a card
task-link-placeholder = Search by title or key
task-link-none = No cards found.
task-remove-link = Remove the link (both cards stay)
task-none = None.
task-day = { $year }-{ $month }-{ $day }
board-list-empty = There are no cards.
board-field-kind = Type
board-field-key = Key
board-field-title = Summary
board-field-status = Status
board-field-who = Assignee
board-field-due = Due date
board-field-priority = Priority
board-field-updated = Updated
branch-no-prefix = No prefix
settings-prefixes = Branch prefixes
settings-prefixes-about = They go before the name, as in fix/PROJ-123. When you create a branch you just pick one; Rumbo starts with the last one you used.
settings-prefix-placeholder = Another prefix, such as hotfix
settings-prefix-add = Add
settings-prefix-remove = Remove from the list
graph-edge-labels = Drag to make the branch names wider. Double click: usual width
ai-section = Your AI
ai-title = Your AI wants to do this in { $repo }
ai-note = Nothing is done until you approve it.
ai-approve = Approve
ai-card = New Jira card in { $name } ({ $title })
ai-subtask = Subtask: { $title }
ai-card-doing = The card will show the work as in progress.
ai-branch = New branch { $name }
ai-branch-from = Starts at { $from }
ai-commit = { $count ->
    [one] Commit of 1 file on { $branch }
   *[other] Commit of { $count } files on { $branch }
}
ai-skipped = Left out because they may hold secrets: { $list }
ai-push = Push to { $target }
ai-pr = Pull request into { $base }
ai-pr-draft = Draft pull request into { $base }
ai-about = Rumbo has no AI of its own. Connect the one you already use and ask it in your own words, for example “push these changes with their card and pull request”: Rumbo does all the steps at once, so your AI spends far fewer tokens.
ai-about-approve = Unless you turn on the automatic mode below, Rumbo shows you what it will do and waits for your approval. Your AI never sees your GitHub or Jira keys.
ai-how-claude = Run this once in a terminal:
ai-how-codex = Add this to the file .codex/config.toml in your home folder:
ai-language = Language of what it writes
ai-language-about = For the two buttons by the commit summary and for what your AI does through Rumbo. An AI already connected sees the change in its next conversation.
ai-language-same = Same as the project
ai-language-commits = Commits and pull requests
ai-language-commits-about = Titles and descriptions
ai-language-cards = Jira cards
ai-language-cards-about = Title, description and subtasks of new ones
ai-tip = Start a new conversation for each task: a long one is read again in full at every step.
ai-copy = Copy
ai-copied = Copied
ai-pr-merge = Merge #{ $number } into { $base }
ai-pr-close = Close #{ $number } without merging
ai-pr-reopen = Open #{ $number } again
ai-pr-ready = Mark #{ $number } as ready for review
ai-pr-to-draft = Turn #{ $number } into a draft
ai-pr-comment = Comment on #{ $number }
ai-pr-approve = Approve #{ $number }
ai-pr-changes = Request changes on #{ $number }
ai-pr-edit = Change the title and description of #{ $number }
ai-pr-retarget = Point #{ $number } to { $base }
ai-pr-rerun = Run the checks of #{ $number } that did not pass again
ai-pr-clean = Delete the branch of #{ $number }
ai-pr-delete = Deletes the branch { $branch }
ai-auto = Automatic mode
ai-already = Already done
ai-note-rest = Your AI did the first part alone, as you chose. The rest waits for your approval.
ai-auto-about = What you turn on, Rumbo does at once when your AI asks, and shows you a notice. It goes step by step (card, branch, commit, push, pull request) and stops to ask you at the first one that is off.
ai-auto-except = It still asks if a file may hold secrets, if the changes go to the main branch, before merging or approving a pull request whose checks failed, before merging one with changes requested, or if a branch that was not merged would be deleted.
ai-auto-folder = Folder these switches are for
ai-auto-search = Search a folder
ai-auto-all = All my folders
ai-auto-all-about = For every folder opened in Rumbo, also new ones. Choose one in the list to give it different permissions.
ai-auto-follows = Same as all your folders. If you change something here, it applies only to this one.
ai-auto-own = This folder has its own permissions.
ai-auto-follow = Same as all
ai-auto-others = With their own permissions:
ai-auto-here = On this computer
ai-auto-online = Online: others can see it
ai-auto-prs = On pull requests: others can see it
ai-step-branch = New branches
ai-step-branch-what = Create a branch and switch to it
ai-step-commit = Commits
ai-step-commit-what = Save the changes in the branch
ai-step-card = Jira cards
ai-step-card-what = Create cards, with their subtasks
ai-step-push = Push
ai-step-push-what = Upload the branch and its commits
ai-step-pr = Open pull requests
ai-step-pr-what = Open them once the branch is uploaded
ai-step-merge = Merge pull requests
ai-step-merge-what = Into develop or another branch, and delete the branch when merging
ai-step-comment = Comment
ai-step-comment-what = Write comments from your account
ai-step-edit = Edit pull requests
ai-step-edit-what = Change the title, description or target branch, and switch between draft and ready
ai-step-review = Approve or request changes
ai-step-review-what = Leave a review from your account
ai-step-rerun = Run checks again
ai-step-rerun-what = Those that did not pass
ai-step-close = Close and reopen
ai-step-close-what = Close without merging; the branch stays
ai-step-delete = Delete merged branches
ai-step-delete-what = Those of pull requests merged before
ai-done = Your AI did this in { $repo }
ai-failed = Something your AI asked for failed in { $repo }
ai-done-card = Card
ai-done-moved = The card moved to
ai-done-branch = Branch
ai-done-commit = Commit
ai-done-push = Pushed to
ai-done-pr = Pull request
ai-done-merged = { $number } merged into { $base }
ai-done-commented = Commented on { $number }
ai-done-edited = Edited { $number }
ai-done-retargeted = Changed the target branch of { $number }
ai-done-ready = Ready for review: { $number }
ai-done-draft = Back to draft: { $number }
ai-done-approved = Approved { $number }
ai-done-changes = Requested changes on { $number }
ai-done-rerun = Ran the checks again on { $number }
ai-done-closed = Closed without merging: { $number }
ai-done-reopened = Reopened { $number }
ai-done-deleted = Deleted branch
ai-done-now = Now on
ai-open = Open

# GitHub Actions and file summaries.
section-runs = Actions
action-show-runs = Show GitHub Actions
runs-refresh = Refresh actions
runs-all = All
runs-active = In progress
runs-failed = Failed
runs-none = Nothing has run yet in this repository.
runs-none-active = Nothing in progress.
runs-none-failed = None failed.
runs-elsewhere = Only for repositories on GitHub for now.
run-queued = Queued
run-running = In progress
run-passed = Completed
run-failed = Failed
run-cancelled = Cancelled
run-skipped = Skipped
run-by-push = By a push
run-by-pr = By a pull request
run-by-schedule = Scheduled
run-by-hand = Started by hand
run-by-other = Started by GitHub
run-commit-tip = Show this commit in the graph
run-again = Retry what failed
run-again-all = Run all again
run-cancel = Cancel
run-jobs = { $n } of { $count } jobs finished
run-log = See the error
run-log-later = GitHub shows the error once the rest is over.
run-done-again = Running again
run-done-cancel = Asked GitHub to cancel it
run-failed-title = GitHub did not accept it
files-edited = { $count } edited
files-added = { $count } new
files-deleted = { $count } deleted

left-fold = Fold the column
left-unfold = Unfold the column
table-show = See all in a table
table-close = Back to the graph
table-filter = Filter
table-no-match = Nothing matches.
table-see-more = See more ({ $count })
table-branch = Branch
table-where = Where
table-local = This computer
table-remote = Remote
table-both = Computer and remote
table-current = current
table-last-commit = Last commit
table-author = Author
table-date = Date
table-title = Title
table-into = Branches
table-state = Status
table-checks = Checks
table-updated = Updated
table-message = Message
table-tag = Tag
table-commit = Commit
table-workflow = Action
table-took = Took
suggest = Suggest a message
suggest-asking = Writing…
suggest-undo = Back to what I wrote
suggest-tip = { $name } writes the summary and the description from the staged files, or from all of them if none is. You can correct it before committing.
suggest-change = You can change the AI or turn these buttons off in Rumbo > Your AI.
suggest-signed-out = Off: you are not signed in to { $name }. Run “{ $command }” in a terminal to sign in.
suggest-agree = Send your changes to { $name }?
suggest-agree-about = Rumbo sends it a digest of the lines you changed, the names of the files and your latest commits. If the folder uses Jira, “Organize changes” also sends the titles of your open cards and the description of two of them. Files that look like they hold secrets are never sent. It uses your session and your { $name } plan. It only happens when you press the button. If you choose to always skip this, you can turn the question on again in Rumbo > Your AI.
suggest-agree-yes = Send
suggest-nothing = There are no changes that can be sent: those there are look like secrets.
suggest-late = { $name } did not answer. Try again.
suggest-failed = { $name } could not answer:
suggest-title = Help with commits
suggest-about = Two buttons by the commit summary: the first one, “Organize changes”, proposes branches and commits, and the one with the sparkles suggests the message of one. It uses the program you already have, with your session: Rumbo asks you for no key.
suggest-off = Off
suggest-off-about = Do not show the buttons
suggest-state-looking = Looking for it…
suggest-state-missing = Not installed on this computer. To install it: { $command }
suggest-state-signed-out = Installed, not signed in: run “{ $command }” in a terminal
suggest-state-ready = Ready to use
suggest-state-installed = Installed. It uses your Copilot session, or the one of gh; without one, run “{ $command }” in a terminal
suggest-agree-always = Send and always skip this
suggest-ask = Ask before sending
suggest-ask-about = Each time you press a button, before your changes go to the AI
suggest-auto = Create branches and commits without asking
suggest-auto-about = “Organize changes” creates them at once, with no preview. If they go to the main branch or need new Jira cards, it still shows them first
split = Organize changes
split-asking = Organizing…
split-show = See the proposal
split-tip = { $name } proposes the branches and commits to split all your changes into. You see in the graph how it would look and decide whether to create them.
split-not-now = To organize the changes you have to be on a branch with at least one commit and no conflicts to solve.
split-moved = Your changes are no longer those of the proposal. Ask for another.
split-unsaved = Save { $file } first: it has changes not saved in the editor.
split-title = { $branches ->
    [0] { $commits ->
        [one] One commit
       *[other] { $commits } commits
    }
    [one] One new branch, { $commits ->
        [one] one commit
       *[other] { $commits } commits
    }
   *[other] { $branches } new branches, { $commits } commits
}
split-about = Nothing is created until you approve it. You can correct the texts and move files between commits.
split-suggested = Suggested
split-one-branch = All in this branch
split-one-commit = A single commit
split-new-branch = new branch
split-this-branch = you are here
split-files = { $count ->
    [one] 1 file
   *[other] { $count } files
}
split-move = Move to another commit
split-leave-out = Leave uncommitted
split-left = Left uncommitted
split-wrong-branch = There is a branch name that is not valid or already exists.
split-ends = You will end on { $branch }. Each new branch will have only its own files.
split-main = It has commits straight into { $branch }, the main branch.
split-discard = Discard
split-apply = Create
split-done = Done: { $commits ->
    [one] 1 commit
   *[other] { $commits } commits
} and { $branches ->
    [one] 1 new branch
   *[other] { $branches } new branches
}. You are on { $on }.
split-failed = { $count ->
    [0] No commit was created
    [one] 1 commit was created and the rest is still uncommitted
   *[other] { $count } commits were created and the rest is still uncommitted
}
split-no-jira = Jira did not answer: the proposal comes without your cards.
split-no-card = No card
split-make-card = Create the card { $key }: { $title }
split-card-title = Title of the card
split-wrong-card = The card to create needs a title.
split-will-make = { $count ->
    [one] It creates 1 card in Jira first, which your team will see, and uses the number Jira gives it.
   *[other] It creates { $count } cards in Jira first, which your team will see, and uses the numbers Jira gives them.
}
split-cards-made = { $count ->
    [one] Card created in Jira: { $keys }.
   *[other] Cards created in Jira: { $keys }.
}
split-card-failed = Jira did not create the card, so no branches or commits were made:
split-preview = Preview
split-preview-about = This is how it would look. Nothing is created yet.
split-new = new
