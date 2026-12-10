//! Sensitive-file deny-list (FR-SEC-3). Matching uses names only: a sensitive
//! file is never opened.

use std::sync::OnceLock;

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use super::path::RelPath;

/// File-name globs, matched case-insensitively against the last path component.
const FILE_GLOBS: &[&str] = &[
    ".env",
    ".env.*",
    "*.env",
    ".envrc",
    ".dev.vars",
    "*.pem",
    "*.key",
    "*.p12",
    "*.pfx",
    "*.jks",
    "*.keystore",
    "*.kdbx",
    "id_rsa*",
    "id_ed25519*",
    "id_ecdsa*",
    "*.ppk",
    ".npmrc",
    ".pypirc",
    ".netrc",
    "_netrc",
    ".git-credentials",
    "credentials*.json",
    "*service-account*.json",
    "secrets.*",
    "terraform.tfstate*",
    // A `.git` file (worktrees, submodules) holds an absolute `gitdir:` path.
    ".git",
];

/// Directories whose whole content is sensitive.
/// `.git` is listed because its config can hold credentials in remote URLs;
/// the walker never enters it anyway (FR-WS-3), this guards explicit paths.
const SENSITIVE_DIRS: &[&str] = &[".aws", ".ssh", ".gnupg", ".git"];

/// Suffixes that make a `.env.*` file a template rather than a secret.
const ENV_TEMPLATE_SUFFIXES: &[&str] = &[".example", ".sample", ".template"];

fn file_globs() -> &'static GlobSet {
    static SET: OnceLock<GlobSet> = OnceLock::new();
    SET.get_or_init(|| {
        let mut builder = GlobSetBuilder::new();
        for pattern in FILE_GLOBS {
            // The patterns are constants covered by tests; a failure here is a bug.
            let glob = GlobBuilder::new(pattern)
                .case_insensitive(true)
                .literal_separator(true)
                .build()
                .unwrap_or_else(|e| panic!("invalid built-in glob {pattern}: {e}"));
            builder.add(glob);
        }
        builder
            .build()
            .unwrap_or_else(|e| panic!("invalid built-in glob set: {e}"))
    })
}

/// True if the file must never be opened or listed by name (FR-SEC-3, FR-SEC-4).
pub fn is_sensitive(rel: &RelPath) -> bool {
    let mut components: Vec<&str> = rel.components().collect();
    let Some(name) = components.pop() else {
        return false;
    };
    if components
        .iter()
        .any(|dir| SENSITIVE_DIRS.iter().any(|s| dir.eq_ignore_ascii_case(s)))
    {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    if lower.starts_with(".env.") && ENV_TEMPLATE_SUFFIXES.iter().any(|s| lower.ends_with(s)) {
        return false;
    }
    file_globs().is_match(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn sensitive(p: &str) -> bool {
        is_sensitive(&RelPath::from_relative(Path::new(p)))
    }

    #[test]
    fn deny_list_matches() {
        for p in [
            ".env",
            "app/.env.local",
            ".ENV.Production",
            "prod.env",
            ".envrc",
            ".dev.vars",
            "certs/server.pem",
            "tls.KEY",
            "id_rsa",
            "id_rsa.pub",
            "id_ed25519",
            "x.ppk",
            ".npmrc",
            "_netrc",
            ".git-credentials",
            "credentials.json",
            "credentials-prod.json",
            "gcp-service-account-key.json",
            "secrets.yaml",
            "secrets.ts",
            "terraform.tfstate.backup",
            ".aws/config",
            "home/.ssh/known_hosts",
            ".GnuPG/pubring.kbx",
            "keys/store.jks",
            ".git",
            "vendor/sub/.git",
            ".git/config",
        ] {
            assert!(sensitive(p), "{p} should be sensitive");
        }
    }

    #[test]
    fn deny_list_does_not_overmatch() {
        for p in [
            ".env.example",
            "config/.env.sample",
            ".env.template",
            "environment.ts",
            "src/keys.rs",
            "monkey.py",
            "my_secrets_helper.py",
            "credentials.rs",
            "docs/aws/setup.md",
            "service.json",
            "envoy.yaml",
        ] {
            assert!(!sensitive(p), "{p} should not be sensitive");
        }
    }

    #[test]
    fn glob_star_does_not_cross_directories() {
        assert!(!sensitive("secrets.d/readme.md"));
        assert!(sensitive("secrets.d"));
    }
}
