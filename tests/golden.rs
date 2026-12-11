//! Golden-output harness (FR-OUT-3, FR-OUT-7).
//!
//! Each case renders a document, compares it byte for byte with
//! `tests/golden/<name>.json` and validates it against its schema in `schemas/`.
//! To accept intended changes, run with `ROST_BLESS=1` and review the diff.
//! The `rost` version field is replaced by `<VERSION>` before comparison. The
//! stored `size.bytes` therefore describes the document before substitution,
//! not the golden file, and a version string of a different length (0.10.0)
//! still changes `size.bytes` and possibly which items fit: re-bless then.

use std::path::{Path, PathBuf};
use std::process::Command;

use rost::limits::{CommandKind, LimitRequest, Limits};
use rost::output::{Candidate, Document, Warning, render_error};
use serde::Serialize;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn check(name: &str, schema_file: &str, actual: &str) {
    let actual = actual.replace(
        &format!("\"rost\":\"{}\"", rost::VERSION),
        "\"rost\":\"<VERSION>\"",
    );
    let instance: serde_json::Value = serde_json::from_str(&actual).expect("golden output is JSON");
    validate(schema_file, &instance);

    let path = root().join("tests/golden").join(format!("{name}.json"));
    let actual = format!("{actual}\n");
    if std::env::var_os("ROST_BLESS").is_some() {
        std::fs::write(&path, &actual).expect("write golden file");
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| {
            panic!(
                "{}: {e}; run with ROST_BLESS=1 to create it",
                path.display()
            )
        })
        .replace("\r\n", "\n");
    assert_eq!(
        actual, expected,
        "golden mismatch for {name}; run with ROST_BLESS=1 to accept"
    );
}

fn validate(schema_file: &str, instance: &serde_json::Value) {
    let text =
        std::fs::read_to_string(root().join("schemas").join(schema_file)).expect("read schema");
    let schema: serde_json::Value = serde_json::from_str(&text).expect("schema is JSON");
    let validator = jsonschema::validator_for(&schema).expect("schema compiles");
    let errors: Vec<String> = validator
        .iter_errors(instance)
        .map(|e| format!("{} at {}", e, e.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{schema_file} violations: {errors:#?}");
}

#[derive(Serialize)]
struct Header {
    root: &'static str,
}

#[derive(Serialize)]
struct Item {
    path: String,
    line: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    excerpt: Option<String>,
}

fn candidates(n: u32) -> Vec<Candidate> {
    (1..=n)
        .map(|i| {
            let full = Item {
                path: format!("src/module_{i:02}.rs"),
                line: i * 10,
                excerpt: Some(format!(
                    "fn function_{i}() {{ /* {} */ }}",
                    "body ".repeat(20)
                )),
            };
            let reduced = Item {
                path: full.path.clone(),
                line: full.line,
                excerpt: None,
            };
            Candidate::new(&full, Some(&reduced)).expect("serialize")
        })
        .collect()
}

fn limits(max_bytes: Option<usize>, budget: Option<usize>) -> Limits {
    let req = LimitRequest {
        max_bytes,
        budget_tokens: budget,
        ..LimitRequest::default()
    };
    Limits::resolve(CommandKind::Context, &req, 1).expect("valid limits")
}

#[test]
fn envelope_small_result() {
    let doc = Document::new("rost.golden/1", Header { root: "." });
    let json = doc
        .render(candidates(2), &limits(None, None))
        .expect("render");
    check("envelope_small", "envelope-1.schema.json", &json);
}

#[test]
fn envelope_truncated_with_reductions() {
    let mut doc = Document::new("rost.golden/1", Header { root: "." });
    doc.warnings.push(Warning::new("git_unavailable"));
    doc.excluded.sensitive = 3;
    doc.excluded.binary = 40;
    let json = doc
        .render(candidates(25), &limits(Some(2048), None))
        .expect("render");
    assert!(json.len() <= 2048);
    check("envelope_truncated", "envelope-1.schema.json", &json);
}

#[test]
fn envelope_with_token_budget() {
    let doc = Document::new("rost.golden/1", Header { root: "." });
    let json = doc
        .render(candidates(3), &limits(None, Some(1000)))
        .expect("render");
    check("envelope_budget", "envelope-1.schema.json", &json);
}

#[test]
fn error_document() {
    let json = render_error(&rost::Error::PathOutsideRoot("../secrets".into()));
    check("error_path_outside_root", "rost.error-1.schema.json", &json);
}

#[test]
fn cli_usage_error_document() {
    let out = Command::new(env!("CARGO_BIN_EXE_rost"))
        .arg("--bogus")
        .output()
        .expect("run rost");
    let stdout = String::from_utf8(out.stdout).expect("utf-8");
    check(
        "cli_usage_error",
        "rost.error-1.schema.json",
        stdout.trim_end(),
    );
}

#[test]
fn every_schema_file_compiles() {
    for entry in std::fs::read_dir(root().join("schemas")).expect("schemas dir") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            let schema: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("JSON");
            jsonschema::validator_for(&schema)
                .unwrap_or_else(|e| panic!("{}: {e}", Path::new(&path).display()));
        }
    }
}

/// A small polyglot repository built in a temporary directory.
struct InspectFixture(std::path::PathBuf);

impl InspectFixture {
    fn new(name: &str) -> InspectFixture {
        let dir = std::env::temp_dir().join(format!("rost-golden-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files: &[(&str, &str)] = &[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n"),
            (
                "crates/core/Cargo.toml",
                "[package]\nname = \"demo-core\"\n[dependencies]\naxum = \"0.8\"\n[[bin]]\nname = \"demo\"\npath = \"src/main.rs\"\n",
            ),
            ("crates/core/src/main.rs", "fn main() {}\n"),
            ("crates/core/tests/smoke.rs", "#[test]\nfn smoke() {}\n"),
            (
                "web/package.json",
                r#"{"name":"web","dependencies":{"nuxt":"^4"},"scripts":{"dev":"nuxt dev","test":"vitest run"}}"#,
            ),
            ("web/nuxt.config.ts", "export default {}\n"),
            ("web/app.vue", "<template><div/></template>\n"),
            ("web/components/Card.spec.ts", "test('x', () => {})\n"),
            ("pnpm-workspace.yaml", "packages:\n  - 'web'\n"),
            (
                "svc/pyproject.toml",
                "[project]\nname = \"svc\"\ndependencies = [\"fastapi>=0.1\"]\n[project.scripts]\nsvc = \"svc.cli:main\"\n",
            ),
            ("svc/svc/__main__.py", "print('hi')\n"),
            ("svc/tests/test_api.py", "def test_x():\n    pass\n"),
            ("composer.json", "{ not json"),
            ("README.md", "# demo\n"),
            ("CLAUDE.md", "Use rost.\n"),
            (".github/workflows/ci.yml", "on: push\n"),
            (".env", "FAKE_SECRET=1\n"),
            ("node_modules/x/index.js", "x\n"),
        ];
        for (rel, content) in files {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, content).expect("write");
        }
        InspectFixture(dir)
    }

    fn run(&self, extra: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_rost"))
            .arg("inspect")
            .arg("--root")
            .arg(&self.0)
            .args(extra)
            .output()
            .expect("run rost")
    }
}

