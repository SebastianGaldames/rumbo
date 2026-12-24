use super::*;
use std::path::PathBuf;

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// On `work`, one commit after `main`: a.txt changed, old.txt deleted, and
/// b.txt, c/d.txt and .env new. b.txt is staged.
fn sample(name: &str) -> (Folder, PathBuf) {
    let repo = std::env::temp_dir().join(format!("rumbo-organize-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&repo);
    std::fs::create_dir_all(repo.join("c")).unwrap();
    let put = |name: &str, text: &str| std::fs::write(repo.join(name), text).unwrap();
    put("a.txt", "one\n");
    put("old.txt", "old\n");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Ana"]);
    git(&repo, &["config", "user.email", "ana@example.com"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "First"]);
    git(&repo, &["switch", "-q", "-c", "work"]);
    put("a.txt", "two\n");
    put("b.txt", "b\n");
    put("c/d.txt", "d\n");
    put(".env", "KEY=1\n");
    std::fs::remove_file(repo.join("old.txt")).unwrap();
    git(&repo, &["add", "b.txt"]);
    (Folder(repo.clone()), repo)
}

fn no_card(_: &Offer) -> Result<String, String> {
    panic!("no card was asked for")
}

fn git(repo: &Path, args: &[&str]) -> String {
    write::run(repo, args).unwrap().trim().to_string()
}

/// The numbers of these files, as the AI gets them.
fn numbers(at: &Place, names: &[&str]) -> Vec<usize> {
    let sent = at.sent();
    let of = |n: &&str| 1 + sent.iter().position(|f| f.path == **n).unwrap();
    names.iter().map(of).collect()
}

fn two_branches(repo: &Path) -> Plan {
    let at = place(repo).unwrap().unwrap();
    let answer = serde_json::json!({ "branches": [
        { "name": "feat/x", "commits": [
            { "summary": "Add b", "description": "Why.", "files": numbers(&at, &["b.txt"]) },
            { "summary": "Add d", "files": numbers(&at, &["c/d.txt"]) },
        ]},
        { "name": null, "commits": [
            { "summary": "Change a", "files": numbers(&at, &["a.txt", "old.txt"]) },
        ]},
    ]});
    parse(&format!("Sure:\n```json\n{answer}\n```"), at).unwrap()
}

fn files_in(repo: &Path, rev: &str) -> String {
    git(repo, &["ls-tree", "-r", "--name-only", rev]).replace('\n', " ")
}

#[test]
fn each_branch_gets_only_its_files() {
    let (_f, repo) = sample("apply");
    let plan = two_branches(&repo);
    assert_eq!((plan.new_branches(), plan.commits()), (1, 3));
    assert_eq!(plan.left.len(), 1, "the secret stays: {:?}", plan.left);
    let done = plan.apply(&repo, no_card).unwrap();
    assert_eq!(
        (done.branches, done.commits, done.on.as_str()),
        (1, 3, "work")
    );
    assert_eq!(files_in(&repo, "feat/x"), "a.txt b.txt c/d.txt old.txt");
    assert_eq!(git(&repo, &["show", "feat/x:a.txt"]), "one");
    assert_eq!(files_in(&repo, "work"), "a.txt");
    assert_eq!(git(&repo, &["show", "work:a.txt"]), "two");
    let said = git(&repo, &["log", "--format=%B", "-1", "feat/x~1"]);
    assert_eq!(said, "Add b\n\nWhy.");
    assert_eq!(git(&repo, &["status", "--short"]), "?? .env");
    assert_eq!(sync::current_branch(&repo).as_deref(), Some("work"));
}

#[test]
fn a_failure_loses_nothing() {
    let (_f, repo) = sample("fail");
    let plan = two_branches(&repo);
    let hook = repo.join(".git/hooks/commit-msg");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\n! grep -q 'Add d' \"$1\"\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let Err(Stopped::Failed { commits, .. }) = plan.apply(&repo, no_card) else {
        panic!("the hook should stop it");
    };
    assert_eq!(commits, 1);
    assert_eq!(sync::current_branch(&repo).as_deref(), Some("work"));
    assert_eq!(git(&repo, &["show", "feat/x:b.txt"]), "b");
    for (file, text) in [("a.txt", "two\n"), ("c/d.txt", "d\n"), (".env", "KEY=1\n")] {
        assert_eq!(std::fs::read_to_string(repo.join(file)).unwrap(), text);
    }
}

#[test]
fn an_empty_branch_does_not_stay() {
    let (_f, repo) = sample("empty");
    let mut plan = two_branches(&repo);
    // Not a change any more by the time it is committed.
    plan.branches[0].commits[0].files[0].path = "nope.txt".into();
    assert!(plan.apply(&repo, no_card).is_err());
    assert_eq!(
        git(&repo, &["branch", "--format=%(refname:short)"]),
        "main\nwork"
    );
    assert_eq!(std::fs::read_to_string(repo.join("b.txt")).unwrap(), "b\n");
}

#[test]
fn stops_when_something_changed_meanwhile() {
    let (_f, repo) = sample("moved");
    let plan = two_branches(&repo);
    std::fs::write(repo.join("later.txt"), "x").unwrap();
    assert!(matches!(plan.apply(&repo, no_card), Err(Stopped::Moved)));
    assert_eq!(git(&repo, &["diff", "--cached", "--name-only"]), "b.txt");
}

#[test]
fn one_new_branch_is_where_the_person_ends() {
    let (_f, repo) = sample("one");
    let mut plan = two_branches(&repo);
    plan.branches.pop();
    assert_eq!(plan.apply(&repo, no_card).unwrap().on, "feat/x");
    assert_eq!(sync::current_branch(&repo).as_deref(), Some("feat/x"));
    assert_eq!(
        std::fs::read_to_string(repo.join("a.txt")).unwrap(),
        "two\n"
    );
}

#[test]
fn answers_are_put_right() {
    let file = |p: &str| FileChange {
        path: p.into(),
        old_path: None,
        kind: rumbo_core::ChangeKind::Modified,
    };
    let at = Place {
        branch: "main".into(),
        on_main: true,
        files: ["a", "b", "c", ".env"].map(file).to_vec(),
        taken: vec!["main".into(), "Feat/x".into()],
        ..Place::default()
    };
    let answer = r#"{"branches":[
        {"name":"feat/x","commits":[{"summary":"A","files":[1,1,9,0]},{"summary":"","files":[2]}]},
        {"name":"feat/x","commits":[{"summary":"B","files":[1,2]}]},
        {"name":"empty","commits":[]},
        {"name":"bad name","commits":[{"summary":"C\nmore","files":[4]}]}]}"#;
    let plan = parse(answer, at.clone()).unwrap();
    let names: Vec<_> = plan
        .branches
        .iter()
        .map(|b| b.name.clone().unwrap())
        .collect();
    assert_eq!(names, ["feat/x-2", "feat/x-3"]);
    assert_eq!(plan.branches[1].commits[0].files, [file("b")]);
    assert_eq!(plan.left, [file("c"), file(".env")]);
    assert!(!plan.writes_main() && plan.in_one_branch().writes_main());
    assert!(parse("I cannot", at.clone()).is_none());
    assert!(parse(r#"{"branches":[]}"#, at).is_none());

    let one = plan.in_one_commit();
    assert_eq!(one.commits(), 1);
    assert_eq!(one.branches[0].commits[0].body, "- A\n- B");
    let mut moved = plan.clone();
    moved.move_file("a", Some((1, 0)));
    assert_eq!((moved.branches.len(), moved.commits()), (1, 1));
    assert_eq!(moved.branches[0].commits[0].files.len(), 2);
    moved.move_file("b", None);
    assert_eq!(moved.left.len(), 3);
    assert_eq!(plan.wrong(), None);
    moved.branches[0].name = Some("feat/X".into());
    assert_eq!(moved.wrong(), Some(Wrong::Branch));
}

#[test]
fn the_preview_forks_at_the_current_commit() {
    let (_f, repo) = sample("preview");
    let plan = two_branches(&repo);
    let snap = read::load(&repo).unwrap();
    let (shown, new) = plan.preview(&snap, 1);
    assert_eq!((new, shown.commits.len()), (3, 4));
    let ids: Vec<&str> = shown.commits.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids[..3], ["new-1-0", "new-0-1", "new-0-0"]);
    assert_eq!(shown.commits[0].parents[0], plan.at.head);
    assert_eq!(shown.commits[2].parents[0], plan.at.head);
    let graph = rumbo_graph::Graph::new(
        &shown,
        &rumbo_graph::Options {
            show_all: true,
            ..Default::default()
        },
    );
    assert_ne!(graph.rows[0].lane, graph.rows[1].lane);
}

