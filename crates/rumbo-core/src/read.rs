//! Reads repository data with `gix`, without starting processes. The status
//! falls back to the installed `git` if `gix` cannot read it.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::path::{Path, PathBuf};

use gix::ObjectId;
use gix::bstr::ByteSlice as _;
use gix::prelude::FindExt as _;

use crate::forge::GitRemote;
use crate::write::run as git;
use crate::{
    ChangeKind, Commit, CommitDetail, Error, FileChange, FileDiff, Ref, RefKind, RepoSnapshot,
    RepoSummary, WorkingChanges,
};

/// Files larger than this are not compared.
pub const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;

/// Branch names tried, in order, as the base branch.
const BASE_CANDIDATES: [&str; 3] = ["main", "master", "develop"];

pub(crate) fn fail(e: impl std::fmt::Display) -> Error {
    Error::Read(e.to_string())
}

/// Opens the repository that contains `path`.
pub fn open(path: &Path) -> Result<gix::Repository, Error> {
    gix::discover(path).map_err(|_| Error::NotARepo)
}

/// Like [`open`], keeping recently used objects in memory: diffs read the
/// same trees again and again (history reads touch each commit once, so they
/// would only pay for the copying).
pub(crate) fn open_cached(path: &Path) -> Result<gix::Repository, Error> {
    let mut repo = open(path)?;
    repo.object_cache_size_if_unset(16 * 1024 * 1024);
    Ok(repo)
}

/// Root of the working folder, or the Git folder for a bare repository.
pub fn root(repo: &gix::Repository) -> PathBuf {
    repo.workdir()
        .unwrap_or_else(|| repo.git_dir())
        .to_path_buf()
}

/// Reads everything the main view needs.
pub fn load(path: &Path) -> Result<RepoSnapshot, Error> {
    let repo = open(path)?;
    let refs = refs(&repo)?;
    let mut tips: Vec<ObjectId> = Vec::with_capacity(refs.len() + 1);
    if let Ok(head) = repo.head_id() {
        tips.push(head.detach());
    }
    for r in &refs {
        if let Ok(id) = ObjectId::from_hex(r.target.as_bytes()) {
            tips.push(id);
        }
    }
    let commits = history(&repo, &tips)?;
    let work = status_of(&repo);
    let changes = merged(&work);
    let mut summary = summary_of(&repo, &refs)?;
    summary.changed_files = changes.len();
    Ok(RepoSnapshot {
        summary,
        commits,
        refs,
        changes,
        work,
    })
}

/// Reads the short status of the repository that contains `path`.
pub fn summary(path: &Path) -> Result<RepoSummary, Error> {
    let repo = open(path)?;
    let refs = refs(&repo)?;
    let mut summary = summary_of(&repo, &refs)?;
    summary.changed_files = merged(&status_of(&repo)).len();
    Ok(summary)
}

/// Reads only the uncommitted changes, one entry per file.
pub fn changes(path: &Path) -> Result<Vec<FileChange>, Error> {
    Ok(merged(&status_of(&open(path)?)))
}

/// Reads only the uncommitted changes, split into staged and not staged.
pub fn working(path: &Path) -> Result<WorkingChanges, Error> {
    Ok(status_of(&open(path)?))
}

/// The remotes as the settings write them, with their addresses.
pub(crate) fn remotes(path: &Path) -> Result<Vec<GitRemote>, Error> {
    let repo = open(path)?;
    let config = repo.config_snapshot();
    let mut out = Vec::new();
    for section in config.sections_by_name("remote").into_iter().flatten() {
        let Some(name) = section.header().subsection_name() else {
            continue;
        };
        for url in section.values("url") {
            out.push(GitRemote {
                name: name.to_str_lossy().into_owned(),
                url: url.to_str_lossy().trim().to_string(),
            });
        }
    }
    Ok(out)
}

/// A setting as Git sees it in this repository.
pub(crate) fn setting(path: &Path, key: &str) -> Option<String> {
    let repo = open(path).ok()?;
    let value = repo.config_snapshot().string(key)?;
    let value = value.to_str_lossy().trim().to_string();
    (!value.is_empty()).then_some(value)
}

/// Whether there is a stash.
pub(crate) fn has_stash(path: &Path) -> Result<bool, Error> {
    let repo = open(path)?;
    let found = repo.try_find_reference("refs/stash").map_err(fail)?;
    Ok(found.is_some())
}

