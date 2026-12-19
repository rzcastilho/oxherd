#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The release scripts of `scripts/release/`, run as the workflow runs them: `sh <script> …`
//! (spec 025 contracts/release-scripts.md). Every fixture lives in a `TempDir`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scripts")
        .join("release")
        .join(name)
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn run(command: &mut Command) -> Run {
    let Output {
        status,
        stdout,
        stderr,
    } = command.output().unwrap();
    Run {
        code: status.code(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    }
}

/// `sh scripts/release/version.sh [cargo_toml]`, started in `dir`.
fn version_sh(dir: &Path, cargo_toml: Option<&Path>) -> Run {
    let mut command = Command::new("sh");
    command.arg(script("version.sh")).current_dir(dir);
    if let Some(cargo_toml) = cargo_toml {
        command.arg(cargo_toml);
    }
    run(&mut command)
}

fn write_manifest(dir: &Path, text: &str) -> PathBuf {
    let path = dir.join("Cargo.toml");
    fs::write(&path, text).unwrap();
    path
}

fn version_error(cargo_toml: &Path) -> String {
    format!(
        "error: the package version could not be read from {}\n\
         unchanged: nothing was built or published\n\
         next: set version = \"<x.y.z>\" in the [package] table of Cargo.toml\n",
        cargo_toml.display()
    )
}

fn assert_version_unreadable(run: &Run, cargo_toml: &Path) {
    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, version_error(cargo_toml));
}

// ---- version.sh (contracts/release-scripts.md §1) ----

#[test]
fn version_sh_prints_the_package_version() {
    let dir = TempDir::new().unwrap();
    let cargo_toml = write_manifest(
        dir.path(),
        "[package]\nname = \"demo\"\nversion = \"1.2.3\"\nedition = \"2024\"\n",
    );

    let run = version_sh(dir.path(), Some(&cargo_toml));

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "1.2.3\n");
    assert_eq!(run.stderr, "");
}

#[test]
fn version_sh_reads_cargo_toml_of_the_current_directory_by_default() {
    let dir = TempDir::new().unwrap();
    write_manifest(
        dir.path(),
        "[package]\nname = \"demo\"\nversion = \"0.4.0-rc.1\"\n",
    );

    let run = version_sh(dir.path(), None);

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "0.4.0-rc.1\n");
}

#[test]
fn version_sh_ignores_the_version_of_a_dependency() {
    let dir = TempDir::new().unwrap();
    let cargo_toml = write_manifest(
        dir.path(),
        "[dependencies]\n\
         serde = { version = \"9.9.9\" }\n\
         \n\
         [dependencies.other]\n\
         version = \"8.8.8\"\n\
         \n\
         [package]\n\
         name = \"demo\"\n\
         version = \"1.2.3\"\n\
         \n\
         [dev-dependencies.tempfile]\n\
         version = \"7.7.7\"\n\
         \n\
         [build-dependencies]\n\
         cc = { version = \"6.6.6\" }\n",
    );

    let run = version_sh(dir.path(), Some(&cargo_toml));

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "1.2.3\n");
}

#[test]
fn version_sh_does_not_take_a_version_from_a_dependency_when_the_package_has_none() {
    let dir = TempDir::new().unwrap();
    let cargo_toml = write_manifest(
        dir.path(),
        "[package]\nname = \"demo\"\n\n[dependencies.other]\nversion = \"8.8.8\"\n",
    );

    let run = version_sh(dir.path(), Some(&cargo_toml));

    assert_version_unreadable(&run, &cargo_toml);
}

#[test]
fn version_sh_fails_on_an_empty_version() {
    let dir = TempDir::new().unwrap();
    let cargo_toml = write_manifest(dir.path(), "[package]\nname = \"demo\"\nversion = \"\"\n");

    let run = version_sh(dir.path(), Some(&cargo_toml));

    assert_version_unreadable(&run, &cargo_toml);
}

