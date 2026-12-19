#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Structure check of `.github/workflows/release.yml` and the `workflow_call` trigger of `ci.yml` (spec 025
//! contracts/release-workflow.md, rules W-1 to W-15, plus the dry-run rules). The files are read as text and `#` comment lines are
//! ignored, so a comment may name a forbidden item. Every rule has mutation cases: it must pass on the real file
//! and fail on a broken copy (SC-008). Nothing is written to disk.

use std::fs;
use std::path::PathBuf;

/// A rule gets the workflow text without comment lines and returns what it found wrong.
type Rule = fn(&str) -> Result<(), String>;

const RELEASE: &str = ".github/workflows/release.yml";
const CI: &str = ".github/workflows/ci.yml";

fn read(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|err| panic!("cannot read {}: {err}", path.display()))
}

/// The text without the lines whose first non-space character is `#` (contract §6).
fn strip_comments(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `text` with the first `from` replaced by `to`. A `from` that is not there is a broken test, not a pass.
fn mutate(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "mutation target not found: {from:?}");
    text.replacen(from, to, 1)
}

fn need(ok: bool, message: impl FnOnce() -> String) -> Result<(), String> {
    if ok { Ok(()) } else { Err(message()) }
}

/// The lines under the top-level key `key` (which has no inline value), up to the next top-level key.
fn section<'a>(text: &'a str, key: &str) -> Result<Vec<&'a str>, String> {
    let header = format!("{key}:");
    let mut lines = text.lines().skip_while(|line| line.trim_end() != header);
    lines
        .next()
        .ok_or_else(|| format!("top-level `{header}` is missing"))?;
    Ok(lines
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        .collect())
}

fn has_line(lines: &[&str], expected: &str) -> bool {
    lines.iter().any(|line| line.trim_end() == expected)
}

/// A job block: its name (two-space indent) and the lines below it.
struct Job {
    name: String,
    lines: Vec<String>,
}

impl Job {
    fn has(&self, expected: &str) -> bool {
        self.lines.iter().any(|line| line.trim_end() == expected)
    }

    /// The job keys before `steps:` (four-space indent).
    fn head(&self) -> Vec<&str> {
        self.lines
            .iter()
            .map(String::as_str)
            .take_while(|line| line.trim_end() != "    steps:")
            .collect()
    }

    /// One text per step; a step starts at a six-space dash line.
    fn steps(&self) -> Vec<String> {
        let mut steps: Vec<Vec<&str>> = Vec::new();
        let mut in_steps = false;
        for line in &self.lines {
            if line.trim_end() == "    steps:" {
                in_steps = true;
            } else if in_steps && line.starts_with("      - ") {
                steps.push(vec![line.as_str()]);
            } else if let (true, Some(step)) = (in_steps, steps.last_mut()) {
                step.push(line.as_str());
            }
        }
        steps
            .into_iter()
            .map(|step| step.join("\n").trim_end().to_string())
            .collect()
    }

    fn text(&self) -> String {
        self.lines.join("\n")
    }
}

fn jobs(text: &str) -> Result<Vec<Job>, String> {
    let mut found: Vec<Job> = Vec::new();
    for line in section(text, "jobs")? {
        let is_name =
            line.starts_with("  ") && !line.starts_with("   ") && line.trim_end().ends_with(':');
        if is_name {
            found.push(Job {
                name: line.trim().trim_end_matches(':').to_string(),
                lines: Vec::new(),
            });
        } else if let Some(job) = found.last_mut() {
            job.lines.push(line.to_string());
        }
    }
    Ok(found)
}

fn job<'a>(all: &'a [Job], name: &str) -> Result<&'a Job, String> {
    all.iter()
        .find(|job| job.name == name)
        .ok_or_else(|| format!("job `{name}` is missing"))
}

/// Index of the first step whose text holds `needle`.
fn step_with(steps: &[String], needle: &str) -> Result<usize, String> {
    steps
        .iter()
        .position(|step| step.contains(needle))
        .ok_or_else(|| format!("no step holds `{needle}`"))
}

const SAMPLE: &str = "\
name: Sample
# a comment
on:
  push:
    tags: ['v*']

jobs:
  first:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Two
        run: echo two
        # git push
  second:
    needs: first
    uses: ./ci.yml
";

