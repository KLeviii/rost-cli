//! Manifest parsing (FR-IN-1..5). Only declared data is read; nothing is executed.

use serde_json::Value as Json;
use toml::Table;

use super::clip;
use super::facts::{Fact, TestCommand};
use crate::workspace::RelPath;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Cargo,
    PackageJson,
    Pyproject,
    SetupCfg,
    Requirements,
    Maven,
    Gradle,
    Composer,
    /// `pnpm-workspace.yaml`: declares members only, not an ecosystem of its own.
    PnpmWorkspace,
}

impl Kind {
    pub(super) fn ecosystem(self) -> &'static str {
        match self {
            Kind::Cargo => "rust",
            Kind::PackageJson => "node",
            Kind::Pyproject | Kind::SetupCfg | Kind::Requirements => "python",
            Kind::Maven | Kind::Gradle => "jvm",
            Kind::Composer => "php",
            Kind::PnpmWorkspace => "node",
        }
    }
}

pub(super) fn kind_of(file_name: &str) -> Option<Kind> {
    let lower = file_name.to_ascii_lowercase();
    Some(match lower.as_str() {
        "cargo.toml" => Kind::Cargo,
        "package.json" => Kind::PackageJson,
        "pyproject.toml" => Kind::Pyproject,
        "setup.cfg" => Kind::SetupCfg,
        "pom.xml" => Kind::Maven,
        "build.gradle" | "build.gradle.kts" => Kind::Gradle,
        "composer.json" => Kind::Composer,
        "pnpm-workspace.yaml" => Kind::PnpmWorkspace,
        _ if lower.starts_with("requirements") && lower.ends_with(".txt") => Kind::Requirements,
        _ => return None,
    })
}

/// What one manifest declares.
#[derive(Debug, Default)]
pub(super) struct Found {
    pub package: Option<String>,
    pub members: Vec<String>,
    /// `(framework, key)` pairs; the key is the evidence inside the manifest.
    pub frameworks: Vec<(&'static str, String)>,
    pub entries: Vec<Fact>,
    pub test_commands: Vec<TestCommand>,
}

/// Dependency name → framework, per ecosystem.
const RUST_FRAMEWORKS: &[(&str, &str)] = &[
    ("axum", "axum"),
    ("actix-web", "actix-web"),
    ("rocket", "rocket"),
    ("tauri", "tauri"),
    ("bevy", "bevy"),
    ("leptos", "leptos"),
    ("tokio", "tokio"),
];
const NODE_FRAMEWORKS: &[(&str, &str)] = &[
    ("nuxt", "nuxt"),
    ("next", "next"),
    ("vue", "vue"),
    ("react", "react"),
    ("svelte", "svelte"),
    ("@sveltejs/kit", "sveltekit"),
    ("@angular/core", "angular"),
    ("astro", "astro"),
    ("solid-js", "solid"),
    ("express", "express"),
    ("fastify", "fastify"),
    ("@nestjs/core", "nestjs"),
    ("vite", "vite"),
    ("vitest", "vitest"),
    ("jest", "jest"),
    ("@playwright/test", "playwright"),
    ("tailwindcss", "tailwind"),
    ("pinia", "pinia"),
];
const PYTHON_FRAMEWORKS: &[(&str, &str)] = &[
    ("django", "django"),
    ("flask", "flask"),
    ("fastapi", "fastapi"),
    ("pytest", "pytest"),
];
const PHP_FRAMEWORKS: &[(&str, &str)] = &[
    ("laravel/framework", "laravel"),
    ("symfony/framework-bundle", "symfony"),
    ("phpunit/phpunit", "phpunit"),
];

/// Framework implied by a marker file name (FR-IN-2). `depth` is the number of
/// path components; `manage.py` and `artisan` count only near the root.
pub(super) fn marker_framework(file_name: &str, depth: usize) -> Option<&'static str> {
    let lower = file_name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or(&lower);
    let config = lower.contains(".config.");
    Some(match stem {
        "nuxt" if config => "nuxt",
        "next" if config => "next",
        "vite" if config => "vite",
        "svelte" if config => "svelte",
        "astro" if config => "astro",
        "angular" if lower == "angular.json" => "angular",
        "manage" if lower == "manage.py" && depth <= 2 => "django",
        "artisan" if lower == "artisan" && depth <= 2 => "laravel",
        _ => return None,
    })
}