/// One entry per file: a file staged one way and changed again in the
/// folder shows once.
pub fn merged(work: &WorkingChanges) -> Vec<FileChange> {
    let mut by_path: HashMap<String, FileChange> = HashMap::new();
    for change in work.staged.iter().chain(&work.unstaged) {
        merge_change(&mut by_path, change.clone());
    }
    let mut out: Vec<FileChange> = by_path.into_values().collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// The full message of the current commit, if there is one.
pub fn head_message(path: &Path) -> Result<Option<String>, Error> {
    let repo = open(path)?;
    let Ok(commit) = repo.head_commit() else {
        return Ok(None);
    };
    let decoded = commit.decode().map_err(fail)?;
    Ok(Some(decoded.message.to_str_lossy().trim_end().to_string()))
}

fn summary_of(repo: &gix::Repository, refs: &[Ref]) -> Result<RepoSummary, Error> {
    let path = root(repo);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let head_name = repo.head_name().map_err(fail)?;
    let current_branch = head_name
        .as_ref()
        .map(|n| n.as_ref().shorten().to_str_lossy().into_owned());
    let head = repo.head_id().ok().map(|id| id.detach());
    let base = base_ref(refs);
    let base_branch = base.map(|r| crate::model::branch_name(r).to_string());
    let (ahead, behind) = match (base, head) {
        (Some(base), Some(head))
            if !(base.kind == RefKind::Local && Some(&base.name) == current_branch.as_ref()) =>
        {
            let base_id = ObjectId::from_hex(base.target.as_bytes()).unwrap_or(head);
            ahead_behind(repo, head, base_id)
        }
        _ => (0, 0),
    };

    let upstream = head_name.as_ref().and_then(|name| {
        let tracking = repo
            .branch_remote_tracking_ref_name(name.as_ref(), gix::remote::Direction::Fetch)?
            .ok()?;
        let mut reference = repo.try_find_reference(tracking.as_ref()).ok()??;
        let id = reference.peel_to_id().ok()?.detach();
        Some(ahead_behind(repo, head?, id))
    });

    Ok(RepoSummary {
        name,
        path,
        git_dir: repo.git_dir().to_path_buf(),
        current_branch,
        head: head.map(|h| h.to_string()),
        base_branch,
        ahead,
        behind,
        unpushed: upstream.map(|(a, _)| a),
        unpulled: upstream.map(|(_, b)| b),
        changed_files: 0,
    })
}

/// The base branch: a local `main`, `master` or `develop`, or else the same
/// branch on a remote (`origin` first).
pub fn base_ref(refs: &[Ref]) -> Option<&Ref> {
    BASE_CANDIDATES
        .iter()
        .find_map(|b| {
            refs.iter()
                .find(|r| r.kind == RefKind::Local && r.name == *b)
        })
        .or_else(|| {
            BASE_CANDIDATES.iter().find_map(|b| {
                let remote = |r: &&Ref| {
                    r.kind == RefKind::Remote
                        && r.name.split_once('/').is_some_and(|(_, n)| n == *b)
                };
                refs.iter()
                    .filter(remote)
                    .min_by_key(|r| !r.name.starts_with("origin/"))
            })
        })
}

/// Commits only `a` has and commits only `b` has.
fn ahead_behind(repo: &gix::Repository, a: ObjectId, b: ObjectId) -> (usize, usize) {
    if a == b {
        return (0, 0);
    }
    let count = |tip: ObjectId, hide: ObjectId| {
        repo.rev_walk([tip])
            .with_hidden([hide])
            .all()
            .map(|walk| walk.filter(Result::is_ok).count())
            .unwrap_or(0)
    };
    (count(a, b), count(b, a))
}

/// All branches, remote branches and tags, sorted by kind and name.
pub fn refs(repo: &gix::Repository) -> Result<Vec<Ref>, Error> {
    let platform = repo.references().map_err(fail)?;
    let mut out = Vec::new();
    for reference in platform.all().map_err(fail)? {
        let Ok(mut reference) = reference else {
            continue;
        };
        let Some((category, short)) = reference.name().category_and_short_name() else {
            continue;
        };
        let kind = match category {
            gix::refs::Category::LocalBranch => RefKind::Local,
            gix::refs::Category::RemoteBranch => RefKind::Remote,
            gix::refs::Category::Tag => RefKind::Tag,
            _ => continue,
        };
        let name = short.to_str_lossy().into_owned();
        // `origin/HEAD` only points at another remote branch.
        if kind == RefKind::Remote && name.ends_with("/HEAD") {
            continue;
        }
        let Ok(id) = reference.peel_to_id() else {
            continue;
        };
        out.push(Ref {
            name,
            kind,
            target: id.to_string(),
        });
    }
    out.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

/// One commit while reading, before ids become text.
struct Node {
    id: ObjectId,
    parents: Vec<ObjectId>,
    time: u64,
    subject: String,
    author: String,
    email: String,
}

/// Reads the fields the history needs from a commit's raw data.
fn parse_commit(id: ObjectId, data: &[u8], hash: gix::hash::Kind) -> Node {
    use gix::objs::commit::ref_iter::Token;
    let mut node = Node {
        id,
        parents: Vec::new(),
        time: 0,
        subject: String::new(),
        author: String::new(),
        email: String::new(),
    };
    for token in gix::objs::CommitRefIter::from_bytes(data, hash) {
        match token {
            Ok(Token::Parent { id }) => node.parents.push(id),
            Ok(Token::Author { signature }) => {
                node.author = signature.name.trim().to_str_lossy().into_owned();
                node.email = signature.email.trim().to_str_lossy().into_owned();
            }
            Ok(Token::Committer { signature }) => node.time = signature.seconds().max(0) as u64,
            Ok(Token::Message(message)) => {
                node.subject = gix::objs::commit::MessageRef::from_bytes(message)
                    .summary()
                    .to_str_lossy()
                    .into_owned();
                break;
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    node
}

/// Packs larger than this together are not read ahead (it would touch every
/// byte of them); the history is then read commit by commit.
const MAX_PREFETCH_BYTES: u64 = 512 * 1024 * 1024;

/// Reads every commit stored whole in the repository's packs, using all
/// cores. Commits stored as deltas or loose are left for the normal reader.
fn prefetch_commits(repo: &gix::Repository) -> gix::hashtable::HashMap<ObjectId, Node> {
    use gix::odb::pack;
    let mut out: gix::hashtable::HashMap<ObjectId, Node> = Default::default();
    let hash = repo.object_hash();
    let dir = repo.common_dir().join("objects").join("pack");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    let mut bundles = Vec::new();
    let mut total = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "idx") {
            total += std::fs::metadata(path.with_extension("pack")).map_or(0, |m| m.len());
            if let Ok(bundle) = pack::Bundle::at(&path, hash) {
                bundles.push(bundle);
            }
        }
    }
    if total > MAX_PREFETCH_BYTES {
        return out;
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(16));
    for bundle in &bundles {
        let count = bundle.index.num_objects() as usize;
        let chunk = count.div_ceil(threads).max(1);
        let parts: Vec<Vec<Node>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..count)
                .step_by(chunk)
                .map(|from| {
                    let to = (from + chunk).min(count);
                    scope.spawn(move || {
                        let mut inflate = gix::zlib::Inflate::default();
                        let mut buf = Vec::new();
                        let mut nodes = Vec::new();
                        for i in from..to {
                            let offset = bundle.index.pack_offset_at_index(i as u32);
                            let Ok(entry) = bundle.pack.entry(offset) else {
                                continue;
                            };
                            if entry.header != pack::data::entry::Header::Commit {
                                continue;
                            }
                            buf.resize(entry.decompressed_size as usize, 0);
                            inflate.reset();
                            if bundle
                                .pack
                                .decompress_entry(&entry, &mut inflate, &mut buf)
                                .is_err()
                            {
                                continue;
                            }
                            let id = bundle.index.oid_at_index(i as u32).to_owned();
                            nodes.push(parse_commit(id, &buf, hash));
                        }
                        nodes
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        out.reserve(parts.iter().map(Vec::len).sum());
        for node in parts.into_iter().flatten() {
            out.insert(node.id, node);
        }
    }
    out
}

/// Every commit reachable from `tips`, newest first, children before parents.
pub fn history(repo: &gix::Repository, tips: &[ObjectId]) -> Result<Vec<Commit>, Error> {
    let mut known = prefetch_commits(repo);
    let hash = repo.object_hash();
    let mut seen: gix::hashtable::HashMap<ObjectId, u32> = Default::default();
    let mut nodes: Vec<Node> = Vec::with_capacity(known.len());
    let mut stack: Vec<ObjectId> = tips.to_vec();
    let mut buf = Vec::new();
    while let Some(id) = stack.pop() {
        if seen.contains_key(&id) {
            continue;
        }
        let node = match known.remove(&id) {
            Some(node) => node,
            None => {
                // Missing objects happen in shallow clones; the history ends
                // there.
                if repo.objects.find_commit_iter(&id, &mut buf).is_err() {
                    continue;
                }
                parse_commit(id, &buf, hash)
            }
        };
        seen.insert(id, nodes.len() as u32);
        stack.extend(node.parents.iter().rev().copied());
        nodes.push(node);
    }

    let parents: Vec<Vec<u32>> = nodes
        .iter()
        .map(|n| {
            n.parents
                .iter()
                .filter_map(|p| seen.get(p).copied())
                .collect()
        })
        .collect();
    let times: Vec<u64> = nodes.iter().map(|n| n.time).collect();
    let order = date_order(&times, &parents);

    let hex: Vec<String> = nodes.iter().map(|n| n.id.to_string()).collect();
    let mut slots: Vec<Option<Node>> = nodes.into_iter().map(Some).collect();
    Ok(order
        .into_iter()
        .map(|i| {
            let node = slots[i as usize].take().expect("each commit once");
            Commit {
                id: hex[i as usize].clone(),
                parents: parents[i as usize]
                    .iter()
                    .map(|&p| hex[p as usize].clone())
                    .collect(),
                subject: node.subject,
                author: node.author,
                email: node.email,
                time: node.time,
            }
        })
        .collect())
}

/// Orders commits newest first while keeping every child before its parents,
/// like `git log --date-order`. `parents[i]` holds indices into the same lists.
pub fn date_order(times: &[u64], parents: &[Vec<u32>]) -> Vec<u32> {
    let n = times.len();
    let mut children = vec![0u32; n];
    for list in parents {
        for &p in list {
            children[p as usize] += 1;
        }
    }
    #[derive(PartialEq, Eq)]
    struct Ready(u64, std::cmp::Reverse<u32>);
    impl Ord for Ready {
        fn cmp(&self, other: &Self) -> Ordering {
            self.0.cmp(&other.0).then(self.1.cmp(&other.1))
        }
    }
    impl PartialOrd for Ready {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }
    let mut heap: BinaryHeap<Ready> = (0..n as u32)
        .filter(|&i| children[i as usize] == 0)
        .map(|i| Ready(times[i as usize], std::cmp::Reverse(i)))
        .collect();
    let mut out = Vec::with_capacity(n);
    while let Some(Ready(_, std::cmp::Reverse(i))) = heap.pop() {
        out.push(i);
        for &p in &parents[i as usize] {
            let c = &mut children[p as usize];
            *c -= 1;
            if *c == 0 {
                heap.push(Ready(times[p as usize], std::cmp::Reverse(p)));
            }
        }
    }
    out
}

/// Uncommitted changes, read with `gix`; falls back to `git status`.
fn status_of(repo: &gix::Repository) -> WorkingChanges {
    if repo.workdir().is_none() {
        return WorkingChanges::default();
    }
    match status_gix(repo) {
        Ok(changes) => changes,
        Err(_) => status_cli(&root(repo)).unwrap_or_default(),
    }
}

/// Files worth a thread of their own when looking for changes.
const FILES_PER_THREAD: usize = 2000;

fn status_gix(repo: &gix::Repository) -> Result<WorkingChanges, Error> {
    use gix::status::index_worktree::iter::Summary;
    // This runs each time a file is saved. A thread per core, gix's own
    // choice, costs more than the work itself unless there are many files.
    let files = repo.index_or_empty().map_err(fail)?.entries().len();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = (1 + files / FILES_PER_THREAD).min(cores);
    let iter = repo
        .status(gix::progress::Discard)
        .map_err(fail)?
        .untracked_files(gix::status::UntrackedFiles::Files)
        .index_worktree_options_mut(|o| o.thread_limit = Some(threads))
        .into_iter(Vec::<gix::bstr::BString>::new())
        .map_err(fail)?;
    let mut work = WorkingChanges::default();
    for item in iter {
        let item = item.map_err(fail)?;
        match &item {
            gix::status::Item::IndexWorktree(change) => {
                let Some(summary) = change.summary() else {
                    continue;
                };
                let kind = match summary {
                    Summary::Added => {
                        if matches!(
                            change,
                            gix::status::index_worktree::Item::DirectoryContents { .. }
                        ) {
                            ChangeKind::Untracked
                        } else {
                            ChangeKind::Added
                        }
                    }
                    Summary::Removed => ChangeKind::Deleted,
                    Summary::Renamed | Summary::Copied => ChangeKind::Renamed,
                    Summary::Conflict => ChangeKind::Conflicted,
                    Summary::IntentToAdd => ChangeKind::Added,
                    Summary::Modified | Summary::TypeChange => ChangeKind::Modified,
                };
                let path = change.rela_path().to_str_lossy().into_owned();
                if let gix::status::index_worktree::Item::Rewrite { source, .. } = change {
                    // Not staged yet: a move is a deleted file and a new one,
                    // each staged or discarded on its own.
                    work.unstaged.push(FileChange {
                        path: source.rela_path().to_str_lossy().into_owned(),
                        old_path: None,
                        kind: ChangeKind::Deleted,
                    });
                    work.unstaged.push(FileChange {
                        path,
                        old_path: None,
                        kind: ChangeKind::Untracked,
                    });
                } else {
                    work.unstaged.push(FileChange {
                        path,
                        old_path: None,
                        kind,
                    });
                }
            }
            gix::status::Item::TreeIndex(change) => {
                use gix::diff::index::ChangeRef;
                let (kind, old_path) = match change {
                    ChangeRef::Addition { .. } => (ChangeKind::Added, None),
                    ChangeRef::Deletion { .. } => (ChangeKind::Deleted, None),
                    ChangeRef::Modification { .. } => (ChangeKind::Modified, None),
                    ChangeRef::Rewrite {
                        source_location, ..
                    } => (
                        ChangeKind::Renamed,
                        Some(source_location.to_str_lossy().into_owned()),
                    ),
                };
                work.staged.push(FileChange {
                    path: change.location().to_str_lossy().into_owned(),
                    old_path,
                    kind,
                });
            }
        }
    }
    work.staged.sort_by(|a, b| a.path.cmp(&b.path));
    work.unstaged.sort_by(|a, b| a.path.cmp(&b.path));
    // Conflicted files show once, with the changes not staged.
    let conflicted: Vec<String> = work
        .unstaged
        .iter()
        .filter(|c| c.kind == ChangeKind::Conflicted)
        .map(|c| c.path.clone())
        .collect();
    work.staged.retain(|c| !conflicted.contains(&c.path));
    Ok(work)
}

/// A file staged one way and changed again in the folder shows once.
fn merge_change(by_path: &mut HashMap<String, FileChange>, change: FileChange) {
    use ChangeKind::*;
    match by_path.get_mut(&change.path) {
        None => {
            by_path.insert(change.path.clone(), change);
        }
        Some(existing) => {
            existing.kind = match (existing.kind, change.kind) {
                (Conflicted, _) | (_, Conflicted) => Conflicted,
                // Added in the index and deleted from the folder: nothing left.
                (Added, Deleted) | (Deleted, Added) => Modified,
                (Added, _) | (_, Added) => Added,
                (Renamed, _) | (_, Renamed) => Renamed,
                (Deleted, _) | (_, Deleted) => Deleted,
                (a, _) => a,
            };
            if existing.old_path.is_none() {
                existing.old_path = change.old_path;
            }
        }
    }
}

/// `git status` fallback.
pub fn status_cli(root: &Path) -> Result<WorkingChanges, Error> {
    let out = git(
        root,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
        ],
    )?;
    Ok(parse_porcelain(&out))
}

/// Parses `git status --porcelain=v1 -z`: the first column is the index
/// (staged), the second the working folder.
fn parse_porcelain(text: &str) -> WorkingChanges {
    let mut out = WorkingChanges::default();
    let mut parts = text.split('\0');
    while let Some(entry) = parts.next() {
        if entry.len() < 4 {
            continue;
        }
        let (code, path) = entry.split_at(3);
        let code = code.as_bytes();
        let (x, y) = (code[0], code[1]);
        let old_path = if matches!(x, b'R' | b'C') {
            parts.next().map(str::to_string)
        } else {
            None
        };
        let file = |kind| FileChange {
            path: path.to_string(),
            old_path: None,
            kind,
        };
        match (x, y) {
            (b'?', b'?') => out.unstaged.push(file(ChangeKind::Untracked)),
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => {
                out.unstaged.push(file(ChangeKind::Conflicted))
            }
            _ => {
                let staged = match x {
                    b'R' | b'C' => Some(ChangeKind::Renamed),
                    b'A' => Some(ChangeKind::Added),
                    b'D' => Some(ChangeKind::Deleted),
                    b'M' | b'T' => Some(ChangeKind::Modified),
                    _ => None,
                };
                if let Some(kind) = staged {
                    out.staged.push(FileChange {
                        old_path: old_path.clone(),
                        ..file(kind)
                    });
                }
                match y {
                    b'D' => out.unstaged.push(file(ChangeKind::Deleted)),
                    b'M' | b'T' => out.unstaged.push(file(ChangeKind::Modified)),
                    _ => {}
                }
            }
        }
    }
    out
}

pub(crate) fn parse_id(id: &str) -> Result<ObjectId, Error> {
    ObjectId::from_hex(id.as_bytes()).map_err(fail)
}

/// Message, author and changed files of one commit.
pub fn commit_detail(path: &Path, id: &str) -> Result<CommitDetail, Error> {
    let repo = open_cached(path)?;
    let commit = repo.find_commit(parse_id(id)?).map_err(fail)?;
    let decoded = commit.decode().map_err(fail)?;
    let author = decoded.author().map_err(fail)?;
    let parents: Vec<ObjectId> = decoded.parents().collect();
    let detail = CommitDetail {
        id: id.to_string(),
        parents: parents.iter().map(ToString::to_string).collect(),
        author: author.name.trim().to_str_lossy().into_owned(),
        email: author.email.trim().to_str_lossy().into_owned(),
        time: author.seconds().max(0) as u64,
        offset_minutes: author.time().map_or(0, |t| t.offset / 60),
        message: decoded.message.to_str_lossy().trim_end().to_string(),
        files: Vec::new(),
    };
    let tree = commit.tree().map_err(fail)?;
    let parent_tree = match parents.first() {
        Some(p) => Some(repo.find_commit(*p).map_err(fail)?.tree().map_err(fail)?),
        None => None,
    };
    let files = tree_changes(&repo, parent_tree.as_ref(), &tree)?;
    Ok(CommitDetail { files, ..detail })
}

/// Files that differ between two trees (renames detected), sorted by path.
pub(crate) fn tree_changes(
    repo: &gix::Repository,
    old: Option<&gix::Tree<'_>>,
    new: &gix::Tree<'_>,
) -> Result<Vec<FileChange>, Error> {
    let changes = repo.diff_tree_to_tree(old, new, None).map_err(fail)?;
    let mut files: Vec<FileChange> = changes
        .into_iter()
        .filter(|c| !c.entry_mode().is_tree())
        .map(|c| {
            use gix::object::tree::diff::ChangeDetached as C;
            match c {
                C::Addition { location, .. } => FileChange {
                    path: location.to_str_lossy().into_owned(),
                    old_path: None,
                    kind: ChangeKind::Added,
                },
                C::Deletion { location, .. } => FileChange {
                    path: location.to_str_lossy().into_owned(),
                    old_path: None,
                    kind: ChangeKind::Deleted,
                },
                C::Modification { location, .. } => FileChange {
                    path: location.to_str_lossy().into_owned(),
                    old_path: None,
                    kind: ChangeKind::Modified,
                },
                C::Rewrite {
                    source_location,
                    location,
                    ..
                } => FileChange {
                    path: location.to_str_lossy().into_owned(),
                    old_path: Some(source_location.to_str_lossy().into_owned()),
                    kind: ChangeKind::Renamed,
                },
            }
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// Content of `path` in `tree`, if it is a file there.
pub(crate) fn blob_at(tree: &gix::Tree<'_>, path: &str) -> Option<Vec<u8>> {
    let entry = tree.lookup_entry_by_path(path).ok()??;
    if entry.mode().is_tree() {
        return None;
    }
    let object = entry.object().ok()?;
    Some(object.data.clone())
}

/// Diff of one file in a commit, against the commit's first parent.
pub fn commit_file_diff(path: &Path, id: &str, file: &FileChange) -> Result<FileDiff, Error> {
    let repo = open_cached(path)?;
    let commit = repo.find_commit(parse_id(id)?).map_err(fail)?;
    let tree = commit.tree().map_err(fail)?;
    let old_path = file.old_path.as_deref().unwrap_or(&file.path);
    let old = match commit.parent_ids().next() {
        Some(p) => {
            let parent_tree = p
                .object()
                .map_err(fail)?
                .try_into_commit()
                .map_err(fail)?
                .tree()
                .map_err(fail)?;
            blob_at(&parent_tree, old_path)
        }
        None => None,
    };
    let new = blob_at(&tree, &file.path);
    Ok(diff_bytes(
        old.as_deref().unwrap_or_default(),
        new.as_deref().unwrap_or_default(),
    ))
}

/// Diff of one uncommitted file: last commit against the working folder.
pub fn worktree_file_diff(path: &Path, file: &FileChange) -> Result<FileDiff, Error> {
    let repo = open_cached(path)?;
    let old_path = file.old_path.as_deref().unwrap_or(&file.path);
    let old = repo
        .head_tree()
        .ok()
        .and_then(|tree| blob_at(&tree, old_path));
    let new = match file.kind {
        ChangeKind::Deleted => None,
        _ => std::fs::read(root(&repo).join(&file.path)).ok(),
    };
    Ok(diff_bytes(
        old.as_deref().unwrap_or_default(),
        new.as_deref().unwrap_or_default(),
    ))
}

/// Compares two file contents.
pub fn diff_bytes(old: &[u8], new: &[u8]) -> FileDiff {
    let largest = old.len().max(new.len());
    if largest > MAX_DIFF_BYTES {
        return FileDiff::TooLarge(largest);
    }
    let binary = |b: &[u8]| b[..b.len().min(8000)].contains(&0);
    if binary(old) || binary(new) {
        return FileDiff::Binary;
    }
    FileDiff::Text(rumbo_diff::rich(
        &String::from_utf8_lossy(old),
        &String::from_utf8_lossy(new),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TempRepo;

    #[test]
    fn date_order_keeps_children_first() {
        // 0 is a child of 1 but has an older time (clock skew).
        let times = [10, 20, 30];
        let parents = vec![vec![1], vec![], vec![1]];
        let order = date_order(&times, &parents);
        assert_eq!(order, [2, 0, 1]);
    }

    #[test]
    fn date_order_newest_first() {
        let times = [1, 3, 2];
        let parents = vec![vec![], vec![0], vec![0]];
        assert_eq!(date_order(&times, &parents), [1, 2, 0]);
    }

    #[test]
    fn porcelain_parses_kinds_and_renames() {
        let text = " M src/a.rs\0?? new.txt\0R  b.rs\0old_b.rs\0UU c.rs\0D  gone.rs\0MM both.rs\0";
        let work = parse_porcelain(text);
        let kinds = |list: &[FileChange]| -> Vec<(String, ChangeKind)> {
            list.iter().map(|c| (c.path.clone(), c.kind)).collect()
        };
        let s = |p: &str, k| (p.to_string(), k);
        assert_eq!(
            kinds(&work.staged),
            [
                s("b.rs", ChangeKind::Renamed),
                s("gone.rs", ChangeKind::Deleted),
                s("both.rs", ChangeKind::Modified),
            ]
        );
        assert_eq!(
            kinds(&work.unstaged),
            [
                s("src/a.rs", ChangeKind::Modified),
                s("new.txt", ChangeKind::Untracked),
                s("c.rs", ChangeKind::Conflicted),
                s("both.rs", ChangeKind::Modified),
            ]
        );
        assert_eq!(work.staged[0].old_path.as_deref(), Some("old_b.rs"));
        assert_eq!(merged(&work).len(), 6);
    }

    #[test]
    fn base_prefers_local_then_origin() {
        let r = |name: &str, kind| Ref {
            name: name.into(),
            kind,
            target: String::new(),
        };
        let refs = [
            r("upstream/main", RefKind::Remote),
            r("origin/main", RefKind::Remote),
            r("topic", RefKind::Local),
        ];
        assert_eq!(
            base_ref(&refs).map(|r| r.name.as_str()),
            Some("origin/main")
        );
        let mut with_local = refs.to_vec();
        with_local.push(r("master", RefKind::Local));
        assert_eq!(
            base_ref(&with_local).map(|r| r.name.as_str()),
            Some("master")
        );
        assert_eq!(base_ref(&[r("topic", RefKind::Local)]), None);
    }

    #[test]
    fn diff_bytes_detects_binary_and_text() {
        assert_eq!(diff_bytes(b"a\0b", b"a"), FileDiff::Binary);
        let FileDiff::Text(lines) = diff_bytes(b"one\n", b"two\n") else {
            panic!("text expected");
        };
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn load_reads_history_refs_and_status() {
        let repo = TempRepo::new("load");
        repo.write("a.txt", "hello\n");
        repo.commit_at("first", 1_000);
        repo.git(&["switch", "--quiet", "-c", "feature"]);
        repo.write("a.txt", "hello world\n");
        repo.commit_at("second", 2_000);
        repo.git(&["tag", "v1"]);
        repo.git(&["switch", "--quiet", "main"]);
        repo.write("b.txt", "x\n");
        repo.commit_at("third", 3_000);
        repo.git(&["merge", "--quiet", "--no-ff", "--no-edit", "feature"]);
        repo.git(&["switch", "--quiet", "feature"]);
        repo.write("a.txt", "changed\n");
        repo.write("new.txt", "new\n");

        let snap = load(&repo.0).unwrap();
        let s = &snap.summary;
        assert_eq!(s.current_branch.as_deref(), Some("feature"));
        assert_eq!(s.base_branch.as_deref(), Some("main"));
        assert_eq!((s.ahead, s.behind), (0, 2));
        assert_eq!(s.unpushed, None);
        assert_eq!(s.changed_files, 2);
        assert_eq!(snap.commits.len(), 4);
        // The merge is newest; children always come before parents.
        assert_eq!(snap.commits[0].parents.len(), 2);
        assert_eq!(snap.commits[3].subject, "first");
        assert_eq!(snap.commits[3].time, 1_000);
        assert_eq!(snap.commits[3].author, "Test");
        let names: Vec<_> = snap
            .refs
            .iter()
            .map(|r| (r.name.as_str(), r.kind))
            .collect();
        assert_eq!(
            names,
            [
                ("feature", RefKind::Local),
                ("main", RefKind::Local),
                ("v1", RefKind::Tag)
            ]
        );
        let kinds: Vec<_> = snap
            .changes
            .iter()
            .map(|c| (c.path.as_str(), c.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                ("a.txt", ChangeKind::Modified),
                ("new.txt", ChangeKind::Untracked)
            ]
        );
        assert_eq!(status_cli(&repo.0).unwrap(), snap.work);
        assert!(snap.work.staged.is_empty());

        // Staged and changed again: in both lists, once in the merged one.
        repo.git(&["add", "a.txt"]);
        repo.write("a.txt", "changed again\n");
        let work = working(&repo.0).unwrap();
        assert_eq!(work.staged.len(), 1);
        assert_eq!(work.unstaged.len(), 2);
        assert_eq!(merged(&work).len(), 2);
        assert_eq!(status_cli(&repo.0).unwrap(), work);
        repo.git(&["reset", "--quiet", "a.txt"]);
        repo.write("a.txt", "changed\n");

        // Commit details and diffs.
        let second = snap.commits.iter().find(|c| c.subject == "second").unwrap();
        let detail = commit_detail(&repo.0, &second.id).unwrap();
        assert_eq!(detail.message, "second");
        assert_eq!(detail.email, "test@example.com");
        assert_eq!(detail.files.len(), 1);
        assert_eq!(detail.files[0].kind, ChangeKind::Modified);
        let FileDiff::Text(lines) =
            commit_file_diff(&repo.0, &second.id, &detail.files[0]).unwrap()
        else {
            panic!("text diff expected");
        };
        assert_eq!(rumbo_diff::stats(&lines), (1, 1));
        let FileDiff::Text(lines) = worktree_file_diff(&repo.0, &snap.changes[1]).unwrap() else {
            panic!("text diff expected");
        };
        assert_eq!(rumbo_diff::stats(&lines), (1, 0));

        let summary = summary(&repo.0).unwrap();
        assert_eq!(summary, snap.summary);

        // Packed objects are read ahead in parallel; the result is the same.
        repo.git(&["gc", "--quiet"]);
        let packed = load(&repo.0).unwrap();
        assert_eq!(packed.commits, snap.commits);
    }

    #[test]
    fn upstream_counts_come_from_the_tracking_branch() {
        let repo = TempRepo::new("upstream");
        repo.commit_at("one", 1_000);
        repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        repo.git(&[
            "remote",
            "add",
            "origin",
            "https://example.invalid/repo.git",
        ]);
        repo.git(&["config", "branch.main.remote", "origin"]);
        repo.git(&["config", "branch.main.merge", "refs/heads/main"]);
        repo.commit_at("two", 2_000);
        let s = summary(&repo.0).unwrap();
        assert_eq!((s.unpushed, s.unpulled), (Some(1), Some(0)));
        let snap = load(&repo.0).unwrap();
        assert!(
            snap.refs
                .iter()
                .any(|r| r.name == "origin/main" && r.kind == RefKind::Remote)
        );
    }

    #[test]
    fn empty_repository_loads() {
        let repo = TempRepo::new("empty");
        let snap = load(&repo.0).unwrap();
        assert!(snap.commits.is_empty());
        assert_eq!(snap.summary.current_branch.as_deref(), Some("main"));
        assert_eq!(snap.summary.head, None);
    }

    #[test]
    fn plain_folder_is_not_a_repo() {
        let dir = std::env::temp_dir().join(format!("rumbo-core-plain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A temp folder could itself sit inside a repository; only check the
        // error kind when it does not.
        if let Err(e) = load(&dir) {
            assert_eq!(e, Error::NotARepo);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