#[test]
fn comment_lines_are_ignored() {
    let stripped = strip_comments(SAMPLE);
    assert!(!stripped.contains("a comment"));
    assert!(!stripped.contains("git push"));
    assert!(stripped.contains("name: Two"));
}

#[test]
fn sections_jobs_and_steps_are_split() {
    let text = strip_comments(SAMPLE);
    assert_eq!(
        section(&text, "on").unwrap(),
        ["  push:", "    tags: ['v*']", ""]
    );
    assert!(section(&text, "permissions").is_err());
    let all = jobs(&text).unwrap();
    let names: Vec<_> = all.iter().map(|job| job.name.as_str()).collect();
    assert_eq!(names, ["first", "second"]);
    let first = job(&all, "first").unwrap();
    assert_eq!(first.head(), ["    runs-on: ubuntu-latest"]);
    assert_eq!(
        first.steps(),
        [
            "      - uses: actions/checkout@v4",
            "      - name: Two\n        run: echo two"
        ]
    );
    assert!(job(&all, "second").unwrap().has("    needs: first"));
    assert!(job(&all, "second").unwrap().steps().is_empty());
    assert!(job(&all, "third").is_err());
}

#[test]
fn mutate_replaces_the_first_match_only() {
    assert_eq!(mutate("a b a", "a", "c"), "c b a");
}

#[test]
#[should_panic(expected = "mutation target not found")]
fn mutate_refuses_a_missing_target() {
    mutate("abc", "x", "y");
}

// ---- Triggers, settings, jobs (T011) ----

/// W-1: the workflow starts on `v*` tags only.
fn w1(text: &str) -> Result<(), String> {
    let on = section(text, "on")?;
    need(
        has_line(&on, "  push:") && has_line(&on, "    tags: ['v*']"),
        || "`on.push.tags` is not exactly ['v*']".into(),
    )?;
    need(!on.iter().any(|line| line.contains("branches")), || {
        "`on` names branches".into()
    })?;
    need(!on.iter().any(|line| line.contains("pull_request")), || {
        "`on` holds pull_request".into()
    })
}

/// W-3: `ci.yml` keeps `push` and `pull_request`, gains `workflow_call`, and its job is unchanged.
fn w3(ci: &str) -> Result<(), String> {
    let on = section(ci, "on")?;
    for key in ["push", "pull_request", "workflow_call"] {
        need(has_line(&on, &format!("  {key}:")), || {
            format!("ci.yml `on` lacks `{key}:`")
        })?;
    }
    let all = jobs(ci)?;
    need(all.len() == 1 && all[0].name == "gates", || {
        "ci.yml does not hold exactly the job `gates`".into()
    })?;
    let heads: Vec<String> = all[0]
        .steps()
        .iter()
        .map(|step| step.lines().next().unwrap_or_default().trim().to_string())
        .collect();
    let expected = [
        "- uses: actions/checkout@v4",
        "- uses: jdx/mise-action@v2",
        "- name: Install tmux (Linux)",
        "- name: Install tmux (macOS)",
        "- run: cargo fmt --check",
        "- run: cargo clippy --all-targets --all-features -- -D warnings",
        "- run: cargo test --all-targets --no-fail-fast",
        "- run: cargo build --release",
    ];
    need(heads == expected, || {
        format!("ci.yml steps changed: {heads:?}")
    })
}

/// W-4: the workflow-level permissions are `contents: read` and nothing else.
fn w4(text: &str) -> Result<(), String> {
    let body: Vec<&str> = section(text, "permissions")?
        .into_iter()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    need(body == ["contents: read"], || {
        format!("top-level permissions are {body:?}, expected only `contents: read`")
    })
}

/// W-5: one run per tag, never cancelled.
fn w5(text: &str) -> Result<(), String> {
    let body: Vec<&str> = section(text, "concurrency")?
        .into_iter()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let expected = [
        "group: release-${{ github.event_name == 'push' && github.ref || github.run_id }}",
        "cancel-in-progress: false",
    ];
    need(body == expected, || format!("concurrency is {body:?}"))
}