/// Entry points known by convention (FR-IN-4).
pub(super) fn conventional_entry(rel: &RelPath) -> Option<Fact> {
    let path = rel.as_str();
    let name = rel.file_name();
    let parts: Vec<&str> = rel.components().collect();
    let entry = |entry_type| Fact::Entry {
        entry_type,
        name: None,
        path: Some(path.to_string()),
        target: None,
        manifest: None,
    };
    if name == "main.rs" && parts.len() >= 2 && parts[parts.len() - 2] == "src" {
        return Some(entry("main"));
    }
    if name.ends_with(".rs")
        && parts.len() >= 3
        && parts[parts.len() - 2] == "bin"
        && parts[parts.len() - 3] == "src"
    {
        return Some(entry("bin"));
    }
    if name == "__main__.py" {
        return Some(entry("module"));
    }
    None
}

/// Parse one manifest. Errors are reported as text; partial results are kept.
pub(super) fn parse(kind: Kind, path: &str, text: &str, out: &mut Found) -> Result<(), String> {
    match kind {
        Kind::Cargo => cargo(path, &toml_table(text)?, out),
        Kind::Pyproject => pyproject(path, &toml_table(text)?, out),
        Kind::PackageJson => package_json(path, &json(text)?, out),
        Kind::Composer => composer(path, &json(text)?, out),
        Kind::Requirements => requirements(text, out),
        Kind::SetupCfg => setup_cfg(text, out),
        Kind::Maven | Kind::Gradle => jvm(text, out),
        Kind::PnpmWorkspace => pnpm_workspace(text, out),
    }
    Ok(())
}

/// Join a path declared in a manifest to the manifest's directory, lexically
/// (no filesystem access). Returns `None` for absolute paths, drive or URL
/// forms, and paths that leave the root.
pub(super) fn join_manifest_path(manifest: &str, declared: &str) -> Option<String> {
    if declared.starts_with(['/', '\\']) || declared.contains(':') {
        return None;
    }
    let mut parts: Vec<&str> = manifest.split('/').collect();
    parts.pop(); // the manifest file itself
    for part in declared.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    (!parts.is_empty()).then(|| clip(parts.join("/")))
}

fn toml_table(text: &str) -> Result<Table, String> {
    text.parse::<Table>()
        .map_err(|e| first_line(&e.to_string()))
}

fn json(text: &str) -> Result<Json, String> {
    serde_json::from_str(text).map_err(|e| first_line(&e.to_string()))
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or_default().to_string()
}

