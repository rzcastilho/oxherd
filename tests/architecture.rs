#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Source-level architecture guards (R-13, R-18, W-01, W-14, W-17). They read `src/` and `Cargo.toml` as text and
//! ignore `//` comments, so a doc line may name a forbidden item without tripping a guard.

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Every `src/**/*.rs` file as (path relative to `src/`, code with `//` comments removed).
fn sources() -> Vec<(String, String)> {
    let src = root().join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(!files.is_empty(), "no source files found under {src:?}");
    files
        .into_iter()
        .map(|path| {
            let rel = path
                .strip_prefix(&src)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let code = strip_line_comments(&fs::read_to_string(&path).unwrap());
            (rel, code)
        })
        .collect()
}

/// Like `sources()`, but each file is cut at its `#[cfg(test)]` module (always last in this
/// crate), so test fixtures that delete files do not count as production behavior.
fn production_sources() -> Vec<(String, String)> {
    sources()
        .into_iter()
        .map(|(rel, code)| {
            let end = code.find("#[cfg(test)]").unwrap_or(code.len());
            (rel, code[..end].to_string())
        })
        .collect()
}

fn strip_line_comments(text: &str) -> String {
    text.lines()
        .map(|line| line.find("//").map_or(line, |at| &line[..at]))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Files (relative to `src/`) whose code contains `needle`.
fn files_containing(needle: &str) -> Vec<String> {
    sources()
        .into_iter()
        .filter(|(_, code)| code.contains(needle))
        .map(|(rel, _)| rel)
        .collect()
}

fn assert_only_in(needle: &str, allowed: &str) {
    let found = files_containing(needle);
    assert!(
        found.iter().all(|file| file == allowed),
        "`{needle}` may appear only in src/{allowed}, found in: {found:?}"
    );
}

/// Like [`assert_only_in`], for a whole directory: every file under `src/<dir>/`.
fn assert_only_under(needle: &str, dir: &str) {
    let found = files_containing(needle);
    assert!(
        found.iter().all(|file| is_under(file, dir)),
        "`{needle}` may appear only under src/{dir}/, found in: {found:?}"
    );
}

/// Whether `file` (relative to `src/`) is inside the directory `dir`.
fn is_under(file: &str, dir: &str) -> bool {
    Path::new(file).starts_with(dir)
}

/// True when `word` occurs in `code` as a whole identifier (not part of a longer one).
fn contains_word(code: &str, word: &str) -> bool {
    let is_ident = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(word).any(|(at, _)| {
        let before = code[..at].chars().next_back();
        let after = code[at + word.len()..].chars().next();
        !before.is_some_and(is_ident) && !after.is_some_and(is_ident)
    })
}

#[test]
fn processes_are_spawned_only_in_process_rs() {
    assert_only_in("Command::new", "process.rs");
}

#[test]
fn tmux_is_named_only_under_session_host() {
    assert_only_under("\"tmux\"", "session_host");
}

#[test]
fn git_is_named_only_under_workspace() {
    assert_only_under("\"git\"", "workspace");
}

/// Git subcommands that no flow may run (FR-019, git-gateway.md "Forbidden in every flow").
const FORBIDDEN_GIT_OPS: [&str; 12] = [
    "commit",
    "merge",
    "rebase",
    "push",
    "pull",
    "fetch",
    "stash",
    "reset",
    "prune",
    "clean",
    "checkout",
    "submodule",
];

#[test]
fn workspace_never_names_forbidden_git_ops() {
    for (rel, code) in production_sources() {
        if !is_under(&rel, "workspace") {
            continue;
        }
        for op in FORBIDDEN_GIT_OPS {
            let literal = format!("\"{op}\"");
            assert!(
                !code.contains(&literal),
                "`{literal}` must not appear in src/{rel}"
            );
        }
    }
}

#[test]
fn no_network_code_in_src() {
    for forbidden in ["std::net", "TcpListener", "UdpSocket", "UnixListener"] {
        let found = files_containing(forbidden);
        assert!(found.is_empty(), "`{forbidden}` found in: {found:?}");
    }
}

#[test]
fn dependencies_are_exactly_the_planned_set() {
    let manifest = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    let mut in_dependencies = false;
    let mut names = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_dependencies = line == "[dependencies]";
        } else if in_dependencies && !line.is_empty() && !line.starts_with('#') {
            let (name, _) = line.split_once('=').expect("a `name = value` line");
            names.push(name.trim().to_string());
        }
    }
    names.sort();
    assert_eq!(names, ["ratatui", "rustix", "serde", "serde_json"]);
}