/// W-6: the four jobs, with their `needs`, `if` and runner (contract §3).
fn w6(text: &str) -> Result<(), String> {
    let all = jobs(text)?;
    let mut names: Vec<&str> = all.iter().map(|job| job.name.as_str()).collect();
    names.sort_unstable();
    need(names == ["build", "gates", "guard", "publish"], || {
        format!("jobs are {names:?}, expected guard, gates, build, publish")
    })?;
    let (guard, gates) = (job(&all, "guard")?, job(&all, "gates")?);
    let (build, publish) = (job(&all, "build")?, job(&all, "publish")?);
    need(
        !guard
            .lines
            .iter()
            .any(|line| line.starts_with("    needs:")),
        || "guard has `needs`".into(),
    )?;
    let publish_if = "    if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')";
    let table = [
        (guard, "    runs-on: ubuntu-latest"),
        (gates, "    needs: guard"),
        (gates, "    uses: ./.github/workflows/ci.yml"),
        (build, "    needs: guard"),
        (build, "    runs-on: ${{ matrix.os }}"),
        (publish, "    needs: [guard, gates, build]"),
        (publish, publish_if),
        (publish, "    runs-on: ubuntu-latest"),
    ];
    for (job, line) in table {
        need(job.has(line), || {
            format!("job `{}` lacks `{}`", job.name, line.trim())
        })?;
    }
    Ok(())
}

/// W-7: only `publish` declares permissions, and they are `contents: write` alone.
fn w7(text: &str) -> Result<(), String> {
    for job in jobs(text)? {
        let at = job
            .lines
            .iter()
            .position(|line| line.trim_end() == "    permissions:");
        match (job.name.as_str(), at) {
            ("publish", Some(at)) => {
                let block: Vec<&str> = job.lines[at + 1..]
                    .iter()
                    .map(String::as_str)
                    .take_while(|line| line.starts_with("      "))
                    .collect();
                need(block == ["      contents: write"], || {
                    format!("publish permissions are {block:?}, expected only `contents: write`")
                })?;
            }
            ("publish", None) => return Err("publish declares no permissions".into()),
            (name, Some(_)) => return Err(format!("job `{name}` declares permissions")),
            (_, None) => {}
        }
    }
    Ok(())
}

/// W-8: `guard` exposes the version read by its `version` step.
fn w8(text: &str) -> Result<(), String> {
    let all = jobs(text)?;
    let guard = job(&all, "guard")?;
    need(guard.has("    outputs:"), || {
        "guard has no `outputs:`".into()
    })?;
    need(
        guard.has("      version: ${{ steps.version.outputs.version }}"),
        || "guard `outputs.version` is not `steps.version.outputs.version`".into(),
    )?;
    need(
        guard
            .steps()
            .iter()
            .any(|step| step.starts_with("      - id: version")),
        || "guard has no step with `id: version`".into(),
    )
}

// ---- Guard and build (T012) ----

/// W-9: `guard` installs no toolchain.
fn w9(text: &str) -> Result<(), String> {
    let all = jobs(text)?;
    let guard = job(&all, "guard")?.text();
    for forbidden in ["mise-action", "cargo", "rustup"] {
        need(!guard.contains(forbidden), || {
            format!("guard mentions `{forbidden}`")
        })?;
    }
    Ok(())
}

/// W-11: the four targets with their runners, `fail-fast: false`, and the build environment.
fn w11(text: &str) -> Result<(), String> {
    let all = jobs(text)?;
    let build = job(&all, "build")?;
    need(build.has("      fail-fast: false"), || {
        "build `strategy.fail-fast` is not false".into()
    })?;
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut target: Option<String> = None;
    for line in build.head() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("- target: ") {
            target = Some(value.to_string());
        } else if let (Some(value), Some(target)) = (line.strip_prefix("os: "), target.take()) {
            pairs.push((target, value.to_string()));
        }
    }
    pairs.sort();
    let mut expected: Vec<(String, String)> = [
        ("x86_64-unknown-linux-gnu", "ubuntu-latest"),
        ("aarch64-unknown-linux-gnu", "ubuntu-24.04-arm"),
        ("aarch64-apple-darwin", "macos-latest"),
        ("x86_64-apple-darwin", "macos-latest"),
    ]
    .map(|(target, os)| (target.to_string(), os.to_string()))
    .to_vec();
    expected.sort();
    need(pairs == expected, || format!("matrix pairs are {pairs:?}"))?;
    for line in [
        "      TARGET: ${{ matrix.target }}",
        "      VERSION: ${{ needs.guard.outputs.version }}",
    ] {
        need(build.has(line), || format!("build lacks `{}`", line.trim()))?;
    }
    Ok(())
}