impl Drop for InspectFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn inspect_fixture_json() {
    let fx = InspectFixture::new("json");
    let out = fx.run(&["--format", "json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).expect("utf-8");
    let json = stdout.trim_end();
    assert!(
        !json.contains(&*fx.0.to_string_lossy()),
        "no absolute paths in output"
    );
    let instance: serde_json::Value = serde_json::from_str(json).expect("JSON");
    validate("rost.inspect-1.schema.json", &instance);
    check("inspect_fixture", "envelope-1.schema.json", json);
}

#[test]
fn inspect_fixture_text_and_pretty() {
    let fx = InspectFixture::new("text");
    let text = String::from_utf8(fx.run(&["--format", "text"]).stdout).expect("utf-8");
    let text = text.replace(&format!("\"rost\":\"{}\"", rost::VERSION), "");
    let path = root().join("tests/golden/inspect_fixture.txt");
    if std::env::var_os("ROST_BLESS").is_some() {
        std::fs::write(&path, &text).expect("write golden");
    } else {
        let expected = std::fs::read_to_string(&path)
            .expect("golden text")
            .replace("\r\n", "\n");
        assert_eq!(
            text, expected,
            "text golden mismatch; run with ROST_BLESS=1 to accept"
        );
    }

    let compact = String::from_utf8(fx.run(&["--format", "json"]).stdout).expect("utf-8");
    let pretty =
        String::from_utf8(fx.run(&["--format", "json", "--pretty"]).stdout).expect("utf-8");
    assert!(pretty.lines().count() > 10);
    let a: serde_json::Value = serde_json::from_str(&compact).expect("compact");
    let b: serde_json::Value = serde_json::from_str(&pretty).expect("pretty");
    assert_eq!(a, b);
}

#[test]
fn inspect_is_identical_across_thread_counts() {
    let fx = InspectFixture::new("threads");
    let one = fx.run(&["--threads", "1"]).stdout;
    let many = fx.run(&["--threads", "8"]).stdout;
    assert_eq!(one, many);
}

#[test]
fn inspect_strict_limits_and_bad_depth() {
    let fx = InspectFixture::new("strict");
    let out = fx.run(&["--max-bytes", "1024", "--strict-limits"]);
    assert_eq!(out.status.code(), Some(4));
    let err: serde_json::Value = serde_json::from_slice(&out.stdout).expect("error JSON");
    validate("rost.error-1.schema.json", &err);
    assert_eq!(err["code"], "limit_exceeded");

    let out = fx.run(&["--depth", "0"]);
    assert_eq!(out.status.code(), Some(2));

    let out = fx.run(&["--max-bytes", "1024"]);
    assert!(out.status.success());
    assert!(out.stdout.len() <= 1025, "1024 bytes plus newline");
}

#[test]
fn inspect_of_this_repository_matches_schemas() {
    let out = Command::new(env!("CARGO_BIN_EXE_rost"))
        .args(["inspect", "--format", "json", "--root"])
        .arg(root())
        .output()
        .expect("run rost");
    assert!(out.status.success());
    let instance: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    validate("envelope-1.schema.json", &instance);
    validate("rost.inspect-1.schema.json", &instance);
}

#[test]
fn inspect_redacts_secrets_from_manifests() {
    let fx = InspectFixture::new("redact");
    // Fake, well-formed token shapes; none is a real credential.
    let gh = format!("ghp_{}", "0123456789abcdefghijABCDEFGHIJ012345");
    let aws = format!("AKIA{}", "IOSFODNN7EXAMPLE");
    let manifest = format!(
        r#"{{"name":"leaky","scripts":{{"test":"GITHUB_TOKEN={gh} vitest","test:deploy":"curl https://ci:hunter2pass@example.com && AWS_KEY={aws} run"}}}}"#
    );
    std::fs::write(fx.0.join("web/package.json"), manifest).expect("write manifest");

    let out = fx.run(&["--format", "json"]);
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).expect("utf-8");
    for secret in [gh.as_str(), aws.as_str(), "hunter2pass"] {
        assert!(!stdout.contains(secret), "secret leaked: {secret}");
    }
    assert!(stdout.contains("«redacted:github_token»"));
    assert!(stdout.contains("https://ci:«redacted:url_password»@example.com"));
    let doc: serde_json::Value = serde_json::from_str(stdout.trim_end()).expect("JSON");
    assert_eq!(doc["redacted"], 3);
    validate("envelope-1.schema.json", &doc);
    validate("rost.inspect-1.schema.json", &doc);

    let text = String::from_utf8(fx.run(&["--format", "text"]).stdout).expect("utf-8");
    assert!(!text.contains(gh.as_str()));
}

/// Source files of every supported grammar plus the cases that must not parse.
struct SymbolsFixture(std::path::PathBuf);

impl SymbolsFixture {
    fn new(name: &str) -> SymbolsFixture {
        let dir = std::env::temp_dir().join(format!("rost-symbols-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files: &[(&str, &[u8])] = &[
            (
                "src/lib.rs",
                b"pub mod util {\n    pub fn helper() {}\n}\n\npub struct Store<T> { items: Vec<T> }\n\nimpl<T> Store<T> {\n    pub fn new() -> Self { Store { items: Vec::new() } }\n    pub fn len(&self) -> usize { self.items.len() }\n}\n\npub trait Save { fn save(&self); }\n",
            ),
            (
                "web/api.ts",
                b"export interface User { id: string }\nexport type Id = string;\nexport async function load(id: Id): Promise<User> {\n  return { id };\n}\nexport const save = (u: User) => u;\nexport class Client {\n  get(path: string) { return path; }\n}\n",
            ),
            ("web/App.tsx", b"export function App() {\n  return <div />;\n}\n"),
            ("web/page.jsx", b"export default function Page() {\n  return <main />;\n}\n"),
            ("src/crlf.rs", b"fn a() {}\r\n\r\nfn b() {\r\n}\r\n"),
            ("web/broken.ts", b"export function ok() {}\nfunction broken( {\n"),
            ("tool.go", b"package main\n\nfunc run() {}\n"),
            ("tool.py", b"def run():\n    pass\n"),
            ("web/App.vue", b"<template><p>{{ a }}</p></template>\n<script setup>\nconst a = 1\n</script>\n"),
            ("src/blob.rs", b"fn x() {}\0\0\0"),
            ("src/big.rs", &[b'/'; 4096]),
            ("generated/out.rs", b"pub fn generated() {}\n"),
            (".gitignore", b"generated/\n"),
        ];
        for (rel, content) in files {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, content).expect("write");
        }
        SymbolsFixture(dir)
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_rost"))
            .args(["symbols", "--format", "json", "--root"])
            .arg(&self.0)
            .args(args)
            .output()
            .expect("run rost")
    }