#[test]
fn version_sh_fails_without_a_package_table() {
    let dir = TempDir::new().unwrap();
    let cargo_toml = write_manifest(dir.path(), "[workspace]\nmembers = []\n");

    let run = version_sh(dir.path(), Some(&cargo_toml));

    assert_version_unreadable(&run, &cargo_toml);
}

#[test]
fn version_sh_fails_on_a_missing_file() {
    let dir = TempDir::new().unwrap();
    let cargo_toml = dir.path().join("Cargo.toml");

    let run = version_sh(dir.path(), Some(&cargo_toml));

    assert_version_unreadable(&run, &cargo_toml);
}

#[test]
fn version_sh_fails_on_a_file_it_cannot_read() {
    // A directory cannot be read as a file, whoever runs the test (a file mode would not stop root).
    let dir = TempDir::new().unwrap();
    let cargo_toml = dir.path().join("Cargo.toml");
    fs::create_dir(&cargo_toml).unwrap();

    let run = version_sh(dir.path(), Some(&cargo_toml));

    assert_version_unreadable(&run, &cargo_toml);
}

#[test]
fn version_sh_reads_the_real_package_version() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));

    let run = version_sh(root, None);

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, format!("{}\n", env!("CARGO_PKG_VERSION")));
}

// ---- checksum.sh and package.sh (contracts/release-scripts.md §3 and §4) ----

const TRIPLE: &str = "x86_64-unknown-linux-gnu";

fn oxherd_binary() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_oxherd"))
}

fn archive_name() -> String {
    format!("oxherd-{}-{TRIPLE}.tar.gz", env!("CARGO_PKG_VERSION"))
}

/// `sh scripts/release/package.sh <args…>`, started in `dir`.
fn package_sh(dir: &Path, args: &[&Path]) -> Run {
    run(Command::new("sh")
        .arg(script("package.sh"))
        .args(args)
        .current_dir(dir))
}

/// `package.sh` of the real binary, version, and `TRIPLE` into `out`.
fn package_real(dir: &Path, out: &Path) -> Run {
    package_sh(
        dir,
        &[
            oxherd_binary(),
            Path::new(env!("CARGO_PKG_VERSION")),
            Path::new(TRIPLE),
            out,
        ],
    )
}

fn tar_members(archive: &Path) -> Vec<String> {
    let run = run(Command::new("tar").arg("-tzf").arg(archive));
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    run.stdout.lines().map(str::to_owned).collect()
}