/// W-12: the build steps run in the order of contract §4, with `--locked --target`.
fn w12(text: &str) -> Result<(), String> {
    let all = jobs(text)?;
    let steps = job(&all, "build")?.steps();
    let mise = step_with(&steps, "uses: jdx/mise-action@")?;
    let rustup = step_with(&steps, "rustup target add --toolchain")?;
    let rosetta = step_with(&steps, "softwareupdate --install-rosetta")?;
    let cargo = step_with(&steps, "cargo build")?;
    let check = step_with(&steps, "scripts/release/check-binary.sh")?;
    let package = step_with(&steps, "scripts/release/package.sh")?;
    let upload = step_with(&steps, "uses: actions/upload-artifact@")?;
    need(
        mise < rustup
            && rustup < cargo
            && rosetta < cargo
            && cargo < check
            && check < package
            && package < upload,
        || {
            "build steps are not in the order mise, rustup, rosetta, cargo, check-binary, package, upload".into()
        },
    )?;
    let wanted = [
        (cargo, "--release"),
        (cargo, "--locked"),
        (cargo, "--target \"$TARGET\""),
        (rosetta, "if: matrix.target == 'x86_64-apple-darwin'"),
        (upload, "name: oxherd-${{ matrix.target }}"),
        (upload, "path: dist/*"),
        (upload, "if-no-files-found: error"),
    ];
    for (at, needle) in wanted {
        need(steps[at].contains(needle), || {
            format!("build step {} lacks `{needle}`", at + 1)
        })?;
    }
    Ok(())
}

// ---- Tag guard (T025) ----

/// W-10: the guard step runs `version-guard.sh` on tag pushes only, and no other `guard` step is conditional on
/// the event.
fn w10(text: &str) -> Result<(), String> {
    let all = jobs(text)?;
    let steps = job(&all, "guard")?.steps();
    let on_push: Vec<usize> = steps
        .iter()
        .enumerate()
        .filter(|(_, step)| {
            step.lines()
                .any(|line| line.trim() == "if: github.event_name == 'push'")
        })
        .map(|(at, _)| at)
        .collect();
    need(on_push.len() == 1, || {
        format!(
            "guard has {} steps with `if: github.event_name == 'push'`, expected 1",
            on_push.len()
        )
    })?;
    let guard = on_push[0];
    need(
        steps[guard].contains("run: sh scripts/release/version-guard.sh \"$GITHUB_REF_NAME\""),
        || "the conditional guard step does not run `version-guard.sh \"$GITHUB_REF_NAME\"`".into(),
    )?;
    let version = step_with(&steps, "id: version")?;
    need(version < guard, || {
        "the guard compare step comes before the `version` step".into()
    })
}

/// W-1, glob part: the tag trigger is the single glob `v*`.
fn w1_glob(text: &str) -> Result<(), String> {
    let on = section(text, "on")?;
    let tags: Vec<&str> = on
        .iter()
        .map(|line| line.trim())
        .filter(|line| line.starts_with("tags:"))
        .collect();
    need(tags == ["tags: ['v*']"], || {
        format!("tag trigger is {tags:?}, expected only `tags: ['v*']`")
    })
}

// ---- Dry run (T028) ----

/// W-2: `workflow_dispatch` is present with no inputs.
fn w2(text: &str) -> Result<(), String> {
    let on = section(text, "on")?;
    let at = on
        .iter()
        .position(|line| line.trim_end() == "  workflow_dispatch:")
        .ok_or("`on.workflow_dispatch` is missing")?;
    let children: Vec<&str> = on[at + 1..]
        .iter()
        .copied()
        .take_while(|line| line.is_empty() || line.starts_with("    "))
        .filter(|line| !line.trim().is_empty())
        .collect();
    need(children.is_empty(), || {
        format!("`workflow_dispatch` has children: {children:?}")
    })?;
    need(!on.iter().any(|line| line.contains("inputs")), || {
        "`on` declares inputs".into()
    })
}