    fn json(&self, args: &[&str]) -> serde_json::Value {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
        validate("envelope-1.schema.json", &value);
        validate("rost.symbols-1.schema.json", &value);
        value
    }
}

impl Drop for SymbolsFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn outline(doc: &serde_json::Value) -> Vec<String> {
    doc["result"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|i| {
            format!(
                "{} {} {}-{}",
                i["kind"].as_str().unwrap_or("?"),
                i["name"].as_str().unwrap_or("?"),
                i["line"],
                i["end_line"]
            )
        })
        .collect()
}

#[test]
fn symbols_rust_file_golden() {
    let fx = SymbolsFixture::new("golden");
    let out = fx.run(&["--file", "src/lib.rs"]);
    assert!(out.status.success());
    let json = String::from_utf8(out.stdout).expect("utf-8");
    check(
        "symbols_rust_file",
        "rost.symbols-1.schema.json",
        json.trim_end(),
    );
}

#[test]
fn symbols_every_grammar() {
    let fx = SymbolsFixture::new("grammars");
    let ts = fx.json(&["--file", "web/api.ts"]);
    assert_eq!(ts["language"], "typescript");
    assert_eq!(
        outline(&ts),
        [
            "interface User 1-1",
            "type Id 2-2",
            "function load 3-5",
            "function save 6-6",
            "class Client 7-9",
            "method get 8-8"
        ]
    );
    let tsx = fx.json(&["--file", "web/App.tsx"]);
    assert_eq!(
        (tsx["language"].as_str(), outline(&tsx)),
        (Some("tsx"), vec!["function App 1-3".to_string()])
    );
    let jsx = fx.json(&["--file", "web/page.jsx"]);
    assert_eq!(
        (jsx["language"].as_str(), outline(&jsx)),
        (Some("javascript"), vec!["function Page 1-3".to_string()])
    );
    let py = fx.json(&["--file", "tool.py"]);
    assert_eq!(
        (py["language"].as_str(), outline(&py)),
        (Some("python"), vec!["function run 1-2".to_string()])
    );
    let vue = fx.json(&["--file", "web/App.vue"]);
    assert_eq!(
        (vue["language"].as_str(), outline(&vue)),
        (Some("vue"), vec!["constant a 3-3".to_string()])
    );
    let crlf = fx.json(&["--file", "src/crlf.rs"]);
    assert_eq!(outline(&crlf), ["function a 1-1", "function b 3-4"]);
    // Backslashes are accepted on the command line; output uses `/`.
    if cfg!(windows) {
        assert_eq!(fx.json(&["--file", "src\\crlf.rs"])["file"], "src/crlf.rs");
    }
}

#[test]
fn symbols_degrade_gracefully() {
    let fx = SymbolsFixture::new("degrade");
    let broken = fx.json(&["--file", "web/broken.ts"]);
    assert_eq!(broken["parsed"], true);
    assert_eq!(broken["syntax_errors"], true);
    assert!(outline(&broken).contains(&"function ok 1-1".to_string()));

    for (file, reason) in [
        ("tool.go", "unsupported_language"),
        ("src/blob.rs", "binary"),
    ] {
        let doc = fx.json(&["--file", file]);
        assert_eq!(
            (doc["parsed"].as_bool(), doc["reason"].as_str()),
            (Some(false), Some(reason)),
            "{file}"
        );
        assert_eq!(doc["result"]["items"].as_array().map(Vec::len), Some(0));
    }
    let big = fx.json(&["--file", "src/big.rs", "--max-file-bytes", "1024"]);
    assert_eq!(big["reason"], "too_large");

    // An explicitly named file is outlined even when .gitignore excludes it.
    let ignored = fx.json(&["--file", "generated/out.rs"]);
    assert_eq!(outline(&ignored), ["function generated 1-1"]);
}

#[test]
fn symbols_filters_and_errors() {
    let fx = SymbolsFixture::new("errors");
    let methods = fx.json(&["--file", "src/lib.rs", "--kind", "method"]);
    assert_eq!(methods["kind"], "method");
    assert_eq!(
        outline(&methods),
        ["method new 8-8", "method len 9-9", "method save 12-12"]
    );

    let bad_kind = fx.run(&["--file", "src/lib.rs", "--kind", "widget"]);
    assert_eq!(bad_kind.status.code(), Some(2));
    for (file, code) in [
        (".env", "sensitive_path"),
        ("../outside.rs", "path_outside_root"),
        ("src/missing.rs", "not_found"),
    ] {
        std::fs::write(fx.0.join(".env"), "FAKE=1\n").expect("write");
        let out = fx.run(&["--file", file]);
        assert_eq!(out.status.code(), Some(2), "{file}");
        let err: serde_json::Value = serde_json::from_slice(&out.stdout).expect("error JSON");
        validate("rost.error-1.schema.json", &err);
        assert_eq!(err["code"], code, "{file}");
    }
    let missing_arg = fx.run(&[]);
    assert_eq!(missing_arg.status.code(), Some(2));
}

#[test]
fn symbols_budget_drops_signatures_then_items() {
    let fx = SymbolsFixture::new("budget");
    let mut src = String::new();
    for i in 0..150 {
        src.push_str(&format!(
            "pub fn function_number_{i}(a: u32, b: u32) -> u32 {{ a + b }}\n"
        ));
    }
    std::fs::write(fx.0.join("src/many.rs"), src).expect("write");
    let full = fx.json(&["--file", "src/many.rs", "--max-results", "150"]);
    assert_eq!(full["result"]["items"].as_array().map(Vec::len), Some(150));
    let small = fx.json(&[
        "--file",
        "src/many.rs",
        "--max-results",
        "300",
        "--max-bytes",
        "4096",
    ]);
    assert_eq!(small["truncated"], true);
    assert!(small["size"]["bytes"].as_u64().is_some_and(|b| b <= 4096));
    let items = small["result"]["items"].as_array().expect("items");
    assert!(
        items.iter().any(|i| i.get("signature").is_none()),
        "reduced forms drop the signature"
    );
    let strict = fx.run(&[
        "--file",
        "src/many.rs",
        "--max-bytes",
        "2048",
        "--strict-limits",
    ]);
    assert_eq!(strict.status.code(), Some(4));
}

/// A small polyglot workspace for `symbols --name save`.
fn name_fixture(tag: &str) -> SymbolsFixture {
    let fx = SymbolsFixture::new(tag);
    // The outline fixture's `trait Save { fn save }` would add a definition.
    std::fs::remove_file(fx.0.join("src/lib.rs")).expect("remove lib.rs");
    let token = format!("ghp_{}", "0123456789abcdefghijABCDEFGHIJ012345");
    let files: Vec<(&str, String)> = vec![
        (
            "src/store.rs",
            format!(
                "pub fn save(x: u32) -> u32 {{\n    let key = \"{token}\";\n    x\n}}\n\npub fn save_all() {{\n    save(1);\n}}\n"
            ),
        ),
        (
            "src/main.rs",
            "mod store;\n// save() in a comment is not a use\nfn main() {\n    let s = \"save\";\n    store::save(2);\n    store::save_all();\n}\n"
                .into(),
        ),
        (
            "web/api.ts",
            "import { save } from './s';\nexport function run(): void {\n  save();\n}\nexport const saveAll = () => save();\n".into(),
        ),
        (
            "web/Button.tsx",
            "export function SaveButton() {\n  return <button onClick={() => save()} />;\n}\n".into(),
        ),
        ("web/page.jsx", "export default function Page() {\n  save();\n  return <SaveButton />;\n}\n".into()),
        ("tool.py", "def run():\n    save()\n".into()),
        ("tool.go", "package main\n\nfunc run() { save() }\n".into()),
        ("generated/out.rs", "pub fn save() {}\n".into()),
        (".env", "save=1\n".into()),
    ];
    for (rel, content) in files {
        let path = fx.0.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, content).expect("write");
    }
    fx
}