fn match_frameworks<'a>(
    table: &[(&str, &'static str)],
    names: impl Iterator<Item = (&'a str, String)>,
    out: &mut Found,
) {
    for (dep, key) in names {
        let dep_lower = dep.to_ascii_lowercase();
        if let Some((_, fw)) = table.iter().find(|(d, _)| *d == dep_lower) {
            out.frameworks.push((fw, key));
        }
    }
}

fn cargo(path: &str, t: &Table, out: &mut Found) {
    out.package = t
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .map(String::from);
    if let Some(members) = t
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(|m| m.as_array())
    {
        out.members
            .extend(members.iter().filter_map(|m| m.as_str()).map(String::from));
    }
    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        for table in [
            t.get(section),
            t.get("workspace").and_then(|w| w.get(section)),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(deps) = table.as_table() {
                match_frameworks(
                    RUST_FRAMEWORKS,
                    deps.keys().map(|k| (k.as_str(), format!("{section}.{k}"))),
                    out,
                );
            }
        }
    }
    if let Some(bins) = t.get("bin").and_then(|b| b.as_array()) {
        for bin in bins {
            out.entries.push(Fact::Entry {
                entry_type: "bin",
                name: bin
                    .get("name")
                    .and_then(|n| n.as_str())
                    .map(|s| clip(s.into())),
                path: bin
                    .get("path")
                    .and_then(|n| n.as_str())
                    .and_then(|p| join_manifest_path(path, p)),
                target: None,
                manifest: Some(path.to_string()),
            });
        }
    }
}

fn pyproject(path: &str, t: &Table, out: &mut Found) {
    let project = t.get("project");
    out.package = project
        .and_then(|p| p.get("name"))
        .or_else(|| {
            t.get("tool")
                .and_then(|x| x.get("poetry"))
                .and_then(|p| p.get("name"))
        })
        .and_then(|n| n.as_str())
        .map(String::from);
    if let Some(deps) = project
        .and_then(|p| p.get("dependencies"))
        .and_then(|d| d.as_array())
    {
        let names = deps.iter().filter_map(|d| d.as_str()).map(|d| {
            (
                requirement_name(d),
                format!("project.dependencies.{}", requirement_name(d)),
            )
        });
        match_frameworks(PYTHON_FRAMEWORKS, names, out);
    }
    if let Some(deps) = t
        .get("tool")
        .and_then(|x| x.get("poetry"))
        .and_then(|p| p.get("dependencies"))
        .and_then(|d| d.as_table())
    {
        match_frameworks(
            PYTHON_FRAMEWORKS,
            deps.keys()
                .map(|k| (k.as_str(), format!("tool.poetry.dependencies.{k}"))),
            out,
        );
    }
    if let Some(scripts) = project
        .and_then(|p| p.get("scripts"))
        .and_then(|s| s.as_table())
    {
        for (name, target) in scripts {
            out.entries.push(Fact::Entry {
                entry_type: "script",
                name: Some(clip(name.clone())),
                path: None,
                target: target.as_str().map(|s| clip(s.into())),
                manifest: Some(path.to_string()),
            });
        }
    }
    if t.get("tool").and_then(|x| x.get("pytest")).is_some() {
        out.frameworks.push(("pytest", "tool.pytest".into()));
    }
}

/// Distribution name at the start of a PEP 508 requirement string.
fn requirement_name(req: &str) -> &str {
    let end = req
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.'))
        .unwrap_or(req.len());
    &req[..end]
}

fn requirements(text: &str, out: &mut Found) {
    let names = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('-'))
        .map(|l| {
            (
                requirement_name(l),
                requirement_name(l).to_ascii_lowercase(),
            )
        });
    match_frameworks(PYTHON_FRAMEWORKS, names, out);
}

fn setup_cfg(text: &str, out: &mut Found) {
    out.package = text
        .lines()
        .map(str::trim)
        .find_map(|l| {
            l.strip_prefix("name")
                .map(str::trim_start)
                .and_then(|r| r.strip_prefix('='))
        })
        .map(|n| n.trim().to_string());
}

/// Items of the top-level `packages:` list. A line scanner, not a YAML parser:
/// enough for the documented format of this file.
fn pnpm_workspace(text: &str, out: &mut Found) {
    let mut in_packages = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with([' ', '\t', '-']) {
            in_packages = trimmed == "packages:";
            continue;
        }
        if let Some(item) = trimmed.strip_prefix('-').filter(|_| in_packages) {
            let item = item.trim().trim_matches(['"', '\'']);
            if !item.is_empty() {
                out.members.push(item.to_string());
            }
        }
    }
}

fn jvm(text: &str, out: &mut Found) {
    if text.contains("spring-boot") {
        out.frameworks.push(("spring-boot", "spring-boot".into()));
    }
}

