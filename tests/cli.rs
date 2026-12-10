//! Black-box tests of the `rost` binary.

use std::process::Command;

fn rost() -> Command {
    Command::new(env!("CARGO_BIN_EXE_rost"))
}

fn stdout_json(out: &std::process::Output) -> serde_json::Value {
    let text = String::from_utf8(out.stdout.clone()).expect("utf-8 stdout");
    assert_eq!(
        text.lines().count(),
        1,
        "one JSON line expected, got: {text}"
    );
    serde_json::from_str(&text).expect("stdout is JSON")
}

#[test]
fn version_flag_prints_name_and_version() {
    let out = rost().arg("--version").output().expect("run rost");
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).expect("utf-8 output");
    assert_eq!(stdout.trim(), format!("rost {}", rost::VERSION));
}

#[test]
fn no_arguments_prints_help_and_a_usage_error() {
    let out = rost().output().expect("run rost");
    assert_eq!(
        out.status.code(),
        Some(2),
        "usage errors exit with code 2 (FR-OUT-6)"
    );
    let stderr = String::from_utf8(out.stderr.clone()).expect("utf-8 output");
    assert!(
        stderr.contains("Usage: rost"),
        "help text expected, got: {stderr}"
    );
    let doc = stdout_json(&out);
    assert_eq!(doc["schema"], "rost.error/1");
    assert_eq!(doc["code"], "usage");
}

#[test]
fn unknown_argument_is_a_json_usage_error() {
    let out = rost()
        .arg("--definitely-not-a-flag")
        .output()
        .expect("run rost");
    assert_eq!(out.status.code(), Some(2));
    let doc = stdout_json(&out);
    assert_eq!(doc["code"], "usage");
    assert!(!String::from_utf8_lossy(&out.stderr).is_empty());
}
