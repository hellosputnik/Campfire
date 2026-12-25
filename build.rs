use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn is_dev_version(version: &str) -> bool {
    let without_build = version.split('+').next().unwrap_or(version);
    let Some((_, prerelease)) = without_build.split_once('-') else {
        return false;
    };
    prerelease.split('.').any(|part| part == "dev")
}

fn git_command(manifest_dir: &Path) -> Command {
    let mut command = Command::new("git");
    command.current_dir(manifest_dir);
    for variable in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        command.env_remove(variable);
    }
    if let Some(parent) = manifest_dir.parent() {
        command.env("GIT_CEILING_DIRECTORIES", parent);
    }
    command
}

fn git_stdout(manifest_dir: &Path, args: &[&str]) -> Option<String> {
    let output = git_command(manifest_dir).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn resolve_git_identity(manifest_dir: &Path) -> Option<(String, bool)> {
    // Require a repository marker in the package root so source exports inside an
    // unrelated parent repository never inherit the parent's commit identity.
    if !manifest_dir.join(".git").exists() {
        return None;
    }
    let manifest_canonical = fs::canonicalize(manifest_dir).ok()?;
    let toplevel = git_stdout(&manifest_canonical, &["rev-parse", "--show-toplevel"])?;
    let toplevel_canonical = fs::canonicalize(Path::new(toplevel.trim())).ok()?;
    if toplevel_canonical != manifest_canonical {
        return None;
    }

    let commit = git_stdout(&manifest_canonical, &["rev-parse", "--short", "HEAD"])?;
    let commit = commit.trim();
    if commit.is_empty()
        || !commit
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return None;
    }

    let status = git_stdout(
        &manifest_canonical,
        &["status", "--porcelain=v1", "--untracked-files=normal"],
    )?;
    let dirty = !status.is_empty();
    Some((commit.to_owned(), dirty))
}

fn main() {
    let package_version = env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION is set by Cargo");
    println!("cargo::rerun-if-changed=Cargo.toml");

    if !is_dev_version(&package_version) {
        println!("cargo::rustc-env=CAMPFIRE_BUILD_VERSION={package_version}");
        println!("cargo::rustc-env=CAMPFIRE_IS_DEV_BUILD=0");
        return;
    }

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by Cargo"));

    // Development builds re-evaluate Git state on every invocation so HEAD updates,
    // tracked edits and newly created untracked non-ignored files stay fresh without
    // scanning ignored build directories like target/ or dist/.
    let freshness_sentinel = out_dir.join("campfire-dev-identity-freshness");
    println!("cargo::rerun-if-changed={}", freshness_sentinel.display());

    let build_version = match resolve_git_identity(&manifest_dir) {
        Some((commit, true)) => format!("{package_version}+{commit}.dirty"),
        Some((commit, false)) => format!("{package_version}+{commit}"),
        None => package_version,
    };

    println!("cargo::rustc-env=CAMPFIRE_BUILD_VERSION={build_version}");
    println!("cargo::rustc-env=CAMPFIRE_IS_DEV_BUILD=1");
}