/// A manual start runs the gates and the builds, keeps the files, and publishes nothing.
fn dry_run(text: &str) -> Result<(), String> {
    let all = jobs(text)?;
    let publish = job(&all, "publish")?;
    need(
        publish.head().iter().any(|line| {
            line.starts_with("    if:") && line.contains("github.event_name == 'push'")
        }),
        || "publish `if` does not require `github.event_name == 'push'`".into(),
    )?;
    for other in all.iter().filter(|job| job.name != "publish") {
        need(
            !other.head().iter().any(|line| line.starts_with("    if:")),
            || {
                format!(
                    "job `{}` has an `if`, so a manual start may skip it",
                    other.name
                )
            },
        )?;
        need(!other.text().contains("gh release"), || {
            format!("job `{}` runs `gh release`", other.name)
        })?;
    }
    let build = job(&all, "build")?;
    let steps = build.steps();
    let upload = step_with(&steps, "uses: actions/upload-artifact@")?;
    need(steps[upload].contains("if-no-files-found: error"), || {
        "the build upload does not fail on missing files".into()
    })?;
    let concurrency = section(text, "concurrency")?;
    need(
        concurrency
            .iter()
            .any(|line| line.trim().starts_with("group:") && line.contains("|| github.run_id")),
        || "the concurrency group has no `github.run_id` fallback".into(),
    )
}

// ---- Publish, tags, pinning (T013) ----

/// W-13: `publish` makes a draft, keeps existing notes, marks pre-releases, replaces files, then publishes.
fn w13(text: &str) -> Result<(), String> {
    let all = jobs(text)?;
    let publish = job(&all, "publish")?.text();
    for flag in [
        "--generate-notes",
        "--verify-tag",
        "--prerelease",
        "--clobber",
        "--draft=false",
        "--title",
    ] {
        need(publish.contains(flag), || format!("publish lacks `{flag}`"))?;
    }
    need(
        publish.split_whitespace().any(|token| token == "--draft"),
        || "publish lacks `--draft`".into(),
    )?;
    need(!publish.contains("--notes"), || {
        "publish holds `--notes`, which would change the notes of an existing release".into()
    })
}

/// W-14: no step creates or pushes a tag.
fn w14(text: &str) -> Result<(), String> {
    for forbidden in ["git tag", "git push"] {
        need(!text.contains(forbidden), || {
            format!("the workflow holds `{forbidden}`")
        })?;
    }
    Ok(())
}

/// `owner/repo@vN` or `owner/repo@<40 hex>`: the pattern `^[\w.-]+/[\w.-]+@(v\d+|[0-9a-f]{40})$`.
fn is_pinned(value: &str) -> bool {
    let Some((repo, rev)) = value.split_once('@') else {
        return false;
    };
    let Some((owner, name)) = repo.split_once('/') else {
        return false;
    };
    let word = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    };
    let major = rev
        .strip_prefix('v')
        .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()));
    let sha = rev.len() == 40 && rev.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
    word(owner) && word(name) && (major || sha)
}

/// W-15: every `uses:` is a local path or pinned.
fn w15(text: &str) -> Result<(), String> {
    for line in text.lines() {
        let line = line.trim_start().trim_start_matches("- ");
        if let Some(value) = line.strip_prefix("uses:") {
            let value = value.trim().trim_matches(['"', '\'']);
            need(value.starts_with("./") || is_pinned(value), || {
                format!("`uses: {value}` is neither local nor pinned")
            })?;
        }
    }
    Ok(())
}

#[test]
fn pinned_references_are_recognised() {
    for good in [
        "actions/checkout@v4",
        "jdx/mise-action@v2",
        "actions/checkout@0123456789abcdef0123456789abcdef01234567",
    ] {
        assert!(is_pinned(good), "{good}");
    }
    for bad in [
        "actions/checkout",
        "actions/checkout@main",
        "actions/checkout@v",
        "actions/checkout@v4.1",
        "actions/checkout@0123456789ABCDEF0123456789ABCDEF01234567",
        "actions/checkout@0123456789abcdef",
        "a/b/c@v1",
        "checkout@v4",
        "../ci.yml",
    ] {
        assert!(!is_pinned(bad), "{bad}");
    }
}

// ---- Rules on the real files, and on broken copies (T014) ----

