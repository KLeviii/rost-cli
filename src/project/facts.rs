//! Fact types and file-name tables for `rost inspect`.

use serde::Serialize;

use crate::workspace::RelPath;

/// One fact about the project. Serialized with a `kind` tag (schema `rost.inspect/1`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fact {
    Ecosystem {
        name: &'static str,
        manifest: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        package: Option<String>,
    },
    /// A workspace or monorepo member pattern as declared (not expanded).
    Member {
        ecosystem: &'static str,
        manifest: String,
        pattern: String,
    },
    Framework {
        name: &'static str,
        evidence: Vec<String>,
    },
    Entry {
        #[serde(rename = "type")]
        entry_type: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// Root-relative file path, when the entry point is a file.
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        /// Non-path target as declared, such as a Python `module:function`.
        #[serde(skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        manifest: Option<String>,
    },
    Tests {
        #[serde(skip_serializing_if = "Vec::is_empty")]
        dirs: Vec<String>,
        #[serde(skip_serializing_if = "is_zero")]
        dirs_total: usize,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        patterns: Vec<TestPattern>,
        /// Declared in manifests; never executed.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        commands: Vec<TestCommand>,
    },
    Language {
        name: &'static str,
        files: usize,
        bytes: u64,
    },
    Doc {
        role: &'static str,
        path: String,
        bytes: u64,
    },
    Dir {
        path: String,
        files: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct TestPattern {
    pub glob: &'static str,
    pub files: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct TestCommand {
    pub manifest: String,
    pub name: String,
    pub command: String,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Language by file extension (FR-IN-6). Counts files and bytes, not lines.
pub(crate) fn language_of(file_name: &str) -> Option<&'static str> {
    let ext = file_name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "rs" => "rust",
        "ts" | "mts" | "cts" | "tsx" => "typescript",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "vue" => "vue",
        "svelte" => "svelte",
        "py" | "pyi" => "python",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "scala" => "scala",
        "php" => "php",
        "go" => "go",
        "rb" => "ruby",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "c++",
        "cs" => "c#",
        "swift" => "swift",
        "dart" => "dart",
        "lua" => "lua",
        "ex" | "exs" => "elixir",
        "sh" | "bash" | "zsh" => "shell",
        "ps1" | "psm1" => "powershell",
        "html" | "htm" => "html",
        "css" | "scss" | "sass" | "less" => "css",
        "md" | "markdown" | "mdx" => "markdown",
        "json" | "jsonc" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "xml" => "xml",
        "sql" => "sql",
        _ => return None,
    })
}

/// Test file pattern a file matches (FR-IN-5).
pub(crate) fn test_pattern(file_name: &str, parts: &[&str]) -> Option<&'static str> {
    let lower = file_name.to_ascii_lowercase();
    let (stem, ext) = lower.rsplit_once('.')?;
    let js = matches!(
        ext,
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" | "vue"
    );
    if js && stem.ends_with(".test") {
        return Some("*.test.*");
    }
    if js && stem.ends_with(".spec") {
        return Some("*.spec.*");
    }
    if ext == "py" && stem.starts_with("test_") {
        return Some("test_*.py");
    }
    if ext == "py" && stem.ends_with("_test") {
        return Some("*_test.py");
    }
    if ext == "rs" && parts.len() >= 2 && parts[parts.len() - 2] == "tests" {
        return Some("tests/*.rs");
    }
    if (ext == "java" || ext == "kt") && (stem.ends_with("test") || stem.ends_with("tests")) {
        return Some("*Test.java|kt");
    }
    if ext == "php" && stem.ends_with("test") {
        return Some("*Test.php");
    }
    None
}

/// Role of an important document or configuration file (FR-IN-7). Most roles
/// count only at the root; agent instruction files and CI configs count anywhere.
pub(crate) fn doc_role(rel: &RelPath) -> Option<&'static str> {
    let name = rel.file_name();
    let lower = name.to_ascii_lowercase();
    let depth = rel.components().count();
    if lower == "claude.md" || lower == "agents.md" {
        return Some("agent");
    }
    let path = rel.as_str();
    if (path.starts_with(".github/workflows/")
        && (lower.ends_with(".yml") || lower.ends_with(".yaml")))
        || path == ".gitlab-ci.yml"
        || path == "azure-pipelines.yml"
        || path == ".circleci/config.yml"
        || path == "Jenkinsfile"
    {
        return Some("ci");
    }
    if depth != 1 {
        return None;
    }
    let stem = lower.split('.').next().unwrap_or(&lower);
    Some(match stem {
        "readme" => "readme",
        "contributing" => "contributing",
        "security" => "security",
        "changelog" => "changelog",
        _ if lower.starts_with("license") || lower.starts_with("licence") || stem == "copying" => {
            "license"
        }
        _ => match lower.as_str() {
            ".editorconfig" => "editorconfig",
            "rustfmt.toml"
            | ".rustfmt.toml"
            | ".prettierrc"
            | ".prettierrc.json"
            | ".prettierrc.js"
            | ".prettierrc.yaml"
            | ".prettierrc.yml"
            | "prettier.config.js"
            | "prettier.config.mjs"
            | ".clang-format"
            | ".black" => "format",
            "clippy.toml" | ".clippy.toml" | ".eslintrc" | ".eslintrc.json" | ".eslintrc.js"
            | ".eslintrc.cjs" | ".eslintrc.yml" | ".eslintrc.yaml" | "eslint.config.js"
            | "eslint.config.mjs" | "eslint.config.ts" | "ruff.toml" | ".ruff.toml" | ".flake8"
            | "biome.json" | ".stylelintrc" | ".stylelintrc.json" | "deny.toml" => "lint",
            _ => return None,
        },
    })
}