#[test]
fn target_os_cfg_is_only_in_platform_rs() {
    assert_only_in("cfg(target_os", "platform.rs");
}

/// A Detach key becomes a tmux key name in one place (016 key-identity §4, session-host-detach
/// §2): `tmux_key_name` and its `C-`, `M-`, and `S-` prefixes are written only in
/// `session_host/config.rs`, so `ui/keys.rs` and `ui/bindings_screen.rs` stay free of tmux.
#[test]
fn tmux_key_names_are_written_only_in_session_host_config() {
    for needle in ["tmux_key_name", "\"C-\"", "\"M-\"", "\"S-\""] {
        assert_only_in(needle, "session_host/config.rs");
    }
    // The file itself must write them, so the guard cannot pass on an empty match.
    assert_eq!(
        files_containing("tmux_key_name"),
        ["session_host/config.rs"],
        "`tmux_key_name` must be defined in src/session_host/config.rs"
    );
}

#[test]
fn no_unsafe_in_src() {
    let found: Vec<String> = sources()
        .into_iter()
        .filter(|(_, code)| contains_word(code, "unsafe"))
        .map(|(rel, _)| rel)
        .collect();
    assert!(found.is_empty(), "`unsafe` found in: {found:?}");
}

#[test]
fn files_are_deleted_only_under_src_store_and_workspace_fs() {
    for call in ["remove_file", "remove_dir_all", "remove_dir"] {
        let found: Vec<String> = production_sources()
            .into_iter()
            .filter(|(_, code)| contains_word(code, call))
            .map(|(rel, _)| rel)
            .filter(|rel| !rel.starts_with("store/") && rel != "workspace/fs.rs")
            .collect();
        assert!(
            found.is_empty(),
            "`{call}` may appear only under src/store/ and in src/workspace/fs.rs, found in: {found:?}"
        );
    }
}

/// Detection reads only the screens the host hands over (L-05, L-08, FR-007): no file, environment,
/// or tool-configuration access in `src/adapters/` and `src/status/`. That no input is sent from
/// there is part of [`input_is_sent_only_by_session_host_send`] (007 Q-03).
#[test]
fn detection_reads_only_screens() {
    for (rel, code) in production_sources() {
        if !is_under(&rel, "adapters") && !is_under(&rel, "status") {
            continue;
        }
        for forbidden in ["std::fs", "std::env"] {
            assert!(
                !code.contains(forbidden),
                "`{forbidden}` must not appear in production code of src/{rel}"
            );
        }
        for word in ["File", "read_to_string"] {
            assert!(
                !contains_word(&code, word),
                "`{word}` must not appear in production code of src/{rel}"
            );
        }
    }
}

/// Input reaches a pane in one audited file (007 Q-03, constitution III): the tmux commands that
/// write input appear in `src/` only in `src/session_host/send.rs`, test modules included.
#[test]
fn input_is_sent_only_by_session_host_send() {
    for command in ["send-keys", "paste-buffer", "load-buffer", "delete-buffer"] {
        assert_only_in(command, "session_host/send.rs");
    }
    // The file itself must exist and use them, so the guard cannot pass on an empty tree.
    for command in ["send-keys", "paste-buffer", "load-buffer", "delete-buffer"] {
        assert_eq!(
            files_containing(command),
            ["session_host/send.rs"],
            "`{command}` must be named in src/session_host/send.rs"
        );
    }
}

/// The tool names are known only to the adapters and to `ToolId` (L-05, FR-008). The one other
/// place is the usage text of `ctl spawn --tool <claude|antigravity>` in `src/control/args.rs`
/// (feature 022, contracts/cli.md §3), which lists the values a user may type.
#[test]
fn adapters_named_only_where_allowed() {
    for (rel, code) in production_sources() {
        if is_under(&rel, "adapters")
            || rel == "sessions/mod.rs"
            || rel == "ui/testing.rs"
            || rel == "control/args.rs"
        {
            continue;
        }
        for word in ["ClaudeCode", "Antigravity", "claude_code", "antigravity"] {
            assert!(
                !contains_word(&code, word),
                "`{word}` may appear only under src/adapters/ and in src/sessions/mod.rs, found in src/{rel}"
            );
        }
    }
}

/// The status mode is an adapter concern (FR-016): production code outside `src/adapters/` never
/// names it. Test modules may, so this scans production sources only.
#[test]
fn status_mode_named_only_in_adapters() {
    for (rel, code) in production_sources() {
        if is_under(&rel, "adapters") {
            continue;
        }
        for word in ["StatusMode", "SHIPPED_MODE"] {
            assert!(
                !contains_word(&code, word),
                "`{word}` may appear in production code only under src/adapters/, found in src/{rel}"
            );
        }
    }
}

