#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Install documentation check (spec 025 contracts/install-docs.md §2, strings D-1 to D-14). `README.md` and
//! `QUICKSTART.md` must each say how to install from a release download and from source. The files are read as
//! text and nothing is written to disk.

use std::fs;
use std::path::PathBuf;

const DOCS: [&str; 2] = ["README.md", "QUICKSTART.md"];

/// Required strings, each with its contract id.
const REQUIRED: [(&str, &str); 14] = [
    ("D-1", "https://github.com/rzcastilho/oxherd/releases"),
    ("D-2", "oxherd-<version>-<triple>.tar.gz"),
    ("D-3", "x86_64-unknown-linux-gnu"),
    ("D-4", "aarch64-unknown-linux-gnu"),
    ("D-5", "aarch64-apple-darwin"),
    ("D-6", "x86_64-apple-darwin"),
    ("D-7", "sha256sum --check"),
    ("D-8", "shasum -a 256 --check"),
    ("D-9", "glibc"),
    ("D-10", "Windows is not supported"),
    ("D-11", "cargo install --path . --locked"),
    ("D-12", "PATH"),
    ("D-13", "tmux"),
    ("D-14", "git"),
];

fn read(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|err| panic!("cannot read {}: {err}", path.display()))
}

/// Every required string that `text` does not contain, as `D-n: string`.
fn missing(text: &str) -> Vec<String> {
    REQUIRED
        .iter()
        .filter(|(_, needle)| !text.contains(needle))
        .map(|(id, needle)| format!("{id}: {needle}"))
        .collect()
}

#[test]
fn readme_has_every_install_string() {
    assert_eq!(missing(&read("README.md")), Vec::<String>::new());
}

#[test]
fn quickstart_has_every_install_string() {
    assert_eq!(missing(&read("QUICKSTART.md")), Vec::<String>::new());
}

#[test]
fn matcher_fails_when_one_string_is_removed() {
    for doc in DOCS {
        let text = read(doc);
        for (id, needle) in REQUIRED {
            let broken = text.replace(needle, "");
            let found = missing(&broken);
            assert!(
                found.iter().any(|entry| entry.starts_with(id)),
                "{doc}: removing {id} was not detected"
            );
        }
    }
}

#[test]
fn matcher_reports_every_missing_string_of_an_empty_text() {
    assert_eq!(missing("").len(), REQUIRED.len());
}

/// The Mouse row of the Settings table in `README.md` (spec 027, FR-016, C-21).
#[test]
fn readme_mouse_row_describes_the_bar_click_and_the_inert_mouse() {
    let readme = read("README.md");
    let row = readme
        .lines()
        .find(|line| line.starts_with("| Mouse |"))
        .expect("README.md has a Mouse row in the Settings table");
    for needle in [
        "click a session in the bottom bar",
        "tmux 3.4",
        "bypass modifier",
        "does nothing in a session whose tool does not use it",
    ] {
        assert!(
            row.contains(needle),
            "the Mouse row lacks `{needle}`: {row}"
        );
    }
}