fn sha256_hex(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(fs::read(path).unwrap());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `sha256sum -c` (or `shasum -a 256 -c`) of `checksum_file`, run in its directory.
fn verify_checksum(checksum_file: &Path) -> Run {
    let dir = checksum_file.parent().unwrap();
    let name = checksum_file.file_name().unwrap();
    let mut sum = if Command::new("sha256sum").arg("--version").output().is_ok() {
        Command::new("sha256sum")
    } else {
        let mut shasum = Command::new("shasum");
        shasum.args(["-a", "256"]);
        shasum
    };
    run(sum.arg("-c").arg(name).current_dir(dir))
}

fn dir_entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn package_sh_names_the_archive_and_lists_the_three_members_in_order() {
    let dir = TempDir::new().unwrap();
    let out = dir.path().join("out");

    let run = package_real(dir.path(), &out);

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    let archive = out.join(archive_name());
    assert_eq!(
        tar_members(&archive),
        ["oxherd", "README.md", "QUICKSTART.md"]
    );
    let checksum = out.join(format!("{}.sha256", archive_name()));
    assert_eq!(
        run.stdout,
        format!("{}\n{}\n", archive.display(), checksum.display())
    );
    assert_eq!(
        dir_entries(&out),
        [archive_name(), format!("{}.sha256", archive_name())]
    );
}

#[test]
fn package_sh_archive_members_have_no_apple_double_entry() {
    let dir = TempDir::new().unwrap();
    let out = dir.path().join("out");

    let run = package_real(dir.path(), &out);

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let members = tar_members(&out.join(archive_name()));
    assert!(members.iter().all(|member| !member.starts_with("./")));
    assert!(members.iter().all(|member| !member.contains("._")));
}

#[test]
fn package_sh_makes_the_binary_executable_and_it_prints_its_version() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().unwrap();
    let out = dir.path().join("out");
    let unpacked = dir.path().join("unpacked");
    fs::create_dir(&unpacked).unwrap();
    // A source binary without the execute bit: the archive member must still be executable.
    let source = dir.path().join("oxherd-source");
    fs::copy(oxherd_binary(), &source).unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o644)).unwrap();

    let run = package_sh(
        dir.path(),
        &[
            &source,
            Path::new(env!("CARGO_PKG_VERSION")),
            Path::new(TRIPLE),
            &out,
        ],
    );

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let untar = self::run(
        Command::new("tar")
            .arg("-xzf")
            .arg(out.join(archive_name()))
            .arg("-C")
            .arg(&unpacked),
    );
    assert_eq!(untar.code, Some(0), "stderr: {}", untar.stderr);
    let mode = fs::metadata(unpacked.join("oxherd"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "mode: {mode:o}");
    let version = self::run(Command::new(unpacked.join("oxherd")).arg("--version"));
    assert_eq!(version.code, Some(0), "stderr: {}", version.stderr);
    assert_eq!(
        version.stdout,
        format!("oxherd {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn package_sh_writes_a_checksum_file_that_matches_the_archive() {
    let dir = TempDir::new().unwrap();
    let out = dir.path().join("out");

    let run = package_real(dir.path(), &out);

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let archive = out.join(archive_name());
    let checksum = out.join(format!("{}.sha256", archive_name()));
    assert_eq!(
        fs::read_to_string(&checksum).unwrap(),
        format!("{}  {}\n", sha256_hex(&archive), archive_name())
    );
    let verified = verify_checksum(&checksum);
    assert_eq!(verified.code, Some(0), "stderr: {}", verified.stderr);
    assert_eq!(verified.stdout, format!("{}: OK\n", archive_name()));
}

#[test]
fn package_sh_creates_outdir_and_leaves_no_residue_outside_it() {
    let dir = TempDir::new().unwrap();
    let work = dir.path().join("work");
    fs::create_dir(&work).unwrap();
    let out = dir.path().join("a").join("b");
    let tmp = TempDir::new().unwrap();

    let run = run(Command::new("sh")
        .arg(script("package.sh"))
        .args([oxherd_binary(), Path::new("9.9.9"), Path::new(TRIPLE), &out])
        .current_dir(&work)
        .env("TMPDIR", tmp.path()));

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert!(out.join(format!("oxherd-9.9.9-{TRIPLE}.tar.gz")).is_file());
    assert_eq!(dir_entries(&work), Vec::<String>::new());
    assert_eq!(dir_entries(tmp.path()), Vec::<String>::new());
}

#[test]
fn package_sh_with_a_missing_binary_exits_1_and_leaves_nothing_for_the_archive() {
    let dir = TempDir::new().unwrap();
    let out = dir.path().join("out");
    let tmp = TempDir::new().unwrap();
    let missing = dir.path().join("no-such-binary");

    let run = run(Command::new("sh")
        .arg(script("package.sh"))
        .args([
            missing.as_path(),
            Path::new("1.0.0"),
            Path::new(TRIPLE),
            &out,
        ])
        .current_dir(dir.path())
        .env("TMPDIR", tmp.path()));

    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(run.stderr.starts_with("error: "), "stderr: {}", run.stderr);
    assert!(run.stderr.contains("unchanged: "), "stderr: {}", run.stderr);
    assert!(run.stderr.contains("next: "), "stderr: {}", run.stderr);
    let left = if out.exists() {
        dir_entries(&out)
    } else {
        Vec::new()
    };
    assert_eq!(left, Vec::<String>::new());
    assert_eq!(dir_entries(tmp.path()), Vec::<String>::new());
}

#[test]
fn package_sh_with_missing_arguments_exits_2_and_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let out = dir.path().join("out");

    for args in [
        Vec::<&Path>::new(),
        vec![oxherd_binary()],
        vec![oxherd_binary(), Path::new("1.0.0")],
        vec![oxherd_binary(), Path::new("1.0.0"), Path::new(TRIPLE)],
        vec![oxherd_binary(), Path::new(""), Path::new(TRIPLE), &out],
    ] {
        let run = package_sh(dir.path(), &args);

        assert_eq!(run.code, Some(2), "args: {args:?}, stderr: {}", run.stderr);
        assert_eq!(run.stdout, "");
        assert!(run.stderr.starts_with("usage: "), "stderr: {}", run.stderr);
        assert_eq!(dir_entries(dir.path()), Vec::<String>::new());
    }
}

#[test]
fn checksum_sh_writes_one_line_next_to_the_archive() {
    let dir = TempDir::new().unwrap();
    let archive = dir.path().join("some-archive.tar.gz");
    fs::write(&archive, b"not really an archive\n").unwrap();
    let elsewhere = TempDir::new().unwrap();

    let run = run(Command::new("sh")
        .arg(script("checksum.sh"))
        .arg(&archive)
        .current_dir(elsewhere.path()));

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let checksum = dir.path().join("some-archive.tar.gz.sha256");
    assert_eq!(run.stdout, format!("{}\n", checksum.display()));
    assert_eq!(
        fs::read_to_string(&checksum).unwrap(),
        format!("{}  some-archive.tar.gz\n", sha256_hex(&archive))
    );
    assert_eq!(dir_entries(elsewhere.path()), Vec::<String>::new());
    let verified = verify_checksum(&checksum);
    assert_eq!(verified.code, Some(0), "stderr: {}", verified.stderr);
}

#[test]
fn checksum_sh_fails_on_a_missing_archive_and_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let archive = dir.path().join("missing.tar.gz");

    let run = run(Command::new("sh").arg(script("checksum.sh")).arg(&archive));

    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(run.stderr.starts_with("error: "), "stderr: {}", run.stderr);
    assert!(
        run.stderr.contains("missing.tar.gz"),
        "stderr: {}",
        run.stderr
    );
    assert_eq!(dir_entries(dir.path()), Vec::<String>::new());
}