struct Case {
    id: &'static str,
    file: &'static str,
    rule: Rule,
    /// (from, to) pairs: each is applied alone to the real file and the rule must then fail.
    mutations: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case {
        id: "W-1",
        file: RELEASE,
        rule: w1,
        mutations: &[
            ("tags: ['v*']", "tags: ['*']"),
            (
                "  push:\n    tags: ['v*']",
                "  push:\n    branches: [main]\n    tags: ['v*']",
            ),
            ("on:\n  push:", "on:\n  pull_request:\n  push:"),
        ],
    },
    Case {
        id: "W-2",
        file: RELEASE,
        rule: w2,
        mutations: &[
            ("  workflow_dispatch:\n", ""),
            (
                "  workflow_dispatch:\n",
                "  workflow_dispatch:\n    inputs:\n      dry: {}\n",
            ),
        ],
    },
    Case {
        id: "dry run",
        file: RELEASE,
        rule: dry_run,
        mutations: &[
            (
                "if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')",
                "if: always()",
            ),
            (
                "    if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')\n",
                "",
            ),
            (
                "    runs-on: ${{ matrix.os }}\n",
                "    runs-on: ${{ matrix.os }}\n    if: github.event_name == 'push'\n",
            ),
            (
                "run: cargo build --release",
                "run: gh release view x && cargo build --release",
            ),
            ("if-no-files-found: error", "if-no-files-found: warn"),
            ("|| github.run_id", "|| github.ref"),
        ],
    },
    Case {
        id: "W-3",
        file: CI,
        rule: w3,
        mutations: &[
            ("  workflow_call:\n", ""),
            ("  pull_request:\n", ""),
            (
                "      - run: cargo build --release",
                "      - run: cargo build",
            ),
        ],
    },
    Case {
        id: "W-4",
        file: RELEASE,
        rule: w4,
        mutations: &[
            (
                "permissions:\n  contents: read\n\nconcurrency:",
                "permissions:\n  contents: write\n\nconcurrency:",
            ),
            (
                "permissions:\n  contents: read\n",
                "permissions:\n  contents: read\n  id-token: write\n",
            ),
        ],
    },
    Case {
        id: "W-5",
        file: RELEASE,
        rule: w5,
        mutations: &[
            ("cancel-in-progress: false", "cancel-in-progress: true"),
            (
                "github.event_name == 'push' && github.ref || github.run_id",
                "github.ref",
            ),
        ],
    },
    Case {
        id: "W-6",
        file: RELEASE,
        rule: w6,
        mutations: &[
            (
                "  publish:\n",
                "  extra:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo extra\n\n  publish:\n",
            ),
            ("needs: [guard, gates, build]", "needs: [guard, build]"),
            ("    needs: guard\n    uses:", "    uses:"),
            (
                "if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')",
                "if: always()",
            ),
            (
                "    runs-on: ${{ matrix.os }}",
                "    runs-on: ubuntu-latest",
            ),
        ],
    },
    Case {
        id: "W-7",
        file: RELEASE,
        rule: w7,
        mutations: &[
            (
                "    permissions:\n      contents: write\n",
                "    permissions:\n      contents: write\n      id-token: write\n",
            ),
            ("    permissions:\n      contents: write\n", ""),
            (
                "  guard:\n    runs-on: ubuntu-latest\n",
                "  guard:\n    runs-on: ubuntu-latest\n    permissions:\n      contents: write\n",
            ),
        ],
    },
    Case {
        id: "W-8",
        file: RELEASE,
        rule: w8,
        mutations: &[
            (
                "version: ${{ steps.version.outputs.version }}",
                "version: ${{ steps.other.outputs.version }}",
            ),
            ("    outputs:\n", ""),
            ("      - id: version\n", "      - id: other\n"),
        ],
    },
    Case {
        id: "W-9",
        file: RELEASE,
        rule: w9,
        mutations: &[(
            "      - uses: actions/checkout@v4\n      - id: version",
            "      - uses: actions/checkout@v4\n      - uses: jdx/mise-action@v2\n      - id: version",
        )],
    },
    Case {
        id: "W-1 glob",
        file: RELEASE,
        rule: w1_glob,
        mutations: &[
            ("tags: ['v*']", "tags: ['v*', 'release-*']"),
            ("tags: ['v*']", "tags: ['v[0-9]*']"),
            ("tags: ['v*']", "tags: ['v**']"),
            ("    tags: ['v*']\n", ""),
        ],
    },
    Case {
        id: "W-10",
        file: RELEASE,
        rule: w10,
        mutations: &[
            (
                "        if: github.event_name == 'push'\n        run: sh scripts/release/version-guard.sh",
                "        run: sh scripts/release/version-guard.sh",
            ),
            (
                "        if: github.event_name == 'push'\n        run: sh scripts/release/version-guard.sh",
                "        if: always()\n        run: sh scripts/release/version-guard.sh",
            ),
            (
                "scripts/release/version-guard.sh \"$GITHUB_REF_NAME\"",
                "scripts/release/version.sh",
            ),
            (
                "      - id: version\n",
                "      - name: Extra\n        if: github.event_name == 'push'\n        run: echo extra\n      - id: version\n",
            ),
            (
                "      - id: version\n",
                "      - id: version\n        if: github.event_name == 'push'\n",
            ),
        ],
    },
    Case {
        id: "W-11",
        file: RELEASE,
        rule: w11,
        mutations: &[
            ("fail-fast: false", "fail-fast: true"),
            (
                "          - target: aarch64-apple-darwin\n            os: macos-latest\n",
                "",
            ),
            ("os: ubuntu-24.04-arm", "os: ubuntu-latest"),
            (
                "      TARGET: ${{ matrix.target }}",
                "      TARGET: x86_64-unknown-linux-gnu",
            ),
        ],
    },
    Case {
        id: "W-12",
        file: RELEASE,
        rule: w12,
        mutations: &[
            ("--locked ", ""),
            (" --target \"$TARGET\"", ""),
            ("      - uses: jdx/mise-action@v2\n", ""),
            // check-binary after package
            (
                "      - name: Check the binary\n",
                "      - name: Package early\n        run: sh scripts/release/package.sh \"target/$TARGET/release/oxherd\" \"$VERSION\" \"$TARGET\" dist\n      - name: Check the binary\n",
            ),
            // upload before package
            (
                "      - name: Package\n",
                "      - uses: actions/upload-artifact@v4\n        with:\n          name: early\n      - name: Package\n",
            ),
            (
                "if: matrix.target == 'x86_64-apple-darwin'",
                "if: matrix.target == 'aarch64-apple-darwin'",
            ),
            ("name: oxherd-${{ matrix.target }}", "name: oxherd"),
            ("if-no-files-found: error", "if-no-files-found: warn"),
        ],
    },
    Case {
        id: "W-13",
        file: RELEASE,
        rule: w13,
        mutations: &[
            ("--generate-notes ", "--notes release "),
            ("--draft --verify-tag", "--verify-tag"),
            ("--verify-tag ", ""),
            ("prerelease=\"--prerelease\"", "prerelease=\"\""),
            ("--clobber", ""),
            ("--draft=false", "--draft=true"),
            ("--title ", ""),
        ],
    },
    Case {
        id: "W-14",
        file: RELEASE,
        rule: w14,
        mutations: &[
            (
                "run: gh release upload",
                "run: git push origin HEAD && gh release upload",
            ),
            (
                "run: gh release edit",
                "run: git tag extra && gh release edit",
            ),
        ],
    },
    Case {
        id: "W-15",
        file: RELEASE,
        rule: w15,
        mutations: &[
            ("actions/checkout@v4", "actions/checkout@main"),
            ("actions/upload-artifact@v4", "actions/upload-artifact"),
            ("uses: ./.github/workflows/ci.yml", "uses: ../ci.yml"),
        ],
    },
];

#[test]
fn every_rule_holds_on_the_workflow_files() {
    let failures: Vec<String> = CASES
        .iter()
        .filter_map(|case| {
            let text = strip_comments(&read(case.file));
            (case.rule)(&text)
                .err()
                .map(|err| format!("{}: {err}", case.id))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "rules failed on the real files:\n{}",
        failures.join("\n")
    );
}

#[test]
fn every_rule_fails_on_a_broken_copy() {
    for case in CASES {
        assert!(
            !case.mutations.is_empty(),
            "{} has no mutation case",
            case.id
        );
        let real = read(case.file);
        for (from, to) in case.mutations {
            let broken = strip_comments(&mutate(&real, from, to));
            assert!(
                (case.rule)(&broken).is_err(),
                "{} accepted a copy where {from:?} became {to:?}",
                case.id
            );
        }
    }
}