/// The bell byte is written in one place (FR-020, B-11): production code spells BEL only in
/// `ui/terminal.rs`. `status/sanitize.rs` also names it, but to recognise it as the end of a
/// terminal string while cleaning captured screens; it writes nothing.
#[test]
fn bell_byte_written_only_in_ui_terminal() {
    let spellings = ["0x07", "\\x07", "\\u{7}", "\\u{07}", "\\u{007}"];
    for (rel, code) in production_sources() {
        if rel == "ui/terminal.rs" || rel == "status/sanitize.rs" {
            continue;
        }
        for spelling in spellings {
            assert!(
                !code.contains(spelling),
                "the BEL byte (`{spelling}`) may be written only in src/ui/terminal.rs, found in src/{rel}"
            );
        }
    }
    let terminal = production_sources()
        .into_iter()
        .find(|(rel, _)| rel == "ui/terminal.rs")
        .unwrap()
        .1;
    assert!(
        terminal.contains("0x07"),
        "src/ui/terminal.rs no longer writes the BEL byte"
    );
}

/// The mouse-reporting modes are written in one place (FR-010, contracts/terminal-mouse.md §1):
/// production code spells `?1000` and `?1006` only in `ui/terminal.rs`, and no other mouse mode
/// (`?1002`, `?1003`, `?1005`, `?1015`) appears anywhere in `src/`.
#[test]
fn mouse_sequences_written_only_in_ui_terminal() {
    let written = ["?1000", "?1006"];
    let never = ["?1002", "?1003", "?1005", "?1015"];
    for (rel, code) in production_sources() {
        for mode in never {
            assert!(
                !code.contains(mode),
                "the mouse mode `{mode}` is never requested, found in src/{rel}"
            );
        }
        if rel == "ui/terminal.rs" {
            continue;
        }
        for mode in written {
            assert!(
                !code.contains(mode),
                "the mouse mode `{mode}` may be written only in src/ui/terminal.rs, found in src/{rel}"
            );
        }
    }
    let terminal = production_sources()
        .into_iter()
        .find(|(rel, _)| rel == "ui/terminal.rs")
        .unwrap()
        .1;
    for mode in written {
        assert!(
            terminal.contains(mode),
            "src/ui/terminal.rs no longer writes the mouse mode `{mode}`"
        );
    }
}

/// The activity log cannot hold prompt text, a screen, a preview, or a host failure message
/// (R-03, FR-006, FR-007): production code under `src/activity/` never names their types.
#[test]
fn activity_never_names_prompt_or_screen_types() {
    let mut scanned = 0;
    for (rel, code) in production_sources() {
        if !is_under(&rel, "activity") {
            continue;
        }
        scanned += 1;
        for word in ["PromptText", "Screen", "Preview", "HostFailure"] {
            assert!(
                !contains_word(&code, word),
                "`{word}` must not appear in production code of src/{rel}"
            );
        }
    }
    assert!(scanned > 0, "no source files found under src/activity/");
}

/// The log file name has one home (FR-015, plan.md Complexity Tracking): production code names the
/// literal `"activity.log"` only in `src/activity/file.rs`.
#[test]
fn activity_log_named_only_in_activity() {
    let found: Vec<String> = production_sources()
        .into_iter()
        .filter(|(_, code)| code.contains("\"activity.log\""))
        .map(|(rel, _)| rel)
        .collect();
    assert_eq!(
        found,
        ["activity/file.rs"],
        "`\"activity.log\"` may appear in production code only in src/activity/file.rs"
    );
}

/// The diagnostics view cannot show a secret or agent output (spec 015 FR-012, contracts/
/// diagnostics-sources.md §6): production code of `src/diagnostics.rs` reads no environment value,
/// no host failure detail, no screen or prompt, and no file content.
const DIAGNOSTICS_FORBIDDEN: [&str; 9] = [
    "env::var",
    "vars_os",
    ".detail",
    "Screens",
    "ScreenText",
    "PromptText",
    "final_output",
    "capture",
    "read_to_string",
];

/// The forbidden items that `code` names.
fn diagnostics_violations(code: &str) -> Vec<&'static str> {
    DIAGNOSTICS_FORBIDDEN
        .into_iter()
        .filter(|item| code.contains(item))
        .collect()
}

