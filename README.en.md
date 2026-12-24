<div align="center">

<img src="assets/icon/rumbo.svg" width="96" alt="">

# Rumbo

**See your branches and changes clearly.**<br>
A lightweight, open-source desktop client for Git™, for Windows, macOS and Linux.

<a href="https://github.com/SebastianGaldames/rumbo/releases/latest"><img alt="Latest version" src="https://img.shields.io/github/v/release/SebastianGaldames/rumbo?style=flat-square&color=2563eb&label=version"></a> <a href="https://github.com/SebastianGaldames/rumbo/actions/workflows/ci.yml"><img alt="Checks" src="https://img.shields.io/github/actions/workflow/status/SebastianGaldames/rumbo/ci.yml?branch=main&style=flat-square&label=checks"></a> <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-16a34a?style=flat-square"></a> <a href="https://www.rust-lang.org"><img alt="Made with Rust" src="https://img.shields.io/badge/made%20with-Rust-c2410c?style=flat-square&logo=rust&logoColor=white"></a>

<a href="https://github.com/SebastianGaldames/rumbo/releases/latest"><img alt="Download for Windows" src="https://img.shields.io/badge/Windows-2563eb?style=for-the-badge"></a> <a href="https://github.com/SebastianGaldames/rumbo/releases/latest"><img alt="Download for Mac" src="https://img.shields.io/badge/macOS-7c3aed?style=for-the-badge&logo=apple&logoColor=white"></a> <a href="https://github.com/SebastianGaldames/rumbo/releases/latest"><img alt="Download for Linux" src="https://img.shields.io/badge/Linux-ea580c?style=for-the-badge&logo=linux&logoColor=white"></a>

[Leer en español](README.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot-dark.png" />
  <img src="docs/screenshot.png" alt="Rumbo showing the branch graph of a small repository and its uncommitted changes" />
</picture>

</div>

Rumbo has no accounts of its own and no telemetry. It writes through the Git you already have, so your settings, credentials, hooks and SSH keys keep working.

## 📥 Download

Open the [latest version](https://github.com/SebastianGaldames/rumbo/releases/latest) and download **a single file**, the one for your computer:

| Your computer | File |
| --- | --- |
| 🟦 **Windows** | `rumbo_<version>_x64-setup.exe` |
| 🟪 **Mac** with Apple chip (M1 or newer) | `Rumbo_<version>_macos_arm64.dmg` |
| 🟪 **Mac** with Intel chip | `Rumbo_<version>_macos_x64.dmg` |
| 🟧 **Linux**: Ubuntu, Debian, Mint | `rumbo_<version>_amd64.deb` |
| 🟧 **Linux**: Fedora, openSUSE | `rumbo-<version>-1.x86_64.rpm` |
| 🟧 **Linux**: any other | `rumbo_<version>_x86_64.AppImage` |

The Windows .exe asks for no administrator rights; the `.msi` is for companies that deploy that way. You do not need the other files: Rumbo uses them to update itself.

> [!IMPORTANT]
> Rumbo needs [Git](https://git-scm.com/downloads) installed.

> [!NOTE]
> The installers are not signed yet, so the system warns the first time. On Windows choose "More info" and "Run anyway"; on macOS right-click Rumbo in Applications and choose "Open".

## ✨ What it does

| | With Rumbo |
| --- | --- |
| 🌿 **Branches** | A graph with straight lanes and fixed colors, and names in their own column. Drag one branch onto another to merge, rebase or compare: it always asks first. |
| 📝 **Changes** | Word-level differences. Stage files or single blocks, commit, amend, and edit a file right there. |
| 🔀 **Conflicts** | Solve them block by block: mine, theirs, both or by hand. |
| 🗂️ **Projects** | Open a folder with several repositories, see how each one stands and fetch them all at once. |
| 🔃 **Pull requests** | Create, review, comment on and merge the ones from GitHub (`gh`) and GitLab (`glab`). |
| ⚙️ **GitHub Actions** | See the runs, their jobs and the end of the log of what failed, and run them again. |
| 📋 **Jira** | Board, cards and branches made from a card, for each folder. |
| 👥 **Several accounts** | A personal one and a work one at once, and choose which one commits in each repository. |
| 🤖 **Your own AI, if you want** | Claude Code, GitHub Copilot or Codex can suggest a message or organize your changes into branches and commits. |
| 🎨 **Your way** | Light, dark and two glass themes, in English and Spanish. |

It also has stashes, tags, a file's history, squash and reset, always saying what is going to happen.

### ⌨️ Useful shortcuts

| Keys | Action |
| --- | --- |
| <kbd>Ctrl</kbd> <kbd>K</kbd> | Command palette |
| <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>O</kbd> | Clone a repository |
| <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>N</kbd> | Create a repository |
| <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>M</kbd> | Enlarge the differences |
| <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>J</kbd> | Jira board |

On macOS, <kbd>⌘</kbd> instead of <kbd>Ctrl</kbd>.

## 🤖 Your AI

Rumbo has no AI of its own and asks you for no key. If you already use one, there are two ways, both in **Rumbo > Your AI**:

- **From Rumbo:** two buttons by the commit summary suggest the message or propose branches and commits. They use Claude Code, GitHub Copilot CLI or Codex with your session.
- **From your AI:** through MCP, it can ask Rumbo to commit, push, make cards and work on pull requests.

> [!TIP]
> You decide. Nothing is sent until you press a button and agree, files that look like secrets are never sent, and you approve what is going to be done, unless you turn on the automatic mode.

## 👥 GitHub accounts

"Clone" can list your GitHub repositories and your organizations' ones. Connect one or more accounts (a personal one and a work one, say) and switch between them in the list:

- With [GitHub CLI](https://cli.github.com) (`gh`) installed, Rumbo uses every account `gh` is logged in to and keeps nothing itself. Accounts added from Rumbo are added to `gh`; remove them with `gh auth logout --user <login>`.
- Without `gh`, sign in from the browser or paste a personal token. Each account's token is kept only in the system's secure store (Windows Credential Manager, macOS Keychain, Secret Service), and "Disconnect" forgets it.

Pull requests use the account `gh` has active. When a repository belongs to another of your `gh` accounts, Rumbo offers to switch `gh` to it (after asking, since that changes `gh` everywhere).

Fetch, pull, push and clone go through your own git. For a github.com repository over HTTPS, Rumbo signs git in with the right connected account, so you can work in repositories of different accounts without switching: the one you chose for that repository, else the one named like its owner, else the first one GitHub says can write to it. Its token goes to that one git run (never into your git config, credential store or command line). When no connected account fits, or GitHub refuses it, git uses your own credentials as always. SSH addresses, and HTTPS addresses with a user name in them (`https://me@github.com/...`), are left to your own setup.

When two or more of your accounts can push to a repository, an arrow beside its owner's picture lets you choose which one commits and pushes there. The choice is kept in that repository's own Git settings, and "As in your Git" undoes it.

## 🔄 Updates

The first time you open Rumbo installed with the Windows .exe, the macOS app or the AppImage, it asks whether it may update itself. If you agree, when it opens it checks GitHub for a new version, downloads it in the background (only if it is signed with the project's key) and installs it when it closes, or right away with "Restart to update". You can change this in Settings. Copies installed with the .msi, the .deb or the .rpm, and builds from source, do not update themselves.

## 🛠️ Build from source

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

## 📄 License

MIT. See [LICENSE](LICENSE).

Git and the Git logo are trademarks of Software Freedom Conservancy. Rumbo is an independent project and is not affiliated with or endorsed by the Git project or Software Freedom Conservancy.
