use super::*;
use rumbo_core::forge::tool::Runner;

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn save(path: PathBuf, change: impl Fn(&mut Value)) {
    let mut v = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    change(&mut v);
    std::fs::write(path, v.to_string()).unwrap();
}

/// Pull request 42 into `main` and 41 on top of it, with the fake `gh` and
/// a folder as GitHub.
fn stack(name: &str) -> (Folder, PathBuf, Forge) {
    let base = std::env::temp_dir().join(format!("rumbo-pulls-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (repo, gh) = (base.join("app"), base.join("fake/gh"));
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&gh).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rumbo-core/fixtures/forge/gh");
    for f in std::fs::read_dir(fixtures).unwrap().flatten() {
        if f.path().is_file() {
            std::fs::copy(f.path(), gh.join(f.file_name())).unwrap();
        }
    }
    let git = |args: &[&str]| write::run(&repo, args).unwrap();
    let url = "https://github.com/example/demo.git";
    let remote = base.join("remote.git").display().to_string();
    let remote = remote.replace('\\', "/");
    git(&["init", "-q", "-b", "main"]);
    git(&["init", "-q", "--bare", &remote]);
    git(&["config", "user.name", "Ana"]);
    git(&["config", "user.email", "ana@example.com"]);
    git(&["config", "commit.gpgsign", "false"]);
    git(&["config", &format!("url.{remote}.insteadOf"), url]);
    git(&["remote", "add", "origin", url]);
    let mut heads = Vec::new();
    for branch in ["main", "feature/dark-mode", "feature/login"] {
        if branch != "main" {
            git(&["switch", "-q", "-c", branch]);
        }
        std::fs::write(repo.join("a.txt"), branch).unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", branch]);
        git(&["push", "-q", "-u", "origin", branch]);
        heads.push(git(&["rev-parse", "HEAD"]).trim().to_string());
    }
    for (file, base, head) in [
        ("pr-view-42.json", "main", &heads[1]),
        ("pr-view-41.json", "feature/dark-mode", &heads[2]),
    ] {
        save(gh.join(file), |v| {
            v["baseRefName"] = base.into();
            v["headRefOid"] = head.as_str().into();
            v["mergeable"] = "MERGEABLE".into();
            v["mergeStateStatus"] = "CLEAN".into();
        });
    }
    save(gh.join("pr-list.json"), |v| {
        for pr in v.as_array_mut().unwrap() {
            if pr["number"] == 41 {
                pr["baseRefName"] = "feature/dark-mode".into();
            }
        }
    });
    let forge = forge::detect_with(&repo, &Runner::Fake(base.join("fake"))).unwrap();
    (Folder(base), repo, forge)
}

#[test]
fn a_stack_goes_in_order_into_the_same_base() {
    let (_f, repo, forge) = stack("merge");
    let args = json!({ "numbers": [42, 41], "action": "merge" });
    let p = plan_in(&repo, forge, &args, &Settings::default()).unwrap();
    let shown = p.describe();
    assert_eq!(shown["prs"][0]["base"], "main");
    assert_eq!(shown["prs"][1]["base"], "main");
    assert_eq!(shown["prs"][1]["delete"], "feature/login");
    let said = p.run(|| false).unwrap();
    for line in [
        "#42: merged into main",
        "#41: merged into main",
        "deleted branch: feature/login",
        "now on: main",
    ] {
        assert!(said.contains(line), "{said}");
    }
    let left = write::run(&repo, &["branch", "-a", "--format=%(refname:short)"]).unwrap();
    assert!(!left.contains("feature/"), "{left}");
}

#[test]
fn stops_at_the_first_that_changed() {
    let (f, repo, forge) = stack("changed");
    let args = json!({ "numbers": [42, 41], "action": "merge" });
    let p = plan_in(&repo, forge, &args, &Settings::default()).unwrap();
    save(f.0.join("fake/gh/pr-view-41.json"), |v| {
        v["headRefOid"] = "0000".into();
    });
    let e = p.run(|| false).unwrap_err();
    assert!(
        e.starts_with("#41: it changed") && e.contains("#42: merged"),
        "{e}"
    );
}

#[test]
fn refuses_before_asking() {
    let (_f, repo, forge) = stack("refuse");
    let fails = |args: Value| {
        let p = plan_in(&repo, forge.clone(), &args, &Settings::default());
        p.err().expect("it should be refused")
    };
    assert!(fails(json!({ "action": "merge" })).contains("numbers"));
    assert!(fails(json!({ "numbers": [42], "action": "explode" })).contains("Unknown"));
    assert!(fails(json!({ "numbers": [42], "action": "comment" })).contains("text"));
    assert!(fails(json!({ "numbers": [42], "action": "delete_branch" })).contains("open"));
    assert!(fails(json!({ "numbers": [42, 42], "action": "close" })).contains("twice"));
    assert!(fails(json!({ "numbers": [42], "action": "reopen" })).contains("is open"));
}

#[test]
fn merges_alone_only_where_chosen_and_never_into_main() {
    let (f, repo, forge) = stack("free");
    let mut own = Settings::default();
    own.add_recent(repo.clone());
    own.set_ai_step(Some(&repo), AiStep::Merge, true);
    let free = |numbers: Value, action: &str, s: &Settings| {
        let args =
            json!({ "numbers": numbers, "action": action, "text": "x", "delete_branch": false });
        plan_in(&repo, forge.clone(), &args, s).unwrap().free(s)
    };
    let clean = |file: &str| {
        save(f.0.join("fake/gh").join(file), |v| {
            v["statusCheckRollup"] = json!([]);
            v["reviewDecision"] = "".into();
        });
    };
    clean("pr-view-41.json");
    clean("pr-view-42.json");
    // 41 goes into feature/dark-mode, 42 into main.
    assert!(free(json!([41]), "merge", &own));
    assert!(!free(json!([42]), "merge", &own), "main");
    assert!(!free(json!([42, 41]), "merge", &own), "one goes into main");
    assert!(!free(json!([41]), "comment", &own));
    assert!(!free(json!([41]), "close", &own));
    assert!(!free(json!([41]), "merge", &Settings::default()));
    save(f.0.join("fake/gh/pr-view-41.json"), |v| {
        v["reviewDecision"] = "CHANGES_REQUESTED".into();
    });
    assert!(!free(json!([41]), "merge", &own), "changes requested");
    save(f.0.join("fake/gh/pr-view-41.json"), |v| {
        v["reviewDecision"] = "".into();
        v["statusCheckRollup"] = json!([{ "__typename": "CheckRun", "name": "test",
            "status": "COMPLETED", "conclusion": "FAILURE" }]);
    });
    assert!(!free(json!([41]), "merge", &own), "failed checks");
}

#[test]
fn each_action_has_its_switch() {
    let (f, repo, forge) = stack("switches");
    let on = |step: AiStep| {
        let mut s = Settings::default();
        s.add_recent(repo.clone());
        s.set_ai_step(Some(&repo), step, true);
        s
    };
    let free = |step: AiStep, args: Value| {
        let s = on(step);
        plan_in(&repo, forge.clone(), &args, &s).unwrap().free(&s)
    };
    let one = |action: &str| {
        json!({ "numbers": [41], "action": action, "text": "x",
            "base": "other" })
    };
    let change = |v: Value| {
        save(f.0.join("fake/gh/pr-view-41.json"), |pr| {
            for (key, value) in v.as_object().unwrap() {
                pr[key] = value.clone();
            }
        });
    };
    change(json!({ "statusCheckRollup": [], "reviewDecision": "" }));
    for (action, step) in [
        ("comment", AiStep::Comment),
        ("edit", AiStep::Edit),
        ("retarget", AiStep::Edit),
        ("draft", AiStep::Edit),
        ("ready", AiStep::Edit),
        ("approve", AiStep::Review),
        ("request_changes", AiStep::Review),
        ("close", AiStep::Close),
    ] {
        for other in AiStep::ALL {
            assert_eq!(
                free(other, one(action)),
                other == step,
                "{action} {other:?}"
            );
        }
    }
    let mut args = one("retarget");
    args["base"] = "main".into();
    assert!(!free(AiStep::Edit, args), "into main");
    let mut args = one("close");
    args["delete_branch"] = true.into();
    assert!(!free(AiStep::Close, args), "a branch not merged");
    change(
        json!({ "statusCheckRollup": [{ "__typename": "CheckRun", "name": "test",
        "status": "COMPLETED", "conclusion": "FAILURE",
        "detailsUrl": "https://github.com/example/demo/actions/runs/7/job/8" }] }),
    );
    assert!(!free(AiStep::Review, one("approve")), "failed checks");
    assert!(free(AiStep::Rerun, one("rerun")));
    change(json!({ "state": "CLOSED" }));
    assert!(free(AiStep::Close, one("reopen")));
    assert!(!free(AiStep::Delete, one("delete_branch")), "not merged");
    change(json!({ "state": "MERGED" }));
    assert!(free(AiStep::Delete, one("delete_branch")));
}
