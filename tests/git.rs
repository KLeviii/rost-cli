//! `rost changes` against temporary repositories built with the `git` CLI
//! (FR-GIT, ROADMAP §2 "Integration with Git").
//!
//! Fixtures use repository-local configuration and ignore the user's global
//! configuration while they are built. Goldens contain no commit hashes.

use std::path::{Path, PathBuf};
use std::process::Command;

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

struct Repo(PathBuf);

impl Repo {
    fn new(tag: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("rost-git-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create fixture dir");
        let repo = Repo(dir);
        repo.git(&["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("core.autocrlf", "false"),
            ("core.safecrlf", "false"),
            ("commit.gpgsign", "false"),
            ("user.name", "ROST Test"),
            ("user.email", "test@example.invalid"),
            ("merge.conflictstyle", "merge"),
        ] {
            repo.git(&["config", key, value]);
        }
        repo
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(&self.0)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", self.0.join(".no-global-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .expect("run git");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, content).expect("write fixture file");
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    fn rost(&self, args: &[&str]) -> (i32, serde_json::Value) {
        rost_in(&self.0, args)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rost_in(dir: &Path, args: &[&str]) -> (i32, serde_json::Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_rost"))
        .args(["--root"])
        .arg(dir)
        .args(args)
        .output()
        .expect("run rost");
    let stdout = String::from_utf8(out.stdout).expect("utf-8 output");
    let json = serde_json::from_str(stdout.trim_end()).expect("JSON output");
    (out.status.code().unwrap_or(-1), json)
}

fn validate(schema_file: &str, instance: &serde_json::Value) {
    let text =
        std::fs::read_to_string(manifest().join("schemas").join(schema_file)).expect("read schema");
    let schema: serde_json::Value = serde_json::from_str(&text).expect("schema is JSON");
    let validator = jsonschema::validator_for(&schema).expect("schema compiles");
    let errors: Vec<String> = validator
        .iter_errors(instance)
        .map(|e| format!("{} at {}", e, e.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{schema_file} violations: {errors:#?}");
}

fn changes(doc: &serde_json::Value) -> &Vec<serde_json::Value> {
    validate("envelope-1.schema.json", doc);
    validate("rost.changes-1.schema.json", doc);
    doc["result"]["items"].as_array().expect("items")
}

fn item<'a>(items: &'a [serde_json::Value], path: &str) -> &'a serde_json::Value {
    items
        .iter()
        .find(|i| i["path"] == path)
        .unwrap_or_else(|| panic!("no item for {path}: {items:#?}"))
}

const ORDERS: &str = "pub struct Order {\n    pub id: u32,\n}\n\nimpl Order {\n    pub fn total(&self) -> u32 {\n        self.id * 2\n    }\n\n    pub fn label(&self) -> String {\n        format!(\"order {}\", self.id)\n    }\n}\n";

/// A repository with one commit and every kind of working-tree change.
fn working_tree(tag: &str) -> Repo {
    let repo = Repo::new(tag);
    repo.write("src/orders.rs", ORDERS);
    repo.write(
        "src/report.rs",
        "use crate::orders::Order;\n\npub fn print(o: &Order) -> u32 {\n    o.total()\n}\n",
    );
    repo.write(
        "tests/orders.rs",
        "#[test]\nfn total_doubles() {\n    assert_eq!(demo::orders::Order { id: 2 }.total(), 4);\n}\n",
    );
    repo.write("docs/orders.md", "# Orders\n");
    repo.write("old_name.txt", "hello\n");
    repo.write("gone.rs", "pub fn gone() {}\n");
    repo.commit("Initial");

    repo.write(
        "src/orders.rs",
        &ORDERS.replace("self.id * 2", "self.id * 3"),
    );
    repo.git(&["mv", "old_name.txt", "new_name.txt"]);
    repo.git(&["rm", "-q", "gone.rs"]);
    repo.write("src/added.rs", "pub fn added() -> u32 {\n    1\n}\n");
    repo.git(&["add", "src/added.rs"]);
    repo.write("src/new.rs", "pub fn fresh() {}\n");
    repo.write(".env", "PLACEHOLDER=1\n");
    repo
}

#[test]
fn working_tree_changes() {
    let repo = working_tree("tree");
    let (code, doc) = repo.rost(&["changes"]);
    assert_eq!(code, 0, "{doc}");
    let items = changes(&doc);
    assert_eq!(doc["branch"]["head"], "main");
    assert_eq!(doc["scope"], "all");
    assert_eq!(doc["excluded"]["sensitive"], 1, "the .env file is hidden");
    let paths: Vec<&str> = items.iter().filter_map(|i| i["path"].as_str()).collect();
    assert_eq!(
        paths,
        [
            "gone.rs",
            "new_name.txt",
            "src/added.rs",
            "src/new.rs",
            "src/orders.rs"
        ]
    );

    let orders = item(items, "src/orders.rs");
    assert_eq!(orders["change"], "modified");
    assert_eq!(orders["unstaged"], true);
    assert_eq!(
        (orders["added"].as_u64(), orders["deleted"].as_u64()),
        (Some(1), Some(1))
    );
    assert_eq!(orders["symbols"][0]["name"], "total");
    assert_eq!(
        orders["symbols"].as_array().map(Vec::len),
        Some(1),
        "{orders}"
    );
    assert_eq!(orders["tests"], serde_json::json!(["tests/orders.rs"]));
    assert_eq!(
        orders["dependents"],
        serde_json::json!(["src/report.rs", "tests/orders.rs"])
    );

    let renamed = item(items, "new_name.txt");
    assert_eq!(renamed["change"], "renamed");
    assert_eq!(renamed["from"], "old_name.txt");
    assert_eq!(renamed["staged"], true);
    assert!(renamed.get("symbols").is_none());

    assert_eq!(item(items, "gone.rs")["change"], "deleted");
    let added = item(items, "src/added.rs");
    assert_eq!(
        (added["change"].as_str(), added["staged"].as_bool()),
        (Some("added"), Some(true))
    );
    assert_eq!(added["symbols"][0]["name"], "added");
    let fresh = item(items, "src/new.rs");
    assert_eq!(fresh["change"], "untracked");
    assert_eq!(fresh["symbols"][0]["name"], "fresh");
    assert!(fresh.get("added").is_none());
}

#[test]
fn staged_and_unstaged_scopes() {
    let repo = working_tree("scopes");
    let (_, staged) = repo.rost(&["changes", "--staged"]);
    let paths: Vec<&str> = changes(&staged)
        .iter()
        .filter_map(|i| i["path"].as_str())
        .collect();
    assert_eq!(paths, ["gone.rs", "new_name.txt", "src/added.rs"]);
    let (_, unstaged) = repo.rost(&["changes", "--unstaged"]);
    let paths: Vec<&str> = changes(&unstaged)
        .iter()
        .filter_map(|i| i["path"].as_str())
        .collect();
    assert_eq!(paths, ["src/new.rs", "src/orders.rs"]);
    // Staged and unstaged edits of one file: line counts follow the scope.
    repo.git(&["add", "src/orders.rs"]);
    repo.write(
        "src/orders.rs",
        &ORDERS
            .replace("self.id * 2", "self.id * 3")
            .replace("order {}", "Order {}"),
    );
    let (_, all) = repo.rost(&["changes"]);
    let orders = item(changes(&all), "src/orders.rs");
    assert_eq!(
        (orders["staged"].as_bool(), orders["unstaged"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(orders["added"], 2);
    let names: Vec<&str> = orders["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .filter_map(|s| s["name"].as_str())
        .collect();
    assert_eq!(names, ["total", "label"]);
    let (_, only_unstaged) = repo.rost(&["changes", "--unstaged"]);
    let orders = item(changes(&only_unstaged), "src/orders.rs");
    assert_eq!(orders["added"], 1);
    assert_eq!(orders["symbols"][0]["name"], "label");
}

#[test]
fn workspace_root_in_a_subdirectory() {
    let repo = working_tree("subdir");
    let (code, doc) = rost_in(&repo.path().join("src"), &["changes"]);
    assert_eq!(code, 0, "{doc}");
    let paths: Vec<&str> = changes(&doc)
        .iter()
        .filter_map(|i| i["path"].as_str())
        .collect();
    assert_eq!(paths, ["added.rs", "new.rs", "orders.rs"]);
    assert_eq!(
        item(changes(&doc), "orders.rs")["dependents"],
        serde_json::json!(["report.rs"])
    );
}

#[test]
fn recent_commits() {
    let repo = working_tree("log");
    repo.commit("Second: triple the total");
    let (code, doc) = repo.rost(&["changes", "--last", "5"]);
    assert_eq!(code, 0, "{doc}");
    let items = changes(&doc);
    assert_eq!(doc["commits"], 2);
    assert_eq!(items[0]["subject"], "Second: triple the total");
    assert_eq!(
        items[0]["paths"],
        serde_json::json!([
            "gone.rs",
            "new_name.txt",
            "old_name.txt",
            "src/added.rs",
            "src/new.rs",
            "src/orders.rs"
        ]),
        ".env is hidden from commit paths too"
    );
    assert_eq!(doc["excluded"]["sensitive"], 1);
    assert_eq!(items[0]["commit"].as_str().map(str::len), Some(12));
    assert_eq!(items[1]["subject"], "Initial");

    let (code, since) = repo.rost(&["changes", "--since", "HEAD~1"]);
    assert_eq!(code, 0);
    assert_eq!(changes(&since).len(), 1);
    let (code, bad) = repo.rost(&["changes", "--since", "no-such-rev"]);
    assert_eq!((code, bad["code"].as_str()), (2, Some("usage")), "{bad}");
    let (code, sub) = rost_in(&repo.path().join("src"), &["changes", "--last", "5"]);
    assert_eq!(code, 0);
    assert_eq!(
        changes(&sub)[0]["paths"],
        serde_json::json!(["added.rs", "new.rs", "orders.rs"])
    );
}

#[test]
fn conflicts_detached_head_and_unborn_branch() {
    let repo = Repo::new("conflict");
    repo.write("a.rs", "pub fn a() -> u32 {\n    1\n}\n");
    repo.commit("Base");
    repo.git(&["checkout", "-q", "-b", "other"]);
    repo.write("a.rs", "pub fn a() -> u32 {\n    2\n}\n");
    repo.commit("Other");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("a.rs", "pub fn a() -> u32 {\n    3\n}\n");
    repo.commit("Main");
    repo.git(&["merge", "-q", "other"]);
    let (code, doc) = repo.rost(&["changes"]);
    assert_eq!(code, 0, "{doc}");
    let a = item(changes(&doc), "a.rs");
    assert_eq!(a["change"], "conflicted");
    assert_eq!(doc["conflicted"], 1);

    repo.git(&["merge", "--abort"]);
    repo.git(&["checkout", "-q", "--detach"]);
    let (_, doc) = repo.rost(&["changes"]);
    changes(&doc);
    assert_eq!(doc["branch"]["detached"], true);
    assert!(doc["branch"].get("head").is_none());

    let unborn = Repo::new("unborn");
    unborn.write("first.rs", "pub fn first() {}\n");
    let (code, doc) = unborn.rost(&["changes"]);
    assert_eq!(code, 0, "{doc}");
    assert_eq!(doc["branch"]["initial"], true);
    assert_eq!(
        item(changes(&doc), "first.rs")["symbols"][0]["name"],
        "first"
    );
    let (code, log) = unborn.rost(&["changes", "--last", "3"]);
    assert_eq!(code, 0, "{log}");
    assert_eq!(log["commits"], 0);
}

#[test]
fn outside_a_repository_is_a_precondition_failure() {
    let dir = std::env::temp_dir().join(format!("rost-git-{}-none", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let (code, doc) = rost_in(&dir, &["changes"]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(code, 3, "{doc}");
    assert_eq!(doc["code"], "git_unavailable");
    validate("rost.error-1.schema.json", &doc);
    let message = doc["message"].as_str().expect("message");
    assert!(
        !message.contains(":\\") && !message.contains(":/"),
        "{message}"
    );
}

#[test]
fn usage_errors() {
    let repo = Repo::new("usage");
    for args in [
        &["changes", "--staged", "--unstaged"][..],
        &["changes", "--last", "2", "--since", "HEAD"],
        &["changes", "--last", "0"],
        &["changes", "--since", "a b"],
        &["changes", "--staged", "--last", "1"],
    ] {
        let (code, doc) = repo.rost(args);
        assert_eq!(
            (code, doc["code"].as_str()),
            (2, Some("usage")),
            "{args:?}: {doc}"
        );
    }
}

fn reasons(item: &serde_json::Value) -> Vec<&str> {
    item["reasons"]
        .as_array()
        .expect("reasons")
        .iter()
        .filter_map(|r| r[0].as_str())
        .collect()
}

#[test]
fn context_changed_seeds_rank_changed_definitions_first() {
    let repo = working_tree("context");
    let (code, doc) = repo.rost(&["context", "--changed"]);
    assert_eq!(code, 0, "{doc}");
    validate("envelope-1.schema.json", &doc);
    validate("rost.context-1.schema.json", &doc);
    assert_eq!(doc["rank_profile"], "fused-2");
    assert_eq!(
        doc["query"]["changed"], 4,
        "deleted and sensitive files are not seeds"
    );
    let items = doc["result"]["items"].as_array().expect("items");
    let total = items
        .iter()
        .position(|i| i["symbol"] == "total")
        .expect("changed method is a candidate");
    assert!(reasons(&items[total]).contains(&"git.changed"));
    if let Some(label) = items.iter().find(|i| i["symbol"] == "label") {
        assert!(!reasons(label).contains(&"git.changed"), "{label}");
        let at = items.iter().position(|i| i["symbol"] == "label");
        assert!(at > Some(total));
    }
    let test = items
        .iter()
        .find(|i| i["path"] == "tests/orders.rs" && i["kind"] == "file")
        .expect("the changed file's test is a candidate");
    assert!(reasons(test).contains(&"test.link"), "{test}");
    assert!(
        items
            .iter()
            .all(|i| i["path"] != "gone.rs" && i["path"] != "docs/orders.md"),
        "{items:#?}"
    );

    // Without --changed nothing about Git appears.
    let (_, plain) = repo.rost(&["context", "--query", "total"]);
    assert_eq!(plain["rank_profile"], "fused-1");
    assert!(plain["query"].get("changed").is_none());
}

#[test]
fn context_changed_outside_a_repository_warns() {
    let dir = std::env::temp_dir().join(format!("rost-git-{}-nogit", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join("lib.rs"), "pub fn total() {}\n").expect("write");
    let (code, doc) = rost_in(&dir, &["context", "--changed", "--query", "total"]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(code, 0, "{doc}");
    assert_eq!(doc["rank_profile"], "fused-1");
    assert_eq!(doc["query"]["changed"], 0);
    assert_eq!(doc["warnings"][0]["code"], "git_unavailable");
    assert_eq!(doc["result"]["items"][0]["symbol"], "total");
}

#[test]
fn docs_are_never_test_links() {
    let repo = working_tree("docs");
    repo.write("docs/orders.md", "# Orders, changed\n");
    let (_, doc) = repo.rost(&["changes"]);
    let docs = item(changes(&doc), "docs/orders.md");
    assert!(docs.get("tests").is_none(), "{docs}");

    // Only a doc changed: the test of the same name is not linked to it.
    let only_doc = Repo::new("onlydoc");
    only_doc.write("src/orders.rs", ORDERS);
    only_doc.write("tests/orders.rs", "#[test]\nfn t() {}\n");
    only_doc.write("docs/orders.md", "# Orders\n");
    only_doc.commit("Initial");
    only_doc.write("docs/orders.md", "# Orders, changed\n");
    let (_, ctx) = only_doc.rost(&["context", "--changed"]);
    let items = ctx["result"]["items"].as_array().expect("items");
    assert!(
        items
            .iter()
            .filter(|i| i["path"] == "tests/orders.rs")
            .all(|i| !reasons(i).contains(&"test.link")),
        "{items:#?}"
    );
}
