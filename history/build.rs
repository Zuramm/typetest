//! Embeds the commit the program is built from as `TYPETEST_COMMIT`, stored with every test:
//! the short id, plus `+` when tracked files had uncommitted changes. Unset outside a git
//! checkout (e.g. a crates.io build).

use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn main() {
    // Rerun when the commit, the index or the workspace's Rust sources change; watching the
    // whole repository would include `target` and rebuild every time.
    if let Some(git_dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        let git_dir = Path::new(&git_dir);
        println!("cargo:rerun-if-changed={}", git_dir.join("HEAD").display());
        println!("cargo:rerun-if-changed={}", git_dir.join("index").display());
        if let Some(reference) = git(&["symbolic-ref", "-q", "HEAD"]) {
            println!("cargo:rerun-if-changed={}", git_dir.join(reference).display());
        }
    }
    for crate_dir in ["cli", "ffi", "history", "logic", "profiles", "tui"] {
        println!("cargo:rerun-if-changed=../{crate_dir}/src");
    }

    let Some(commit) = git(&["rev-parse", "--short=7", "HEAD"]) else {
        return;
    };
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    println!("cargo:rustc-env=TYPETEST_COMMIT={commit}{}", if dirty { "+" } else { "" });
}