#[test]
fn checksum_sh_without_an_argument_exits_2() {
    let run = run(Command::new("sh").arg(script("checksum.sh")));

    assert_eq!(run.code, Some(2), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(run.stderr.starts_with("usage: "), "stderr: {}", run.stderr);
}

// ---- check-binary.sh (contracts/release-scripts.md §5) ----

/// `sh scripts/release/check-binary.sh <binary> <version>`.
fn check_binary_sh(binary: &Path, version: &str) -> Run {
    run(Command::new("sh")
        .arg(script("check-binary.sh"))
        .arg(binary)
        .arg(version))
}

/// An executable shell script that stands in for the binary.
fn fake_binary(dir: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let path = dir.join("fake-oxherd");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn check_binary_error(binary: &Path, printed: &str, code: i32, version: &str) -> String {
    format!(
        "error: {} --version printed \"{printed}\" with exit code {code}, expected \"oxherd {version}\"\n\
         unchanged: nothing was packaged or published\n\
         next: check the build of this target and the version in Cargo.toml\n",
        binary.display()
    )
}

#[test]
fn check_binary_sh_passes_on_the_real_binary() {
    let version = env!("CARGO_PKG_VERSION");

    let run = check_binary_sh(oxherd_binary(), version);

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(
        run.stdout,
        format!(
            "{} --version printed oxherd {version}\n",
            oxherd_binary().display()
        )
    );
    assert_eq!(run.stderr, "");
}

#[test]
fn check_binary_sh_fails_on_the_wrong_text() {
    let dir = TempDir::new().unwrap();
    let binary = fake_binary(dir.path(), "echo 'oxherd 0.0.1'");

    let run = check_binary_sh(&binary, "1.2.3");

    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        check_binary_error(&binary, "oxherd 0.0.1", 0, "1.2.3")
    );
}

#[test]
fn check_binary_sh_fails_on_extra_output() {
    let dir = TempDir::new().unwrap();
    let binary = fake_binary(dir.path(), "echo 'oxherd 1.2.3'; echo 'and more'");

    let run = check_binary_sh(&binary, "1.2.3");

    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        check_binary_error(&binary, "oxherd 1.2.3", 0, "1.2.3")
    );
}