fn package_json(path: &str, v: &Json, out: &mut Found) {
    out.package = v.get("name").and_then(Json::as_str).map(String::from);
    match v.get("workspaces") {
        Some(Json::Array(list)) => out
            .members
            .extend(list.iter().filter_map(Json::as_str).map(String::from)),
        Some(Json::Object(obj)) => {
            if let Some(Json::Array(list)) = obj.get("packages") {
                out.members
                    .extend(list.iter().filter_map(Json::as_str).map(String::from));
            }
        }
        _ => {}
    }
    for section in ["dependencies", "devDependencies", "peerDependencies"] {
        if let Some(Json::Object(deps)) = v.get(section) {
            match_frameworks(
                NODE_FRAMEWORKS,
                deps.keys().map(|k| (k.as_str(), format!("{section}.{k}"))),
                out,
            );
        }
    }
    let entry = |entry_type, name: Option<&str>, file: Option<&str>| Fact::Entry {
        entry_type,
        name: name.map(|s| clip(s.into())),
        path: file.and_then(|f| join_manifest_path(path, f)),
        target: None,
        manifest: Some(path.to_string()),
    };
    for key in ["main", "module"] {
        if let Some(target) = v.get(key).and_then(Json::as_str) {
            out.entries.push(entry("main", Some(key), Some(target)));
        }
    }
    match v.get("bin") {
        Some(Json::String(target)) => {
            out.entries
                .push(entry("bin", out.package.as_deref(), Some(target)))
        }
        Some(Json::Object(bins)) => {
            for (name, target) in bins {
                out.entries.push(entry("bin", Some(name), target.as_str()));
            }
        }
        _ => {}
    }
    match v.get("exports") {
        Some(Json::String(target)) => out.entries.push(entry("export", Some("."), Some(target))),
        Some(Json::Object(map)) => {
            for name in map.keys().filter(|k| k.starts_with('.')) {
                out.entries.push(entry("export", Some(name), None));
            }
        }
        _ => {}
    }
    for name in scripts(path, v, out) {
        out.entries.push(entry("script", Some(&name), None));
    }
}

fn composer(path: &str, v: &Json, out: &mut Found) {
    out.package = v.get("name").and_then(Json::as_str).map(String::from);
    for section in ["require", "require-dev"] {
        if let Some(Json::Object(deps)) = v.get(section) {
            match_frameworks(
                PHP_FRAMEWORKS,
                deps.keys().map(|k| (k.as_str(), format!("{section}.{k}"))),
                out,
            );
        }
    }
    scripts(path, v, out);
}

