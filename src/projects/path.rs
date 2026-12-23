//! Turning the text of the add input into a registrable path (contracts/add-project-path.md).

use std::path::PathBuf;

use super::probe::DirProbe;

/// Where `~` and relative paths of the add input resolve to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathContext {
    /// `HOME`, only when non-empty and absolute.
    pub home: Option<PathBuf>,
    /// The directory the process started in.
    pub launch_dir: Option<PathBuf>,
}

/// A directory that can be registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidPath {
    /// Absolute, symlinks resolved, valid UTF-8: what `Project.path` stores.
    pub canonical: String,
    /// `canonical/.git` is a directory or a file.
    pub repository: bool,
}

/// Why the text cannot be registered. The first failing step wins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathError {
    /// Nothing is left after trimming.
    Empty,
    /// The text holds a Unicode Cc character.
    ControlCharacters,
    /// `~` was typed but `HOME` is not usable.
    HomeUnavailable,
    /// A relative path was typed but the launch directory is unknown.
    LaunchDirUnavailable {
        entered: String,
    },
    /// `realpath` failed; `os` is the OS error text.
    Unresolvable {
        attempted: PathBuf,
        os: String,
    },
    NotADirectory {
        canonical: PathBuf,
    },
    /// The directory exists but its entries cannot be read; `os` is the OS error text.
    Unlistable {
        canonical: PathBuf,
        os: String,
    },
    /// The canonical path is not valid UTF-8, so it cannot be stored.
    NotUtf8 {
        lossy: String,
    },
}

impl PathError {
    /// The inline error: the summary line (what failed, what was left unchanged, what to do
    /// next), then the OS message verbatim, one line per line of it.
    pub fn lines(&self) -> Vec<String> {
        let (summary, os) = match self {
            Self::Empty => (
                "No path entered. No project was added. Type a directory path and press Enter, or press Esc to cancel.".to_string(),
                None,
            ),
            Self::ControlCharacters => (
                "The path contains control characters. No project was added. Remove them and press Enter, or press Esc to cancel.".to_string(),
                None,
            ),
            Self::HomeUnavailable => (
                "~ cannot be expanded: HOME is not set to an absolute path. No project was added. Type the full path, or press Esc to cancel.".to_string(),
                None,
            ),
            Self::LaunchDirUnavailable { entered } => (
                format!(
                    "{entered} is a relative path, but the directory oxherd was started from is unavailable. No project was added. Type an absolute path, or press Esc to cancel."
                ),
                None,
            ),
            Self::Unresolvable { attempted, os } => (
                format!(
                    "Cannot open {}. No project was added. Check the path and press Enter, or press Esc to cancel.",
                    attempted.display()
                ),
                Some(os),
            ),
            Self::NotADirectory { canonical } => (
                format!(
                    "{} is not a directory. No project was added. Enter a directory path, or press Esc to cancel.",
                    canonical.display()
                ),
                None,
            ),
            Self::Unlistable { canonical, os } => (
                format!(
                    "Cannot list the contents of {}. No project was added. Fix its permissions and press Enter, or press Esc to cancel.",
                    canonical.display()
                ),
                Some(os),
            ),
            Self::NotUtf8 { lossy } => (
                format!(
                    "The path cannot be stored: {lossy} is not valid UTF-8. No project was added. Rename the directory or choose another, or press Esc to cancel."
                ),
                None,
            ),
        };
        let mut lines = vec![summary];
        if let Some(os) = os {
            lines.extend(os.lines().map(str::to_string));
        }
        lines
    }
}