/// On `feat/WEB-1`, with a card for one branch and none for the other.
fn with_cards(repo: &Path) -> Plan {
    git(repo, &["branch", "-m", "feat/WEB-1"]);
    let mut at = place(repo).unwrap().unwrap();
    at.key = Some("WEB-1".into());
    at.style = Style::After("({key})".into());
    at.cards = Cards {
        on: true,
        open: vec![("WEB-7".into(), "Letra D".into())],
        projects: vec!["WEB".into()],
        next: vec![("WEB".into(), 8)],
        prefixes: ["feat", "fix", "docs"].map(String::from).to_vec(),
        prefix: "feat".into(),
        ..Cards::default()
    };
    let answer = serde_json::json!({ "branches": [
        { "name": "fix/d", "card": "web-7", "commits": [
            { "summary": "Add d", "files": numbers(&at, &["c/d.txt"]) }]},
        { "name": "b", "card": "WEB-99", "new_card": { "title": "Letra B" }, "commits": [
            { "summary": "Add b", "files": numbers(&at, &["b.txt"]) }]},
        { "name": "docs/env", "commits": [
            { "summary": "Drop old", "files": numbers(&at, &["old.txt"]) }]},
        { "name": "feat/again", "card": "WEB-1", "commits": [
            { "summary": "Change a", "files": numbers(&at, &["a.txt"]) }]},
    ]});
    parse(&answer.to_string(), at).unwrap()
}