/// Record `scripts` whose name starts with `test` as declared test commands
/// (never executed) and return all script names.
fn scripts(path: &str, v: &Json, out: &mut Found) -> Vec<String> {
    let Some(Json::Object(scripts)) = v.get("scripts") else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for (name, cmd) in scripts {
        let command = match cmd {
            Json::String(s) => s.clone(),
            Json::Array(list) => list
                .iter()
                .filter_map(Json::as_str)
                .collect::<Vec<_>>()
                .join(" && "),
            _ => continue,
        };
        names.push(name.clone());
        if name.starts_with("test") {
            out.test_commands.push(TestCommand {
                manifest: path.to_string(),
                name: clip(name.clone()),
                command: clip(command),
            });
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(kind: Kind, text: &str) -> Found {
        let mut out = Found::default();
        parse(kind, "m", text, &mut out).expect("parses");
        out
    }

    #[test]
    fn cargo_manifest() {
        let f = parsed(
            Kind::Cargo,
            "[package]\nname = \"demo\"\n[workspace]\nmembers = [\"crates/*\"]\n[dependencies]\naxum = \"0.8\"\nserde = \"1\"\n[[bin]]\nname = \"tool\"\npath = \"src/tool.rs\"\n",
        );
        assert_eq!(f.package.as_deref(), Some("demo"));
        assert_eq!(f.members, ["crates/*"]);
        assert_eq!(f.frameworks, [("axum", "dependencies.axum".to_string())]);
        assert_eq!(f.entries.len(), 1);
    }

    #[test]
    fn package_json_manifest() {
        let f = parsed(
            Kind::PackageJson,
            r#"{"name":"web","workspaces":["packages/*"],"dependencies":{"nuxt":"^4","Vue":"3"},
               "bin":{"cli":"bin/cli.js"},"exports":{".":"./index.js","./sub":"./sub.js"},
               "scripts":{"dev":"nuxt dev","test":"vitest run","test:e2e":["playwright","test"]}}"#,
        );
        assert_eq!(f.package.as_deref(), Some("web"));
        assert_eq!(f.members, ["packages/*"]);
        let fws: Vec<&str> = f.frameworks.iter().map(|(n, _)| *n).collect();
        // serde_json maps iterate in key order: "Vue" sorts before "nuxt".
        assert_eq!(fws, ["vue", "nuxt"]);
        let cmds: Vec<(&str, &str)> = f
            .test_commands
            .iter()
            .map(|c| (c.name.as_str(), c.command.as_str()))
            .collect();
        assert_eq!(
            cmds,
            [("test", "vitest run"), ("test:e2e", "playwright && test")]
        );
        // bin, 2 exports, 3 scripts
        assert_eq!(f.entries.len(), 6);
    }

    #[test]
    fn python_manifests() {
        let f = parsed(
            Kind::Pyproject,
            "[project]\nname = \"svc\"\ndependencies = [\"Django>=5\", \"requests\"]\n[project.scripts]\nsvc = \"svc.cli:main\"\n[tool.pytest.ini_options]\naddopts = \"-q\"\n",
        );
        assert_eq!(f.package.as_deref(), Some("svc"));
        let fws: Vec<&str> = f.frameworks.iter().map(|(n, _)| *n).collect();
        assert_eq!(fws, ["django", "pytest"]);
        let r = parsed(
            Kind::Requirements,
            "# deps\nflask==3.0\n-r base.txt\nFastAPI[all]>=0.1\n",
        );
        let fws: Vec<&str> = r.frameworks.iter().map(|(n, _)| *n).collect();
        assert_eq!(fws, ["flask", "fastapi"]);
    }

    #[test]
    fn pnpm_workspace_members() {
        let f = parsed(
            Kind::PnpmWorkspace,
            "packages:\n  - 'packages/*'\n  - \"apps/*\"\n  # comment\n  - '!**/test/**'\ncatalog:\n  - nope\n",
        );
        assert_eq!(f.members, ["packages/*", "apps/*", "!**/test/**"]);
    }

    #[test]
    fn broken_manifest_reports_error() {
        let mut out = Found::default();
        assert!(parse(Kind::Cargo, "m", "[package\n", &mut out).is_err());
        assert!(parse(Kind::PackageJson, "m", "{", &mut out).is_err());
    }

    #[test]
    fn markers_and_conventional_entries() {
        assert_eq!(marker_framework("nuxt.config.ts", 1), Some("nuxt"));
        assert_eq!(marker_framework("manage.py", 1), Some("django"));
        assert_eq!(marker_framework("manage.py", 4), None);
        assert_eq!(marker_framework("nuxt.ts", 1), None);
        let rel = |s: &str| RelPath::from_relative(std::path::Path::new(s));
        assert!(conventional_entry(&rel("src/main.rs")).is_some());
        assert!(conventional_entry(&rel("crates/x/src/bin/tool.rs")).is_some());
        assert!(conventional_entry(&rel("pkg/__main__.py")).is_some());
        assert!(conventional_entry(&rel("src/lib.rs")).is_none());
    }

    #[test]
    fn manifest_paths_are_joined_lexically() {
        let j = join_manifest_path;
        assert_eq!(
            j("crates/core/Cargo.toml", "src/main.rs").as_deref(),
            Some("crates/core/src/main.rs")
        );
        assert_eq!(j("Cargo.toml", "./src/x.rs").as_deref(), Some("src/x.rs"));
        assert_eq!(
            j("pkg/a/package.json", "../b/index.js").as_deref(),
            Some("pkg/b/index.js")
        );
        assert_eq!(j("package.json", "../outside.js"), None);
        assert_eq!(j("package.json", "/abs.js"), None);
        assert_eq!(j("package.json", "C:/x.js"), None);
        assert_eq!(j("package.json", "."), None);
    }

    #[test]
    fn long_strings_are_clipped() {
        let s = clip("é".repeat(300));
        assert_eq!(s.chars().count(), 201);
    }
}