fn located(doc: &serde_json::Value) -> Vec<String> {
    doc["result"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|i| {
            format!(
                "{} {} {} {}:{}",
                i["role"].as_str().unwrap_or("?"),
                i["kind"].as_str().unwrap_or("?"),
                i["name"].as_str().unwrap_or("?"),
                i["path"].as_str().unwrap_or("?"),
                i["line"]
            )
        })
        .collect()
}

#[test]
fn symbols_name_golden() {
    let fx = name_fixture("name-golden");
    let out = fx.run(&["--name", "save"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json = String::from_utf8(out.stdout).expect("utf-8");
    check(
        "symbols_name_save",
        "rost.symbols-1.schema.json",
        json.trim_end(),
    );
}

#[test]
fn symbols_name_exact_prefix_and_text_matches() {
    let fx = name_fixture("name-exact");
    let doc = fx.json(&["--name", "save"]);
    assert_eq!(doc["resolution"], "name");
    assert_eq!(
        located(&doc),
        [
            "definition function save src/store.rs:1",
            "reference call save src/main.rs:5",
            "reference call save src/store.rs:7",
            "reference call save tool.py:2",
            "reference call save web/Button.tsx:2",
            "reference import save web/api.ts:1",
            "reference call save web/api.ts:3",
            "reference call save web/api.ts:5",
            "reference call save web/page.jsx:2",
        ]
    );
    // Go is not parsed, so its match is listed for a text search; the
    // gitignored file and the sensitive file are never searched.
    assert_eq!(doc["unparsed"][0]["path"], "tool.go");
    assert_eq!(doc["unparsed"][0]["language"], "go");
    let text = doc.to_string();
    assert!(!text.contains("generated/"));
    assert!(!text.contains(".env"));
    assert_eq!(doc["excluded"]["sensitive"], 1);

    let prefix = fx.json(&["--name", "save", "--prefix"]);
    let defs: Vec<String> = located(&prefix)
        .into_iter()
        .filter(|l| l.starts_with("definition"))
        .collect();
    assert_eq!(
        defs,
        [
            "definition function save src/store.rs:1",
            "definition function save_all src/store.rs:6",
            "definition function saveAll web/api.ts:5",
        ]
    );
    let functions_only = fx.json(&["--name", "SaveButton", "--kind", "class"]);
    assert_eq!(functions_only["definitions"], 0);
    assert_eq!(
        functions_only["references"], 1,
        "--kind does not filter references"
    );
}

#[test]
fn symbols_name_include_source_is_redacted() {
    let fx = name_fixture("name-source");
    let doc = fx.json(&["--name", "save", "--include-source"]);
    let items = doc["result"]["items"].as_array().expect("items");
    let def = &items[0];
    assert_eq!(def["role"], "definition");
    assert_eq!(
        def["source"],
        "pub fn save(x: u32) -> u32 {\n    let key = \"«redacted:github_token»\";\n    x\n}"
    );
    assert!(doc["redacted"].as_u64().is_some_and(|n| n >= 1));
    assert!(!doc.to_string().contains("ghp_0123"));
    let call = items
        .iter()
        .find(|i| i["path"] == "src/main.rs")
        .expect("main.rs use");
    assert_eq!(call["source"], "store::save(2);");
}

#[test]
fn symbols_name_is_identical_across_thread_counts() {
    let fx = name_fixture("name-threads");
    let one = fx
        .run(&["--name", "save", "--prefix", "--threads", "1"])
        .stdout;
    let many = fx
        .run(&["--name", "save", "--prefix", "--threads", "8"])
        .stdout;
    assert_eq!(one, many);
}

#[test]
fn symbols_name_budget_keeps_definitions_first() {
    let fx = name_fixture("name-budget");
    let mut src = String::new();
    for i in 0..200 {
        src.push_str(&format!("fn caller_{i}() {{ save({i}); }}\n"));
    }
    std::fs::write(fx.0.join("src/callers.rs"), src).expect("write");
    let doc = fx.json(&["--name", "save", "--max-results", "50"]);
    assert_eq!(doc["truncated"], true);
    let roles: Vec<String> = located(&doc);
    assert!(roles[0].starts_with("definition"));
    assert!(roles.iter().skip(1).all(|r| r.starts_with("reference")));
    assert_eq!(doc["references"], 208);
}

#[test]
fn symbols_usage_errors() {
    let fx = name_fixture("name-usage");
    for args in [
        &["--name", "save", "--file", "src/store.rs"][..],
        &["--file", "src/store.rs", "--prefix"],
        &["--name", ""],
        &["--name", "s", "--prefix"],
        &[],
    ] {
        let out = fx.run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err: serde_json::Value = serde_json::from_slice(&out.stdout).expect("error JSON");
        assert_eq!(err["code"], "usage", "{args:?}");
    }
}

#[test]
fn jsonl_lines_match_json_items() {
    let fx = name_fixture("jsonl");
    for args in [&["--name", "save"][..], &["--file", "src/store.rs"]] {
        let json = fx.json(args);
        let mut full = vec!["--format", "jsonl"];
        full.extend_from_slice(args);
        let out = Command::new(env!("CARGO_BIN_EXE_rost"))
            .arg("symbols")
            .arg("--root")
            .arg(&fx.0)
            .args(&full)
            .output()
            .expect("run rost");
        let text = String::from_utf8(out.stdout).expect("utf-8");
        let mut lines = text.lines();
        let head: serde_json::Value =
            serde_json::from_str(lines.next().expect("head")).expect("head JSON");
        assert_eq!(head["schema"], "rost.symbols/1");
        assert!(head.get("result").is_none());
        assert_eq!(head["size"], json["size"]);
        let items: Vec<serde_json::Value> = lines
            .map(|l| serde_json::from_str(l).expect("item JSON"))
            .collect();
        assert_eq!(serde_json::Value::Array(items), json["result"]["items"]);
    }
    let err = fx.run(&["--format", "jsonl", "--file", "missing.rs"]);
    assert_eq!(err.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&err.stdout)
            .trim_end()
            .lines()
            .count(),
        1
    );
}

#[test]
fn symbols_file_include_source() {
    let fx = SymbolsFixture::new("file-source");
    let doc = fx.json(&[
        "--file",
        "src/lib.rs",
        "--kind",
        "method",
        "--include-source",
    ]);
    let items = doc["result"]["items"].as_array().expect("items");
    assert_eq!(
        items[0]["source"],
        "    pub fn new() -> Self { Store { items: Vec::new() } }"
    );
    assert_eq!(items[0]["name"], "new");
}

#[test]
fn inspect_jsonl_lines_match_json_items() {
    let fx = InspectFixture::new("jsonl");
    let json: serde_json::Value =
        serde_json::from_slice(&fx.run(&["--format", "json"]).stdout).expect("JSON");
    let text = String::from_utf8(fx.run(&["--format", "jsonl"]).stdout).expect("utf-8");
    let mut lines = text.lines();
    let head: serde_json::Value = serde_json::from_str(lines.next().expect("head")).expect("head");
    assert_eq!(head["schema"], "rost.inspect/1");
    assert_eq!(head["warnings"], json["warnings"]);
    let items: Vec<serde_json::Value> = lines
        .map(|l| serde_json::from_str(l).expect("item"))
        .collect();
    assert_eq!(serde_json::Value::Array(items), json["result"]["items"]);
}

// ---- rost context (M7) ----

struct ContextFixture(std::path::PathBuf);

impl ContextFixture {
    fn new(tag: &str) -> ContextFixture {
        let dir = std::env::temp_dir().join(format!("rost-context-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let token = format!("ghp_{}", "0123456789abcdefghijABCDEFGHIJ012345");
        let files: Vec<(&str, String)> = vec![
            (
                "src/orders/save.rs",
                "use crate::orders::model::WorkOrder;\n\n/// Persist a work order after validation.\npub fn save_work_order(order: &WorkOrder) -> bool {\n    if !validate(order) {\n        return false;\n    }\n    log(\"saved\");\n    true\n}\n".into(),
            ),
            (
                "src/orders/model.rs",
                "pub struct WorkOrder {\n    pub id: u32,\n}\n\nimpl WorkOrder {\n    pub fn new(id: u32) -> WorkOrder {\n        log(\"new\");\n        WorkOrder { id }\n    }\n}\n".into(),
            ),
            (
                "src/orders/validate.rs",
                "pub fn validate(order: &WorkOrder) -> bool {\n    log(\"validate\");\n    order.id > 0\n}\n".into(),
            ),
            (
                "src/billing/invoice.rs",
                "pub fn invoice(order: &WorkOrder) -> u32 {\n    log(\"invoice\");\n    if save_work_order(order) { order.id } else { 0 }\n}\n".into(),
            ),
            (
                "src/util/log.rs",
                "pub fn log(message: &str) {\n    let _ = message;\n}\n".into(),
            ),
            (
                "src/unrelated.rs",
                "pub fn parse_color(text: &str) -> u32 {\n    log(text);\n    0\n}\n".into(),
            ),
            (
                "tests/save.rs",
                "#[test]\nfn saves_an_order() {\n    assert!(save_work_order(&WorkOrder::new(1)));\n}\n".into(),
            ),
            (
                "web/saveConfig.ts",
                format!("export function saveConfig(): string {{\n  const token = \"{token}\";\n  return token;\n}}\n"),
            ),
            ("scripts/save_orders.py", "def save_orders():\n    pass\n".into()),
            ("docs/orders.md", "# Work orders\n".into()),
            (".env", "SAVE_WORK_ORDER=1\n".into()),
        ];
        for (rel, content) in files {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, content).expect("write");
        }
        ContextFixture(dir)
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_rost"))
            .args(["context", "--format", "json", "--root"])
            .arg(&self.0)
            .args(args)
            .output()
            .expect("run rost")
    }

    fn json(&self, args: &[&str]) -> serde_json::Value {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
        validate("envelope-1.schema.json", &value);
        validate("rost.context-1.schema.json", &value);
        value
    }
}

impl Drop for ContextFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `path` or `path#symbol` of each item, in rank order.
fn ranked(doc: &serde_json::Value) -> Vec<String> {
    doc["result"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|i| match i["symbol"].as_str() {
            Some(s) => format!("{}#{s}", i["path"].as_str().expect("path")),
            None => i["path"].as_str().expect("path").to_string(),
        })
        .collect()
}

fn reasons(doc: &serde_json::Value, id: &str) -> Vec<String> {
    let items = doc["result"]["items"].as_array().expect("items");
    let pos = ranked(doc).iter().position(|r| r == id);
    let item = &items[pos.unwrap_or_else(|| panic!("{id} not in {:?}", ranked(doc)))];
    item["reasons"]
        .as_array()
        .expect("reasons")
        .iter()
        .map(|r| r[0].as_str().expect("signal").to_string())
        .collect()
}

#[test]
fn context_golden() {
    let fx = ContextFixture::new("golden");
    let out = fx.run(&["--query", "save work order"]);
    assert!(out.status.success());
    check(
        "context_save_work_order",
        "rost.context-1.schema.json",
        &String::from_utf8(out.stdout).expect("utf-8"),
    );
}

#[test]
fn context_ranks_by_explained_signals() {
    let fx = ContextFixture::new("signals");
    let doc = fx.json(&["--query", "Where is the work order saved?"]);
    assert_eq!(
        doc["query"]["terms"],
        serde_json::json!(["work", "order", "sav"])
    );
    assert_eq!(doc["rank_profile"], "fused-1");
    let order = ranked(&doc);
    assert!(
        order[..3].contains(&"src/orders/save.rs#save_work_order".to_string()),
        "{order:?}"
    );
    // Test linked by file name, unparsed file found by path, nothing sensitive.
    assert!(reasons(&doc, "tests/save.rs").contains(&"test.link".to_string()));
    assert!(
        order.contains(&"scripts/save_orders.py".to_string()),
        "{order:?}"
    );
    assert!(!doc.to_string().contains(".env"));
    assert_eq!(doc["excluded"]["sensitive"], 1);
    // The hub everyone calls carries no lexical signal and trails the matches.
    let log = order.iter().position(|r| r == "src/util/log.rs#log");
    let validate = order
        .iter()
        .position(|r| r == "src/orders/validate.rs#validate");
    assert!(log.is_none_or(|l| l > 3), "{order:?}");
    assert!(validate.is_some(), "graph neighbour missing: {order:?}");
    assert!(reasons(&doc, "src/orders/validate.rs#validate").contains(&"graph.rank".to_string()));
    assert!(
        !order.contains(&"src/unrelated.rs#parse_color".to_string()),
        "{order:?}"
    );
    // Every reason is a [signal, value, weight] triple and the score is their sum.
    for item in doc["result"]["items"].as_array().expect("items") {
        let sum: f64 = item["reasons"]
            .as_array()
            .expect("reasons")
            .iter()
            .map(|r| r[1].as_f64().expect("v") * r[2].as_f64().expect("w"))
            .sum();
        let score = item["score"].as_f64().expect("score");
        assert!(score.is_finite() && (score - sum).abs() < 0.002, "{item}");
    }
}

#[test]
fn context_symbol_and_path_seeds() {
    let fx = ContextFixture::new("seeds");
    let doc = fx.json(&["--symbol", "validate"]);
    assert_eq!(ranked(&doc)[0], "src/orders/validate.rs#validate");
    assert_eq!(doc["query"]["terms"], serde_json::json!([]));
    let doc = fx.json(&["--path", "src/billing/**"]);
    assert_eq!(ranked(&doc)[0], "src/billing/invoice.rs");
    assert_eq!(doc["query"]["paths"], serde_json::json!(["src/billing/**"]));
}

#[test]
fn context_excerpts_are_redacted_and_shrink_under_budget() {
    let fx = ContextFixture::new("excerpts");
    let doc = fx.json(&["--query", "save config token"]);
    let text = doc.to_string();
    assert!(!text.contains("ghp_0123"), "secret leaked");
    assert!(doc["redacted"].as_u64().expect("redacted") >= 1);
    let full = fx.json(&["--query", "save work order"]);
    let top = full["result"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["symbol"] == "save_work_order")
        .expect("definition");
    assert!(
        top["excerpt"]
            .as_str()
            .expect("excerpt")
            .contains("validate(order)")
    );
    // Small budget: a prefix of the ranking; once an excerpt is dropped, none follow.
    let small = fx.json(&["--query", "save work order", "--max-bytes", "1400"]);
    let items = small["result"]["items"].as_array().expect("items");
    assert!(small["truncated"] == true);
    assert_eq!(ranked(&small), ranked(&full)[..items.len()].to_vec());
    let first_without = items
        .iter()
        .position(|i| i["symbol"].is_string() && i["excerpt"].is_null());
    if let Some(p) = first_without {
        assert!(items[p..].iter().all(|i| i["excerpt"].is_null()));
    }
}

#[test]
fn context_explain_adds_raw_values_and_rejected() {
    let fx = ContextFixture::new("explain");
    let doc = fx.json(&[
        "--query",
        "save work order",
        "--explain",
        "--max-results",
        "3",
    ]);
    let items = doc["result"]["items"].as_array().expect("items");
    assert_eq!(items.len(), 3);
    assert!(items.iter().all(|i| i["raw"].is_object()));
    let rejected = doc["rejected"].as_array().expect("rejected");
    assert!(!rejected.is_empty() && rejected.len() <= 5);
    let last = items[2]["score"].as_f64().expect("score");
    assert!(
        rejected
            .iter()
            .all(|r| r["score"].as_f64().expect("score") <= last)
    );
    let plain = fx.json(&["--query", "save work order", "--max-results", "3"]);
    assert!(plain.get("rejected").is_none());
    assert_eq!(ranked(&plain), ranked(&doc));
}

#[test]
fn context_is_identical_across_thread_counts_and_profiles_differ() {
    let fx = ContextFixture::new("threads");
    let one = fx
        .run(&["--query", "save work order", "--threads", "1"])
        .stdout;
    let eight = fx
        .run(&["--query", "save work order", "--threads", "8"])
        .stdout;
    assert_eq!(one, eight);
    let lexical = fx.json(&["--query", "save work order", "--rank", "lexical"]);
    assert_eq!(lexical["rank_profile"], "lexical-1");
    let graph = fx.json(&["--query", "save work order", "--rank", "graph"]);
    assert_eq!(graph["rank_profile"], "graph-1");
    for item in graph["result"]["items"].as_array().expect("items") {
        assert_eq!(item["reasons"][0][0], "graph.rank");
    }
}

#[test]
fn context_usage_errors() {
    let fx = ContextFixture::new("errors");
    for args in [
        &[][..],
        &["--query", "the of and"],
        &["--query", "   "],
        &["--path", "src/[oops"],
        &["--query", "save", "--rank", "magic"],
    ] {
        let out = fx.run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
        validate("rost.error-1.schema.json", &err);
        assert_eq!(err["code"], "usage", "{args:?}");
    }
    // Stop-words alone are fine when another seed is given.
    fx.json(&["--query", "the", "--symbol", "log"]);
}