#[test]
fn check_binary_sh_fails_when_the_exit_code_is_not_zero() {
    let dir = TempDir::new().unwrap();
    let binary = fake_binary(dir.path(), "echo 'oxherd 1.2.3'; exit 3");

    let run = check_binary_sh(&binary, "1.2.3");

    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        check_binary_error(&binary, "oxherd 1.2.3", 3, "1.2.3")
    );
}

#[test]
fn check_binary_sh_fails_without_a_trailing_newline() {
    let dir = TempDir::new().unwrap();
    let binary = fake_binary(dir.path(), "printf 'oxherd 1.2.3'");

    let run = check_binary_sh(&binary, "1.2.3");

    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(run.stderr.starts_with("error: "), "stderr: {}", run.stderr);
}

#[test]
fn check_binary_sh_fails_on_a_missing_binary() {
    let dir = TempDir::new().unwrap();
    let binary = dir.path().join("no-such-binary");

    let run = check_binary_sh(&binary, "1.2.3");

    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    let lines: Vec<&str> = run.stderr.lines().collect();
    assert_eq!(lines.len(), 3, "stderr: {}", run.stderr);
    assert!(lines[0].starts_with("error: "), "stderr: {}", run.stderr);
    assert!(lines[0].contains(&binary.display().to_string()));
    assert_eq!(lines[1], "unchanged: nothing was packaged or published");
    assert_eq!(
        lines[2],
        "next: check the build of this target and the version in Cargo.toml"
    );
}

#[test]
fn check_binary_sh_does_not_read_stdin() {
    let dir = TempDir::new().unwrap();
    // `cat` blocks on an open terminal or pipe; with stdin from /dev/null it returns at once.
    let binary = fake_binary(dir.path(), "cat >/dev/null; echo 'oxherd 1.2.3'");

    let run = check_binary_sh(&binary, "1.2.3");

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
}

#[test]
fn check_binary_sh_with_missing_arguments_exits_2() {
    for args in [vec![], vec!["x"]] {
        let run = run(Command::new("sh")
            .arg(script("check-binary.sh"))
            .args(&args));

        assert_eq!(run.code, Some(2), "args: {args:?}, stderr: {}", run.stderr);
        assert_eq!(run.stdout, "");
        assert!(run.stderr.starts_with("usage: "), "stderr: {}", run.stderr);
    }
}

// ---- version-guard.sh (contracts/release-scripts.md §2) ----

/// `sh scripts/release/version-guard.sh <tag> [cargo_toml]`, started in `dir`.
fn version_guard_sh(dir: &Path, tag: &str, cargo_toml: Option<&Path>) -> Run {
    let mut command = Command::new("sh");
    command
        .arg(script("version-guard.sh"))
        .arg(tag)
        .current_dir(dir);
    if let Some(cargo_toml) = cargo_toml {
        command.arg(cargo_toml);
    }
    run(&mut command)
}

fn guard_manifest(dir: &Path, version: &str) -> PathBuf {
    write_manifest(
        dir,
        &format!("[package]\nname = \"demo\"\nversion = \"{version}\"\n"),
    )
}

fn guard_mismatch(tag: &str, version: &str, next: &str) -> String {
    format!(
        "error: the tag {tag} does not match the package version {version} in Cargo.toml\n\
         unchanged: nothing was built or published\n\
         next: {next}\n"
    )
}

#[test]
fn version_guard_sh_passes_when_the_tag_is_v_plus_the_version() {
    let dir = TempDir::new().unwrap();
    let cargo_toml = guard_manifest(dir.path(), "1.2.3");

    let run = version_guard_sh(dir.path(), "v1.2.3", Some(&cargo_toml));

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "tag v1.2.3 matches the package version 1.2.3\n");
    assert_eq!(run.stderr, "");
}

