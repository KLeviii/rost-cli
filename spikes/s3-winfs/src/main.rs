//! Spike S3: Windows filesystem edge cases for workspace containment.
//! Usage: s3-winfs <empty-scratch-dir>. Builds a fixture there, then reports how std and
//! `ignore` treat junctions, symlinks, long paths, Unicode names and reserved names.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn report(label: &str, ok: bool, detail: impl std::fmt::Display) {
    println!("{} {label}: {detail}", if ok { "[ok]  " } else { "[NOTE]" });
}

fn main() {
    let base = PathBuf::from(std::env::args().nth(1).expect("scratch dir"));
    let root = base.join("repo");
    let outside = base.join("outside");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "OUTSIDE").unwrap();
    fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();

    // 1. Junction to a directory outside the root (no privilege needed).
    let j = root.join("junction_out");
    let st = Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&j).arg(&outside).output().unwrap();
    report("create junction", st.status.success(), String::from_utf8_lossy(&st.stdout).trim());
    // 2. Directory symlink (needs Developer Mode or admin).
    let s = root.join("symlink_out");
    let sym_ok = std::os::windows::fs::symlink_dir(&outside, &s);
    report("create dir symlink", sym_ok.is_ok(), format!("{sym_ok:?}"));
    // 3. Long path (> 260 chars).
    let mut long = root.join("long");
    while long.as_os_str().len() < 320 {
        long = long.join("abcdefghijklmnopqrstuvwxyz0123456789");
    }
    let lp = fs::create_dir_all(&long).and_then(|_| fs::write(long.join("deep.rs"), "fn deep() {}"));
    report("create long path (>260) with std", lp.is_ok(), format!("len={} {lp:?}", long.as_os_str().len()));
    // 4. Unicode names, NFC and NFD forms of "é".
    let nfc = root.join("caf\u{e9}.rs");
    let nfd = root.join("cafe\u{301}.rs");
    let u1 = fs::write(&nfc, "fn nfc() {}");
    let u2 = fs::write(&nfd, "fn nfd() {}");
    report("unicode NFC + NFD files are distinct", u1.is_ok() && u2.is_ok() && fs::read_dir(&root).unwrap().count() >= 5, "both written");
    // 5. Reserved device name via verbatim prefix.
    let verbatim = PathBuf::from(format!(r"\\?\{}", root.join("nul.rs").display()));
    let rn = fs::write(&verbatim, "fn reserved() {}");
    report("create reserved-name file nul.rs via verbatim prefix", rn.is_ok(), format!("{rn:?}"));

    // --- Classification by std ---
    for (name, p) in [("junction", &j), ("symlink", &s)] {
        if let Ok(m) = fs::symlink_metadata(p) {
            report(&format!("std symlink_metadata({name}).is_symlink()"), m.file_type().is_symlink(),
                   format!("is_symlink={} is_dir={}", m.file_type().is_symlink(), m.is_dir()));
            let canon = fs::canonicalize(p);
            let canon_root = fs::canonicalize(&root).unwrap();
            let inside = canon.as_ref().map(|c| c.starts_with(&canon_root)).unwrap_or(false);
            report(&format!("canonicalize({name}) detected as outside root"), !inside, format!("{canon:?}"));
        }
    }
    // Containment check for a traversal-style argument.
    let arg = root.join("src").join("..").join("..").join("outside").join("secret.txt");
    let c = fs::canonicalize(&arg).unwrap();
    report("`..` traversal argument rejected by canonicalize+starts_with", !c.starts_with(fs::canonicalize(&root).unwrap()), c.display());
    // Through the junction.
    let via_j = j.join("secret.txt");
    let c2 = fs::canonicalize(&via_j).unwrap();
    report("path through junction rejected by canonicalize+starts_with", !c2.starts_with(fs::canonicalize(&root).unwrap()), c2.display());
    report("note: canonicalize returns verbatim form", c2.to_string_lossy().starts_with(r"\\?\"), "verbatim prefix: compare canonical with canonical");

    // --- Walk with ignore, follow_links(false) (default) ---
    let mut seen: Vec<String> = Vec::new();
    for e in ignore::WalkBuilder::new(&root).hidden(false).git_ignore(false).build() {
        match e {
            Ok(e) => seen.push(e.path().strip_prefix(&root).unwrap_or(e.path()).display().to_string()),
            Err(err) => println!("[NOTE] walk error: {err}"),
        }
    }
    seen.sort();
    let leaked = seen.iter().any(|p| p.contains("secret.txt"));
    report("ignore walk (follow_links=false) does not enter junction/symlink", !leaked, format!("{} entries", seen.len()));
    for p in &seen { println!("        walk: {p}"); }
    let has_long = seen.iter().any(|p| p.ends_with("deep.rs"));
    report("ignore walk reaches the long-path file", has_long, "");
    let has_nul = seen.iter().any(|p| p.ends_with("nul.rs"));
    report("ignore walk lists reserved-name file", has_nul, "");
    // Reading entries found by the walk.
    for p in seen.iter().filter(|p| p.ends_with(".rs")) {
        let full = root.join(p);
        let r = fs::read_to_string(&full);
        report(&format!("read {p}"), r.is_ok(), match &r { Ok(s) => s.clone(), Err(e) => e.to_string() });
    }
    // DirEntry file_type for the junction as seen by the walker.
    for e in ignore::WalkBuilder::new(&root).max_depth(Some(1)).build().flatten() {
        if e.path() == j || e.path() == s {
            let ft = e.file_type().unwrap();
            println!("        walker file_type {:?}: is_symlink={} is_dir={}", e.file_name(), ft.is_symlink(), ft.is_dir());
        }
    }
}
