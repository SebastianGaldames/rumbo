# Rumbo

A lightweight, open-source desktop client for Git™ that makes branches and changes easy to see. No AI, no accounts, no telemetry: open a repository and work.

[Leer en español](README.md)

> Status: first version (0.1). It opens repositories and folders of repositories (projects), draws the branch graph and shows commits and word-level diffs; it stages files or single blocks, commits and amends, and creates, switches, renames and deletes branches and tags, with a command palette (Ctrl/Cmd+K); it fetches, pulls and pushes through your own git setup (fetch every repository of a project at once), merges and rebases, resolves conflicts block by block (mine, theirs or both), keeps stashes, compares two branches and shows a file's history; it lists, shows, checks out, creates, comments on, approves, merges and closes GitHub pull requests and GitLab merge requests through your installed `gh` or `glab` (Rumbo never sees your tokens). Branch names sit in their own column next to the graph, marked as on this computer, on the remote or both; drag a branch onto another to merge, rebase or compare (always after asking), or onto the pull requests section to open one. Diffs can be enlarged, show the whole file, and uncommitted files can be edited and saved right there (line endings kept).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot-dark.png" />
  <img src="docs/screenshot.png" alt="Rumbo showing the branch graph of a small repository and its uncommitted changes" />
</picture>

## Goals
- Simple branch view: straight lanes, fixed colors, only the branches you care about, and plain-language status ("3 commits ahead of main").
- Clear changes: word-level diffs, stage by file or hunk, compare two branches.
- Light: small installer and low memory use.
- Windows, macOS and Linux.

## Install

Installers for each version are on the [Releases](https://github.com/SebastianGaldames/rumbo/releases) page:

| System | File |
| --- | --- |
| Windows | `rumbo_<version>_x64-setup.exe` (no administrator rights needed) or `.msi` |
| macOS | `Rumbo_<version>_macos_arm64.dmg` (Apple silicon) or `_x64.dmg` (Intel) |
| Linux | `.deb` (Debian, Ubuntu), `.rpm` (Fedora, openSUSE) or `.AppImage` (any) |

Rumbo needs [Git](https://git-scm.com/downloads) installed. The installers are not signed yet, so the system warns the first time: on Windows choose "More info" and "Run anyway"; on macOS right-click Rumbo in Applications and choose "Open".

## GitHub accounts

"Clone" can list your GitHub repositories and your organizations' ones. Connect one or more accounts (a personal one and a work one, say) and switch between them in the list:

- With [GitHub CLI](https://cli.github.com) (`gh`) installed, Rumbo uses every account `gh` is logged in to and keeps nothing itself. Accounts added from Rumbo are added to `gh`; remove them with `gh auth logout --user <login>`.
- Without `gh`, sign in from the browser or paste a personal token. Each account's token is kept only in the system's secure store (Windows Credential Manager, macOS Keychain, Secret Service), and "Disconnect" forgets it.

Pull requests use the account `gh` has active. When a repository belongs to another of your `gh` accounts, Rumbo offers to switch `gh` to it (after asking, since that changes `gh` everywhere).

Fetch, pull, push and clone go through your own git. For a github.com repository over HTTPS, Rumbo signs git in with the right connected account, so you can work in repositories of different accounts without switching: the account named like the repository's owner, else the first one GitHub says can write to it. Its token goes to that one git run (never into your git config, credential store or command line). When no connected account fits, or GitHub refuses it, git uses your own credentials as always. SSH addresses, and HTTPS addresses with a user name in them (`https://me@github.com/...`), are left to your own setup.

## Updates

The first time you open Rumbo installed with the Windows .exe, the macOS app or the AppImage, it asks whether it may update itself. If you agree, when it opens it checks GitHub for a new version, downloads it in the background (only if it is signed with the project's key) and installs it when it closes, or right away with "Restart to update". You can change this in Settings. Copies installed with the .msi, the .deb or the .rpm, and builds from source, do not update themselves.

## Build from source
You need [Rust](https://rustup.rs) (latest stable) and Git. On Linux, also the libraries listed in [the CI workflow](.github/workflows/ci.yml).

Run it straight from the source (the first build takes a few minutes):

```sh
cargo run -p rumbo -- <path-to-repo-or-folder>
```

For example, `cargo run -p rumbo -- .` opens Rumbo's own repository. Without a path it opens the start screen, with your recent repositories and projects.

To build an optimized executable instead:

```sh
cargo build --release -p rumbo
```

It ends up in `target/release/rumbo` (`rumbo.exe` on Windows), and you can run it the same way: `target/release/rumbo <path>`.

A folder that is not a repository opens as a project: Rumbo finds the repositories inside it (up to two levels deep) and shows one tab per repository plus a summary.

Run the tests with `cargo test --workspace`.

The code is a Cargo workspace:

| Crate | What it does |
| --- | --- |
| `rumbo` | The app: window and views, built with [GPUI](https://www.gpui.rs) via `gpui-kit`. |
| `rumbo-core` | Repository models; reads with [`gix`](https://github.com/GitoxideLabs/gitoxide), writes through the installed `git`, watches for file changes; pull requests through `gh` and `glab`. |
| `rumbo-graph` | Lane and color layout of the branch graph. |
| `rumbo-diff` | Line and word diffs. |
| `rumbo-i18n` | English and Spanish UI strings ([Fluent](https://projectfluent.org)). |
| `rumbo-config` | Settings, projects and branch colors saved as TOML in the system config folder. |

## License
MIT. See [LICENSE](LICENSE).

Git and the Git logo are trademarks of Software Freedom Conservancy. Rumbo is an independent project and is not affiliated with or endorsed by the Git project or Software Freedom Conservancy.