#[test]
fn version_guard_sh_passes_for_a_prerelease_version() {
    let dir = TempDir::new().unwrap();
    let cargo_toml = guard_manifest(dir.path(), "0.4.0-rc.1");

    let run = version_guard_sh(dir.path(), "v0.4.0-rc.1", Some(&cargo_toml));

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
}

#[test]
fn version_guard_sh_reads_cargo_toml_of_the_current_directory_by_default() {
    let dir = TempDir::new().unwrap();
    guard_manifest(dir.path(), "1.2.3");

    let run = version_guard_sh(dir.path(), "v1.2.3", None);

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
}

#[test]
fn version_guard_sh_passes_for_the_real_package_version() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tag = format!("v{}", env!("CARGO_PKG_VERSION"));

    let run = version_guard_sh(root, &tag, None);

    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(
        run.stdout,
        format!(
            "tag {tag} matches the package version {}\n",
            env!("CARGO_PKG_VERSION")
        )
    );
}

#[test]
fn version_guard_sh_fails_on_a_tag_that_differs() {
    let dir = TempDir::new().unwrap();
    let cargo_toml = guard_manifest(dir.path(), "0.1.0");
    let push = "push a tag named v0.1.0";

    // (tag, the `next:` line)
    let cases = [
        (
            "v0.2.0",
            "set version = \"0.2.0\" in Cargo.toml and tag that commit, or push the tag v0.1.0",
        ),
        (
            "v0.1",
            "set version = \"0.1\" in Cargo.toml and tag that commit, or push the tag v0.1.0",
        ),
        (
            "vv0.1.0",
            "set version = \"v0.1.0\" in Cargo.toml and tag that commit, or push the tag v0.1.0",
        ),
        ("v", push),
        ("0.1.0", push),
    ];
    for (tag, next) in cases {
        let run = version_guard_sh(dir.path(), tag, Some(&cargo_toml));

        assert_eq!(run.code, Some(1), "tag {tag}, stderr: {}", run.stderr);
        assert_eq!(run.stdout, "", "tag {tag}");
        assert_eq!(run.stderr, guard_mismatch(tag, "0.1.0", next), "tag {tag}");
    }
}

#[test]
fn version_guard_sh_compares_the_whole_string() {
    let dir = TempDir::new().unwrap();
    let cargo_toml = guard_manifest(dir.path(), "0.1.0");

    for tag in ["v0.1.0 ", "v0.1.0-rc.1", "v0.1.0.0", "V0.1.0", "v.1.0"] {
        let run = version_guard_sh(dir.path(), tag, Some(&cargo_toml));

        assert_eq!(run.code, Some(1), "tag {tag:?}, stderr: {}", run.stderr);
        assert_eq!(run.stdout, "", "tag {tag:?}");
    }
}

#[test]
fn version_guard_sh_fails_when_the_manifest_cannot_be_read() {
    // A directory cannot be read as a file, whoever runs the test.
    let dir = TempDir::new().unwrap();
    let unreadable = dir.path().join("Cargo.toml");
    fs::create_dir(&unreadable).unwrap();
    let missing = dir.path().join("missing.toml");

    for cargo_toml in [&unreadable, &missing] {
        let run = version_guard_sh(dir.path(), "v0.1.0", Some(cargo_toml));

        assert_version_unreadable(&run, cargo_toml);
    }
}

#[test]
fn version_guard_sh_with_a_missing_or_empty_tag_exits_2() {
    let dir = TempDir::new().unwrap();
    guard_manifest(dir.path(), "0.1.0");

    let missing = run(Command::new("sh")
        .arg(script("version-guard.sh"))
        .current_dir(dir.path()));
    let empty = version_guard_sh(dir.path(), "", None);

    for run in [missing, empty] {
        assert_eq!(run.code, Some(2), "stderr: {}", run.stderr);
        assert_eq!(run.stdout, "");
        assert!(run.stderr.starts_with("usage: "), "stderr: {}", run.stderr);
    }
}