#[test]
fn diagnostics_reads_no_secrets_or_output() {
    let production = production_sources();
    let (_, code) = production
        .iter()
        .find(|(rel, _)| rel == "diagnostics.rs")
        .expect("src/diagnostics.rs exists");
    assert_eq!(
        diagnostics_violations(code),
        Vec::<&str>::new(),
        "production code of src/diagnostics.rs must not read secrets or agent output"
    );
}

/// `file:line` of every line of `code` that holds `needle`.
fn lines_containing(rel: &str, code: &str, needle: &str) -> Vec<String> {
    code.lines()
        .enumerate()
        .filter(|(_, line)| line.contains(needle))
        .map(|(at, _)| format!("src/{rel}:{}", at + 1))
        .collect()
}

/// Production code outside `allowed` that holds `needle`, as `file:line`.
fn production_violations(needle: &str, allowed: &str) -> Vec<String> {
    production_sources()
        .into_iter()
        .filter(|(rel, _)| rel != allowed)
        .flat_map(|(rel, code)| lines_containing(&rel, &code, needle))
        .collect()
}

/// The branch name has one home (019 FR-020): production code spells the prefix `oxherd/` only in
/// `src/workspace/mod.rs`, so no second place can format a branch.
#[test]
fn branch_prefix_spelled_only_in_workspace_mod() {
    let found = production_violations("oxherd/", "workspace/mod.rs");
    assert!(
        found.is_empty(),
        "`oxherd/` may appear in production code only in src/workspace/mod.rs, found at: {found:?}"
    );
}

/// The folder that holds everything of oxherd's own is named in one place (019 FR-020): production
/// code spells `".oxherd"` only in `src/platform.rs`.
#[test]
fn oxherd_home_named_only_in_platform() {
    let found = production_violations("\".oxherd\"", "platform.rs");
    assert!(
        found.is_empty(),
        "`\".oxherd\"` may appear in production code only in src/platform.rs, found at: {found:?}"
    );
}

/// Process arguments are read once, in `src/main.rs`, before anything touches the disk (feature 021
/// FR-013, research CR-01): the rest of the crate receives them as a parsed value.
#[test]
fn process_arguments_are_read_only_in_main() {
    for needle in ["args_os", "env::args"] {
        let found = production_violations(needle, "main.rs");
        assert!(
            found.is_empty(),
            "`{needle}` may appear in production code only in src/main.rs, found at: {found:?}"
        );
    }
}

/// The control folders are named in one place (feature 021 plan Constraints): production code spells
/// `"control"`, `"requests"` and `"responses"` only in `src/store/mod.rs`, where `StateLocation::new`
/// joins them onto the oxherd folder.
#[test]
fn control_paths_are_joined_only_in_state_location() {
    for needle in ["\"control\"", "\"requests\"", "\"responses\""] {
        let found = production_violations(needle, "store/mod.rs");
        assert!(
            found.is_empty(),
            "`{needle}` may appear in production code only in src/store/mod.rs, found at: {found:?}"
        );
    }
}

/// The main session's host name has one home (feature 023 research MS-02, MS-20): production code
/// spells `oxherd-main` only in `src/session_host/mod.rs`, where `MAIN_HANDLE` and `Handle::main`
/// are; every other place asks for `Handle::main()`.
#[test]
fn main_handle_spelled_only_in_session_host_mod() {
    let found = production_violations("oxherd-main", "session_host/mod.rs");
    assert!(
        found.is_empty(),
        "`oxherd-main` may appear in production code only in src/session_host/mod.rs, found at: {found:?}"
    );
    // The one home does spell it, so the guard is not passing for want of a match. The scanner
    // cuts that file at its first `#[cfg(test)]`, which is above the constant, so it is read whole.
    let home = fs::read_to_string(root().join("src/session_host/mod.rs")).unwrap();
    assert!(home.contains("pub const MAIN_HANDLE: &str = \"oxherd-main\";"));
}