/// Expands `~` and a relative `text` to an absolute path, with no file system access. Leading
/// and trailing spaces are ignored. An empty text is the launch directory. Shared by Enter
/// (`interpret_path`) and Tab completion, so the two never resolve a path differently.
pub fn expand_path(text: &str, ctx: &PathContext) -> Result<PathBuf, PathError> {
    let trimmed = text.trim();
    let expanded = match trimmed.strip_prefix('~') {
        Some("") => ctx.home.clone().ok_or(PathError::HomeUnavailable)?,
        Some(rest) if rest.starts_with('/') => {
            let home = ctx.home.as_ref().ok_or(PathError::HomeUnavailable)?;
            // `join` of an absolute path would replace the home directory.
            match rest.trim_start_matches('/') {
                "" => home.clone(),
                below => home.join(below),
            }
        }
        _ => PathBuf::from(trimmed),
    };
    if expanded.is_relative() {
        let launch_dir =
            ctx.launch_dir
                .as_ref()
                .ok_or_else(|| PathError::LaunchDirUnavailable {
                    entered: trimmed.to_string(),
                })?;
        Ok(launch_dir.join(expanded))
    } else {
        Ok(expanded)
    }
}

/// Runs steps 1 to 9 of the contract on `text`. Reads the file system only through `dirs` and
/// never panics, whatever the text.
pub fn interpret_path(
    text: &str,
    ctx: &PathContext,
    dirs: &dyn DirProbe,
) -> Result<ValidPath, PathError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(PathError::Empty);
    }
    if trimmed.chars().any(char::is_control) {
        return Err(PathError::ControlCharacters);
    }
    let attempted = expand_path(trimmed, ctx)?;

    let canonical = dirs
        .canonicalize(&attempted)
        .map_err(|error| PathError::Unresolvable {
            attempted: attempted.clone(),
            os: error.to_string(),
        })?;
    match dirs.metadata_is_dir(&canonical) {
        Ok(true) => {}
        Ok(false) => return Err(PathError::NotADirectory { canonical }),
        Err(error) => {
            return Err(PathError::Unlistable {
                canonical,
                os: error.to_string(),
            });
        }
    }
    if let Err(error) = dirs.list(&canonical) {
        return Err(PathError::Unlistable {
            canonical,
            os: error.to_string(),
        });
    }
    let Some(stored) = canonical.to_str() else {
        return Err(PathError::NotUtf8 {
            lossy: canonical.to_string_lossy().into_owned(),
        });
    };
    // An unreadable `.git` entry means no isolation: no worktree is ever attempted there.
    let repository = dirs.git_entry(&canonical).unwrap_or(false);
    Ok(ValidPath {
        canonical: stored.to_string(),
        repository,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::probe::fake::{Fault, ScriptedProbe};
    use std::io;

    fn ctx() -> PathContext {
        PathContext {
            home: Some(PathBuf::from("/home/dev")),
            launch_dir: Some(PathBuf::from("/work/here")),
        }
    }

    fn ok_probe() -> ScriptedProbe {
        ScriptedProbe::ok("/canonical/api")
    }

    fn interpret(text: &str) -> Result<ValidPath, PathError> {
        interpret_path(text, &ctx(), &ok_probe())
    }

    /// The path `text` is resolved to before the probe canonicalizes it.
    fn attempted(text: &str, ctx: &PathContext) -> PathBuf {
        let probe = ok_probe();
        interpret_path(text, ctx, &probe).unwrap();
        probe.canonicalized.borrow()[0].clone()
    }

    #[test]
    fn a_valid_directory_is_the_canonical_path_with_its_repository_flag() {
        assert_eq!(
            interpret("/some/where"),
            Ok(ValidPath {
                canonical: "/canonical/api".to_string(),
                repository: true,
            })
        );
    }

    #[test]
    fn empty_and_blank_text_is_empty() {
        for text in ["", "   ", "\t \u{a0}\u{2003}"] {
            assert_eq!(interpret(text), Err(PathError::Empty), "{text:?}");
        }
        // A pasted trailing newline is whitespace, not a control character.
        assert!(interpret("/some/where\n").is_ok());
        assert_eq!(interpret("\n"), Err(PathError::Empty));
    }

    #[test]
    fn a_control_character_inside_the_text_is_refused() {
        for text in ["/a\u{0}b", "/a\nb", "/a\tb", "/a\u{7f}b", "/a\u{9b}b"] {
            assert_eq!(
                interpret(text),
                Err(PathError::ControlCharacters),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_failing_step_stops_before_the_probe_is_asked() {
        let probe = ok_probe();
        assert!(interpret_path("/a\u{0}", &ctx(), &probe).is_err());
        assert!(interpret_path("", &ctx(), &probe).is_err());
        assert!(probe.canonicalized.borrow().is_empty());
    }

    #[test]
    fn tilde_alone_is_home() {
        assert_eq!(attempted("~", &ctx()), PathBuf::from("/home/dev"));
    }

    #[test]
    fn tilde_slash_joins_the_rest_to_home() {
        assert_eq!(
            attempted("~/code/api", &ctx()),
            PathBuf::from("/home/dev/code/api")
        );
        assert_eq!(attempted("~/", &ctx()), PathBuf::from("/home/dev"));
        // Extra slashes do not turn the rest into an absolute path.
        assert_eq!(attempted("~//x", &ctx()), PathBuf::from("/home/dev/x"));
        assert_eq!(attempted("~///", &ctx()), PathBuf::from("/home/dev"));
    }

    #[test]
    fn the_text_is_trimmed_before_it_is_expanded() {
        assert_eq!(
            attempted("  ~/code/api\n", &ctx()),
            PathBuf::from("/home/dev/code/api")
        );
    }

    #[test]
    fn other_shell_syntax_stays_literal_and_is_joined_to_the_launch_directory() {
        for text in [
            "~other",
            "~other/x",
            "$HOME/x",
            "${HOME}/x",
            "\"~/x\"",
            "'a b'",
            "*",
            "a?",
            "[a]",
        ] {
            assert_eq!(
                attempted(text, &ctx()),
                PathBuf::from("/work/here").join(text),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_relative_path_joins_the_launch_directory() {
        assert_eq!(
            attempted("code/api", &ctx()),
            PathBuf::from("/work/here/code/api")
        );
        assert_eq!(attempted(".", &ctx()), PathBuf::from("/work/here/."));
        assert_eq!(
            attempted("../up", &ctx()),
            PathBuf::from("/work/here/../up")
        );
    }

    #[test]
    fn an_absolute_path_is_used_as_typed() {
        assert_eq!(
            attempted("/a/./b/../c/", &ctx()),
            PathBuf::from("/a/./b/../c/")
        );
    }

    #[test]
    fn tilde_without_a_usable_home_is_home_unavailable() {
        let ctx = PathContext {
            home: None,
            ..ctx()
        };
        for text in ["~", "~/x", "~//x"] {
            assert_eq!(
                interpret_path(text, &ctx, &ok_probe()),
                Err(PathError::HomeUnavailable),
                "{text:?}"
            );
        }
        // `~other` is not an expansion, so it does not need HOME.
        assert!(interpret_path("/x", &ctx, &ok_probe()).is_ok());
    }

    #[test]
    fn a_relative_path_without_a_launch_directory_is_launch_dir_unavailable() {
        let ctx = PathContext {
            launch_dir: None,
            ..ctx()
        };
        assert_eq!(
            interpret_path("  code/api ", &ctx, &ok_probe()),
            Err(PathError::LaunchDirUnavailable {
                entered: "code/api".to_string()
            })
        );
        // Absolute and home-relative paths do not need it.
        assert!(interpret_path("/x", &ctx, &ok_probe()).is_ok());
        assert!(interpret_path("~/x", &ctx, &ok_probe()).is_ok());
    }

    #[test]
    fn a_failed_canonicalize_is_unresolvable_with_the_os_text() {
        let mut probe = ok_probe();
        probe.canonicalize = Err(Fault::new(
            io::ErrorKind::NotFound,
            "No such file or directory (os error 2)",
        ));
        assert_eq!(
            interpret_path("~/code/nope", &ctx(), &probe),
            Err(PathError::Unresolvable {
                attempted: PathBuf::from("/home/dev/code/nope"),
                os: "No such file or directory (os error 2)".to_string(),
            })
        );
    }

    #[test]
    fn a_path_that_is_not_a_directory_is_refused() {
        let mut probe = ok_probe();
        probe.metadata_is_dir = Ok(false);
        assert_eq!(
            interpret_path("/x", &ctx(), &probe),
            Err(PathError::NotADirectory {
                canonical: PathBuf::from("/canonical/api")
            })
        );
    }

    #[test]
    fn a_failed_metadata_call_is_unlistable_with_the_os_text() {
        let mut probe = ok_probe();
        probe.metadata_is_dir = Err(Fault::denied());
        assert_eq!(
            interpret_path("/x", &ctx(), &probe),
            Err(PathError::Unlistable {
                canonical: PathBuf::from("/canonical/api"),
                os: "Permission denied (os error 13)".to_string(),
            })
        );
    }

    #[test]
    fn a_failed_listing_is_unlistable_with_the_os_text() {
        let mut probe = ok_probe();
        probe.list = Err(Fault::denied());
        assert_eq!(
            interpret_path("/x", &ctx(), &probe),
            Err(PathError::Unlistable {
                canonical: PathBuf::from("/canonical/api"),
                os: "Permission denied (os error 13)".to_string(),
            })
        );
    }

    #[test]
    fn a_non_utf8_canonical_path_cannot_be_stored() {
        use std::os::unix::ffi::OsStringExt;
        let mut probe = ok_probe();
        probe.canonicalize = Ok(PathBuf::from(std::ffi::OsString::from_vec(
            b"/data/caf\xe9".to_vec(),
        )));
        assert_eq!(
            interpret_path("/x", &ctx(), &probe),
            Err(PathError::NotUtf8 {
                lossy: "/data/caf\u{fffd}".to_string()
            })
        );
    }

    #[test]
    fn the_utf8_check_comes_after_the_directory_checks() {
        use std::os::unix::ffi::OsStringExt;
        let mut probe = ok_probe();
        probe.canonicalize = Ok(PathBuf::from(std::ffi::OsString::from_vec(
            b"/data/caf\xe9".to_vec(),
        )));
        probe.metadata_is_dir = Ok(false);
        assert!(matches!(
            interpret_path("/x", &ctx(), &probe),
            Err(PathError::NotADirectory { .. })
        ));
    }

    #[test]
    fn a_repository_probe_error_means_no_isolation() {
        let mut probe = ok_probe();
        probe.git_entry = Err(Fault::denied());
        assert!(!interpret_path("/x", &ctx(), &probe).unwrap().repository);
        probe.git_entry = Ok(false);
        assert!(!interpret_path("/x", &ctx(), &probe).unwrap().repository);
    }

    #[test]
    fn the_root_is_a_valid_path() {
        let probe = ScriptedProbe::ok("/");
        assert_eq!(
            interpret_path("/", &ctx(), &probe),
            Ok(ValidPath {
                canonical: "/".to_string(),
                repository: true,
            })
        );
    }

    #[test]
    fn odd_text_never_panics() {
        let probe = ok_probe();
        let huge = "x".repeat(1 << 20);
        let odd = [
            huge.as_str(),
            "\u{0}",
            "ｆｕｌｌｗｉｄｔｈ/漢字/日本語",
            "e\u{301}\u{301}\u{301}/a\u{200d}b",
            "~~",
            "~\u{0}",
            "/",
            "//",
        ];
        for text in odd {
            let _ = interpret_path(text, &ctx(), &probe);
        }
        assert!(interpret_path(&huge, &ctx(), &probe).is_ok());
    }

    // ---- texts (contracts/add-project-path.md "Error texts") ----

    #[test]
    fn the_empty_text_is_exact() {
        assert_eq!(
            PathError::Empty.lines(),
            [
                "No path entered. No project was added. Type a directory path and press Enter, or press Esc to cancel."
            ]
        );
    }

    #[test]
    fn the_control_characters_text_is_exact() {
        assert_eq!(
            PathError::ControlCharacters.lines(),
            [
                "The path contains control characters. No project was added. Remove them and press Enter, or press Esc to cancel."
            ]
        );
    }

    #[test]
    fn the_home_unavailable_text_is_exact() {
        assert_eq!(
            PathError::HomeUnavailable.lines(),
            [
                "~ cannot be expanded: HOME is not set to an absolute path. No project was added. Type the full path, or press Esc to cancel."
            ]
        );
    }

    #[test]
    fn the_launch_dir_unavailable_text_names_what_was_entered() {
        assert_eq!(
            PathError::LaunchDirUnavailable {
                entered: "code/api".to_string()
            }
            .lines(),
            [
                "code/api is a relative path, but the directory oxherd was started from is unavailable. No project was added. Type an absolute path, or press Esc to cancel."
            ]
        );
    }

    #[test]
    fn the_unresolvable_text_is_the_summary_then_the_os_text_verbatim() {
        let error = PathError::Unresolvable {
            attempted: PathBuf::from("/home/dev/code/nope"),
            os: "No such file or directory (os error 2)".to_string(),
        };
        assert_eq!(
            error.lines(),
            [
                "Cannot open /home/dev/code/nope. No project was added. Check the path and press Enter, or press Esc to cancel.",
                "No such file or directory (os error 2)",
            ]
        );
    }

    #[test]
    fn a_multi_line_os_text_keeps_each_line() {
        let error = PathError::Unresolvable {
            attempted: PathBuf::from("/x"),
            os: "first\nsecond".to_string(),
        };
        assert_eq!(&error.lines()[1..], ["first", "second"]);
    }

    #[test]
    fn the_not_a_directory_text_is_exact() {
        assert_eq!(
            PathError::NotADirectory {
                canonical: PathBuf::from("/data/file.txt")
            }
            .lines(),
            [
                "/data/file.txt is not a directory. No project was added. Enter a directory path, or press Esc to cancel."
            ]
        );
    }

    #[test]
    fn the_unlistable_text_carries_a_permission_denied_error_verbatim() {
        let mut probe = ok_probe();
        probe.list = Err(Fault::denied());
        let error = interpret_path("/x", &ctx(), &probe).unwrap_err();
        assert_eq!(
            error.lines(),
            [
                "Cannot list the contents of /canonical/api. No project was added. Fix its permissions and press Enter, or press Esc to cancel.",
                "Permission denied (os error 13)",
            ]
        );
    }

    #[test]
    fn the_not_utf8_text_shows_the_lossy_path() {
        assert_eq!(
            PathError::NotUtf8 {
                lossy: "/data/caf\u{fffd}".to_string()
            }
            .lines(),
            [
                "The path cannot be stored: /data/caf\u{fffd} is not valid UTF-8. No project was added. Rename the directory or choose another, or press Esc to cancel."
            ]
        );
    }

    #[test]
    fn expand_path_resolves_home_relative_and_empty_text() {
        let ctx = ctx();
        assert_eq!(expand_path("~", &ctx), Ok(PathBuf::from("/home/dev")));
        assert_eq!(
            expand_path(" ~/code", &ctx),
            Ok(PathBuf::from("/home/dev/code"))
        );
        assert_eq!(expand_path("/abs", &ctx), Ok(PathBuf::from("/abs")));
        assert_eq!(
            expand_path("src", &ctx),
            Ok(PathBuf::from("/work/here/src"))
        );
        assert_eq!(expand_path("", &ctx), Ok(PathBuf::from("/work/here")));
        assert_eq!(
            expand_path("~", &PathContext::default()),
            Err(PathError::HomeUnavailable)
        );
        assert!(matches!(
            expand_path("src", &PathContext::default()),
            Err(PathError::LaunchDirUnavailable { .. })
        ));
    }
}