#[test]
fn cards_name_branches_and_commits() {
    let (_f, repo) = sample("cards");
    let mut plan = with_cards(&repo);
    let names = |p: &Plan| -> Vec<String> {
        let name = |b: &PlanBranch| b.name.clone().unwrap_or_default();
        p.branches.iter().map(name).collect()
    };
    let said = |p: &Plan| -> Vec<String> {
        let commits = p.branches.iter().flat_map(|b| &b.commits);
        commits.map(|c| c.summary.clone()).collect()
    };
    // Each branch has a card: a new one where none is right.
    assert_eq!(
        names(&plan),
        [
            "fix/WEB-7-letra-d",
            "feat/WEB-8-letra-b",
            "docs/WEB-9-drop-old",
            ""
        ]
    );
    assert_eq!((plan.new_cards(), plan.wrong()), (2, None));
    let before = plan.clone();
    plan.want_card(1, false);
    plan.want_card(2, false);
    assert_eq!(names(&plan)[1..3], ["b", "docs/env"]);
    // A card that is not there is not believed.
    assert_eq!(
        said(&plan),
        ["Add d (WEB-7)", "Add b", "Drop old", "Change a (WEB-1)"]
    );
    assert_eq!(plan.new_cards(), 0);
    plan.want_card(1, true);
    plan.want_card(2, true);
    assert_eq!(plan, before);
    assert_eq!(names(&plan)[1], "feat/WEB-8-letra-b");
    assert_eq!(said(&plan)[1], "Add b (WEB-8)");
    let one = plan.in_one_branch();
    assert_eq!(one.new_cards(), 0);
    assert_eq!(
        said(&one),
        [
            "Add d (WEB-1)",
            "Add b (WEB-1)",
            "Drop old (WEB-1)",
            "Change a (WEB-1)"
        ]
    );
    // Someone made two cards meanwhile: Jira's numbers count.
    let real = |o: &Offer| Ok(if o.key == "WEB-8" { "WEB-10" } else { "WEB-11" }.to_string());
    let done = plan.apply(&repo, real);
    assert_eq!(done.unwrap().cards, ["WEB-10", "WEB-11"]);
    let made = git(&repo, &["log", "--format=%s", "-1", "docs/WEB-11-drop-old"]);
    assert_eq!(made, "Drop old (WEB-11)");
    let made = git(&repo, &["log", "--format=%s", "-1", "feat/WEB-10-letra-b"]);
    assert_eq!(made, "Add b (WEB-10)");
}

#[test]
fn a_format_with_only_the_key_gives_different_names() {
    let (_f, repo) = sample("only-key");
    let mut at = with_cards(&repo).at;
    at.cards.format = "{key}".into();
    at.cards.next.clear();
    let answer = serde_json::json!({ "branches": [
        { "name": "feat/x", "commits": [{ "summary": "X", "files": [1] }]},
        { "name": "fix/y", "commits": [{ "summary": "Y", "files": [2] }]},
    ]})
    .to_string();
    let plan = parse(&answer, at.clone()).unwrap();
    let names: Vec<_> = plan
        .branches
        .iter()
        .filter_map(|b| b.name.as_deref())
        .collect();
    assert_eq!(names, ["feat/WEB-N", "fix/WEB-N2"]);
    assert_eq!(plan.wrong(), None);
    at.cards.next = vec![("WEB".into(), 21)];
    let plan = parse(&answer, at.clone()).unwrap();
    let names: Vec<_> = (plan.branches.iter())
        .filter_map(|b| b.name.as_deref())
        .collect();
    assert_eq!(names, ["feat/WEB-21", "fix/WEB-22"]);
    at.cards.failed = true;
    assert_eq!(parse(&answer, at).unwrap().new_cards(), 0);
}

#[test]
fn no_card_no_commits() {
    let (_f, repo) = sample("no-card");
    let mut plan = with_cards(&repo);
    let result = plan.apply(&repo, |_| Err("no".into()));
    assert!(matches!(result, Err(Stopped::Card { cards, .. }) if cards.is_empty()));
    assert_eq!(git(&repo, &["diff", "--cached", "--name-only"]), "b.txt");
    assert_eq!(git(&repo, &["rev-list", "--all", "--count"]), "1");
    plan.branches[1].offer.as_mut().unwrap().title.clear();
    assert_eq!(plan.wrong(), Some(Wrong::Card));
}