#[test]
fn scanner_helpers_behave() {
    assert_eq!(strip_line_comments("a // b\nc"), "a \nc");
    assert!(contains_word("unsafe { x }", "unsafe"));
    assert!(contains_word("pub unsafe fn f()", "unsafe"));
    assert!(!contains_word("unsafe_code", "unsafe"));
    assert!(!contains_word("not_unsafe", "unsafe"));
    assert!(contains_word("fs::remove_dir(p)", "remove_dir"));
    assert!(!contains_word("fs::remove_dir_all(p)", "remove_dir"));
    // The activity guard must see each forbidden name, and none inside a longer word.
    for word in ["PromptText", "Screen", "Preview", "HostFailure"] {
        let line = format!("fn f(p: {word})");
        assert!(contains_word(&line, word), "{line}");
        assert!(!contains_word(&format!("fn f(p: {word}Box)"), word));
    }
    // The log-name guard sees the literal in code, and not in a comment, so a violating source
    // fails it.
    let named = "const NAME: &str = \"activity.log\";";
    assert!(strip_line_comments(named).contains("\"activity.log\""));
    assert!(
        strip_line_comments(&format!("{named} // \"activity.log\""))
            .matches("activity.log")
            .count()
            == 1
    );
    assert!(!strip_line_comments("// the \"activity.log\" file").contains("\"activity.log\""));
    // The diagnostics guard sees each forbidden item in code, and not in a comment, so a violating
    // source fails it.
    for item in DIAGNOSTICS_FORBIDDEN {
        let code = format!("fn f() {{ x.{item}(); }}");
        assert_eq!(diagnostics_violations(&strip_line_comments(&code)), [item]);
        let commented = format!("// x.{item}()");
        assert!(diagnostics_violations(&strip_line_comments(&commented)).is_empty());
    }
    assert!(diagnostics_violations("fn gather() {}").is_empty());
    // The branch-prefix and home-folder guards flag a violating source with its `file:line`, and
    // not a mention in a comment or in the file that owns the name.
    let violating = "fn f() {\n    format!(\"oxherd/{name}\")\n}";
    assert_eq!(
        lines_containing("ui/x.rs", &strip_line_comments(violating), "oxherd/"),
        ["src/ui/x.rs:2"]
    );
    let home = "fn g() { dir.join(\".oxherd\") }";
    assert_eq!(
        lines_containing("ui/x.rs", &strip_line_comments(home), "\".oxherd\""),
        ["src/ui/x.rs:1"]
    );
    assert!(
        lines_containing(
            "ui/x.rs",
            &strip_line_comments("// branch oxherd/<name>\n// \".oxherd\""),
            "oxherd/"
        )
        .is_empty()
    );
    // The main-handle guard flags a violating source with its `file:line`, and not a mention in a
    // comment.
    let handle = "fn h() -> Handle {\n    Handle::listed(\"oxherd-main\")\n}";
    assert_eq!(
        lines_containing("ui/x.rs", &strip_line_comments(handle), "oxherd-main"),
        ["src/ui/x.rs:2"]
    );
    assert!(
        lines_containing(
            "ui/x.rs",
            &strip_line_comments("// the oxherd-main session"),
            "oxherd-main"
        )
        .is_empty()
    );
    assert!(is_under("session_host/mod.rs", "session_host"));
    assert!(is_under("session_host/config.rs", "session_host"));
    assert!(!is_under("session_host.rs", "session_host"));
    assert!(!is_under("ui/session_host/x.rs", "session_host"));
    assert!(!is_under("launch.rs", "session_host"));
}

/// Readiness and capabilities are read in three places (contracts/tool-adapter.md §5): the
/// adapters that answer them, `App::observe` and the status mapping in `src/status/mod.rs`, and
/// the prompt delivery in `src/ui/mod.rs`. No other production code asks what a tool can do.
#[test]
fn capabilities_read_only_by_observe_and_delivery() {
    for needle in ["capabilities(", "is_ready("] {
        let found: Vec<String> = production_sources()
            .into_iter()
            .filter(|(_, code)| code.contains(needle))
            .map(|(rel, _)| rel)
            .filter(|rel| {
                !is_under(rel, "adapters") && rel != "status/mod.rs" && rel != "ui/mod.rs"
            })
            .collect();
        assert!(
            found.is_empty(),
            "`{needle}` may appear in production code only under src/adapters/, in src/status/mod.rs, and in src/ui/mod.rs, found in: {found:?}"
        );
    }
}

/// Spec 027 (contracts/architecture-rules.md): the `mouse` option and the one click binding are
/// written only in `session_host/config.rs`; no other file chooses what the mouse does in a pane.
/// `assert_only_in` scans `#[cfg(test)]` modules too, so tests elsewhere use `config::CLICK_KEY`.
#[test]
fn mouse_option_and_click_binding_written_only_in_session_host_config() {
    for needle in [
        "MouseDown1Status",
        "mouse_status_range",
        "\"-g\", \"mouse\"",
    ] {
        assert_only_in(needle, "session_host/config.rs");
        // The file itself must write them, so the guard cannot pass on an empty match.
        assert_eq!(
            files_containing(needle),
            ["session_host/config.rs"],
            "`{needle}` must be written in src/session_host/config.rs"
        );
    }
}
