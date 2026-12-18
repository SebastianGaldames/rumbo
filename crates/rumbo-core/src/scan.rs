//! Finds repositories inside a folder, so a folder of repositories can be
//! opened as a project.

use std::path::{Path, PathBuf};

/// How deep [`find_repos`] looks below the folder.
pub const MAX_DEPTH: usize = 2;

/// Folders never worth looking into.
const SKIP: [&str; 4] = ["node_modules", "target", "vendor", "dist"];

/// Whether `path` is the root of a working folder (it has a `.git` folder,
/// or a `.git` file for worktrees and submodules).
pub fn is_repo_root(path: &Path) -> bool {
    path.join(".git").exists()
}

/// Repositories at most [`MAX_DEPTH`] levels below `folder`, sorted by path.
/// The folder itself is not included, and nothing inside a repository is
/// searched.
pub fn find_repos(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    walk(folder, 1, &mut found);
    found.sort();
    found
}

fn walk(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || SKIP.contains(&name.as_ref()) {
            continue;
        }
        let path = entry.path();
        if is_repo_root(&path) {
            found.push(path);
        } else if depth < MAX_DEPTH {
            walk(&path, depth + 1, found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_repos_two_levels_deep() {
        let root = std::env::temp_dir().join(format!("rumbo-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mk = |p: &str| std::fs::create_dir_all(root.join(p)).unwrap();
        mk("api/.git");
        mk("api/inner/.git"); // inside a repo: ignored
        mk("group/web/.git");
        mk("group/deep/er/.git"); // three levels: too deep
        mk("node_modules/pkg/.git");
        mk(".hidden/.git");
        mk("plain");
        std::fs::write(root.join("group/worktree.txt"), "").unwrap();
        mk("group/wt");
        std::fs::write(root.join("group/wt/.git"), "gitdir: elsewhere").unwrap();

        let found = find_repos(&root);
        let rel: Vec<String> = found
            .iter()
            .map(|p| {
                p.strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(rel, ["api", "group/web", "group/wt"]);
        assert!(is_repo_root(&root.join("api")));
        assert!(!is_repo_root(&root));
        let _ = std::fs::remove_dir_all(&root);
    }
}
