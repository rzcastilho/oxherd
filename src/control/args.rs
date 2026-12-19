//! Process arguments: which of the manager, a control command or the usage text a run is.
//!
//! The valid shapes are: no arguments, `--version` alone, `ctl list`, `ctl output <session>`,
//! `ctl send <session> <prompt>`, `ctl spawn <project> <name> [options]`, and `ctl stop <session>`.
//! Every other form, `--help` and `-V` included, is usage (data-model.md §1, research CR-01, CA-01;
//! the `--version` shape is 025 contracts/cli-version.md).

use std::ffi::OsString;
use std::fmt;

/// The line `oxherd --version` prints (025 contracts/cli-version.md §1).
pub const VERSION_LINE: &str = concat!("oxherd ", env!("CARGO_PKG_VERSION"), "\n");

/// The usage text of contracts/cli.md §3.
pub const USAGE: &str = "\
usage: oxherd                                  open the manager
       oxherd --version                        print the version
       oxherd ctl list                         print every project and session as JSON
       oxherd ctl output <session>             print the screen or final output of a session as JSON
       oxherd ctl send <session> <prompt>      type a prompt into a session and submit it
       oxherd ctl spawn <project> <name> [--tool <claude|antigravity>] [--no-isolation] [--prompt <text>]
                                               start a session in a registered project
       oxherd ctl stop <session>               end a session (polite first, forced after a grace period)
<session> is a session name, <project>/<session>, or <project directory>/<session>.
<project> is a project name or a project directory.
send answers when the session host accepted the input, not when the agent read it;
confirm with oxherd ctl output <session>.
";

/// What one run of `oxherd` is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// No arguments: launch and open the main screen (FR-001).
    Manager,
    /// `--version` alone: print [`VERSION_LINE`] and exit 0, touching no file.
    Version,
    /// A `ctl` verb: ask the running manager.
    Ctl(CtlVerb),
    /// Anything else: print [`USAGE`] to standard error and exit 1, touching no file.
    Usage,
}

/// The verb of a `ctl` command.
#[derive(Clone, PartialEq, Eq)]
pub enum CtlVerb {
    List,
    /// `session` is the argument as given: not empty, valid UTF-8.
    Output {
        session: String,
    },
    /// `session` is not empty; `prompt` is any UTF-8, empty and `-…` included: the manager
    /// refuses what it does not accept.
    Send {
        session: String,
        prompt: String,
    },
    /// `project` and `name` are not empty. `tool` and `prompt` are `None` when their option is
    /// absent; `isolation` is `false` only with `--no-isolation`.
    Spawn {
        project: String,
        name: String,
        tool: Option<String>,
        isolation: bool,
        prompt: Option<String>,
    },
    Stop {
        session: String,
    },
}

impl CtlVerb {
    /// Whether the verb changes something, which is what `send`, `spawn`, and `stop` do
    /// (data-model.md §1).
    pub fn acts(&self) -> bool {
        matches!(
            self,
            Self::Send { .. } | Self::Spawn { .. } | Self::Stop { .. }
        )
    }
}

/// Written by hand so the prompt text never reaches a `Debug` output (plan.md Constraints).
impl fmt::Debug for CtlVerb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::List => f.write_str("List"),
            Self::Output { session } => f.debug_struct("Output").field("session", session).finish(),
            Self::Send { session, prompt } => f
                .debug_struct("Send")
                .field("session", session)
                .field("prompt", &format_args!("<{} bytes>", prompt.len()))
                .finish(),
            Self::Spawn {
                project,
                name,
                tool,
                isolation,
                prompt,
            } => f
                .debug_struct("Spawn")
                .field("project", project)
                .field("name", name)
                .field("tool", tool)
                .field("isolation", isolation)
                .field("prompt", &prompt.as_ref().map(|text| text.len()))
                .finish(),
            Self::Stop { session } => f.debug_struct("Stop").field("session", session).finish(),
        }
    }
}

/// Read `args`, the process arguments after the program name.
pub fn parse(args: &[OsString]) -> Invocation {
    let Some(words) = args
        .iter()
        .map(|arg| arg.to_str())
        .collect::<Option<Vec<&str>>>()
    else {
        return Invocation::Usage;
    };
    match words.as_slice() {
        [] => Invocation::Manager,
        ["--version"] => Invocation::Version,
        ["ctl", rest @ ..] => parse_ctl(rest).map_or(Invocation::Usage, Invocation::Ctl),
        _ => Invocation::Usage,
    }
}

/// The verb of `words`, the arguments after `ctl`; `None` for any shape that is not valid.
fn parse_ctl(words: &[&str]) -> Option<CtlVerb> {
    match words {
        ["list"] => Some(CtlVerb::List),
        ["output", session] if !session.is_empty() => Some(CtlVerb::Output {
            session: (*session).to_string(),
        }),
        ["send", session, prompt] if !session.is_empty() => Some(CtlVerb::Send {
            session: (*session).to_string(),
            prompt: (*prompt).to_string(),
        }),
        ["stop", session] if !session.is_empty() => Some(CtlVerb::Stop {
            session: (*session).to_string(),
        }),
        ["spawn", project, name, options @ ..] if !project.is_empty() && !name.is_empty() => {
            parse_spawn_options(project, name, options)
        }
        _ => None,
    }
}

/// The options of `ctl spawn`, in any order, each at most once. The value of `--tool` and of
/// `--prompt` is the next argument whatever it looks like; an unknown argument, a repeated
/// option, or a missing value is `None`.
fn parse_spawn_options(project: &str, name: &str, options: &[&str]) -> Option<CtlVerb> {
    let mut tool = None;
    let mut prompt = None;
    let mut isolation = true;
    let mut seen_no_isolation = false;
    let mut rest = options.iter();
    while let Some(option) = rest.next() {
        match *option {
            "--tool" if tool.is_none() => tool = Some((*rest.next()?).to_string()),
            "--prompt" if prompt.is_none() => prompt = Some((*rest.next()?).to_string()),
            "--no-isolation" if !seen_no_isolation => {
                seen_no_isolation = true;
                isolation = false;
            }
            _ => return None,
        }
    }
    Some(CtlVerb::Spawn {
        project: project.to_string(),
        name: name.to_string(),
        tool,
        isolation,
        prompt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    fn parse_of(args: &[&str]) -> Invocation {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        parse(&args)
    }

    #[test]
    fn no_arguments_open_the_manager() {
        assert_eq!(parse(&[]), Invocation::Manager);
    }

    #[test]
    fn only_the_version_flag_alone_is_version() {
        assert_eq!(parse_of(&["--version"]), Invocation::Version);
    }

    #[test]
    fn ctl_list_is_the_list_verb() {
        assert_eq!(parse_of(&["ctl", "list"]), Invocation::Ctl(CtlVerb::List));
    }

    #[test]
    fn ctl_output_names_its_session() {
        for session in [
            "fix-login",
            "web/fix-login",
            "/home/u/web/fix-login",
            "a b",
            "-x",
        ] {
            assert_eq!(
                parse_of(&["ctl", "output", session]),
                Invocation::Ctl(CtlVerb::Output {
                    session: session.to_string()
                }),
                "{session}"
            );
        }
    }

    #[test]
    fn every_other_shape_is_usage() {
        let shapes: &[&[&str]] = &[
            &["ctl"],
            &["ctl", "output"],
            &["ctl", "output", ""],
            &["ctl", "list", "x"],
            &["ctl", "output", "a", "b"],
            &["ctl", ""],
            &["ctl", "LIST"],
            &["list"],
            &["output", "x"],
            &["--help"],
            &["-h"],
            &["-V"],
            &["version"],
            &["--version", "x"],
            &["--version", "--version"],
            &["x", "--version"],
            &["ctl", "--version"],
            &["help"],
            &["foo"],
            &[""],
            &["ctl", "--help"],
            &["ctl", "list", "--help"],
            &["x", "ctl", "list"],
        ];
        for shape in shapes {
            assert_eq!(parse_of(shape), Invocation::Usage, "{shape:?}");
        }
    }

    fn send(session: &str, prompt: &str) -> Invocation {
        Invocation::Ctl(CtlVerb::Send {
            session: session.to_string(),
            prompt: prompt.to_string(),
        })
    }

    fn spawn(
        project: &str,
        name: &str,
        tool: Option<&str>,
        isolation: bool,
        prompt: Option<&str>,
    ) -> Invocation {
        Invocation::Ctl(CtlVerb::Spawn {
            project: project.to_string(),
            name: name.to_string(),
            tool: tool.map(str::to_string),
            isolation,
            prompt: prompt.map(str::to_string),
        })
    }

    fn stop(session: &str) -> Invocation {
        Invocation::Ctl(CtlVerb::Stop {
            session: session.to_string(),
        })
    }

    #[test]
    fn ctl_send_names_a_session_and_a_prompt() {
        assert_eq!(
            parse_of(&["ctl", "send", "fix-login", "yes, run the tests"]),
            send("fix-login", "yes, run the tests")
        );
        assert_eq!(
            parse_of(&["ctl", "send", "web/fix", "multi\nline \"q\" é"]),
            send("web/fix", "multi\nline \"q\" é")
        );
    }

    #[test]
    fn a_send_prompt_may_be_empty_or_look_like_an_option() {
        assert_eq!(parse_of(&["ctl", "send", "x", ""]), send("x", ""));
        assert_eq!(
            parse_of(&["ctl", "send", "x", "--help"]),
            send("x", "--help")
        );
        assert_eq!(parse_of(&["ctl", "send", "x", "-"]), send("x", "-"));
        assert_eq!(parse_of(&["ctl", "send", "-x", "-y"]), send("-x", "-y"));
    }

    #[test]
    fn ctl_stop_names_its_session() {
        for session in ["fix-login", "web/fix-login", "/home/u/web/fix-login", "-x"] {
            assert_eq!(parse_of(&["ctl", "stop", session]), stop(session));
        }
    }

    #[test]
    fn ctl_spawn_with_only_its_names_takes_the_defaults() {
        assert_eq!(
            parse_of(&["ctl", "spawn", "api", "fix-login"]),
            spawn("api", "fix-login", None, true, None)
        );
        assert_eq!(
            parse_of(&["ctl", "spawn", "/home/u/src/api", "x"]),
            spawn("/home/u/src/api", "x", None, true, None)
        );
    }

    #[test]
    fn ctl_spawn_options_come_in_any_order() {
        let expected = spawn("p", "n", Some("claude"), false, Some("go"));
        let options: [&[&str]; 6] = [
            &["--tool", "claude", "--no-isolation", "--prompt", "go"],
            &["--tool", "claude", "--prompt", "go", "--no-isolation"],
            &["--no-isolation", "--tool", "claude", "--prompt", "go"],
            &["--no-isolation", "--prompt", "go", "--tool", "claude"],
            &["--prompt", "go", "--tool", "claude", "--no-isolation"],
            &["--prompt", "go", "--no-isolation", "--tool", "claude"],
        ];
        for order in options {
            let mut args = vec!["ctl", "spawn", "p", "n"];
            args.extend(order);
            assert_eq!(parse_of(&args), expected, "{order:?}");
        }
    }

    #[test]
    fn each_ctl_spawn_option_works_alone() {
        assert_eq!(
            parse_of(&["ctl", "spawn", "p", "n", "--tool", "antigravity"]),
            spawn("p", "n", Some("antigravity"), true, None)
        );
        assert_eq!(
            parse_of(&["ctl", "spawn", "p", "n", "--no-isolation"]),
            spawn("p", "n", None, false, None)
        );
        assert_eq!(
            parse_of(&["ctl", "spawn", "p", "n", "--prompt", "read the README"]),
            spawn("p", "n", None, true, Some("read the README"))
        );
    }

    #[test]
    fn ctl_spawn_forms_that_the_manager_refuses_are_passed_on() {
        // An empty prompt (C-20) and an unknown tool (C-9) are the manager's to refuse.
        assert_eq!(
            parse_of(&["ctl", "spawn", "p", "n", "--prompt", ""]),
            spawn("p", "n", None, true, Some(""))
        );
        assert_eq!(
            parse_of(&["ctl", "spawn", "p", "n", "--tool", "vim"]),
            spawn("p", "n", Some("vim"), true, None)
        );
        // The value of an option is the next argument, whatever it looks like.
        assert_eq!(
            parse_of(&["ctl", "spawn", "p", "n", "--prompt", "--no-isolation"]),
            spawn("p", "n", None, true, Some("--no-isolation"))
        );
        assert_eq!(
            parse_of(&[
                "ctl", "spawn", "p", "n", "--tool", "--prompt", "--prompt", "x"
            ]),
            spawn("p", "n", Some("--prompt"), true, Some("x"))
        );
    }

    #[test]
    fn every_other_acting_shape_is_usage() {
        let shapes: &[&[&str]] = &[
            &["ctl", "send"],
            &["ctl", "send", "x"],
            &["ctl", "send", "x", "a", "b"],
            &["ctl", "send", "", "p"],
            &["ctl", "stop"],
            &["ctl", "stop", "a", "b"],
            &["ctl", "stop", ""],
            &["ctl", "spawn"],
            &["ctl", "spawn", "p"],
            &["ctl", "spawn", "p", "n", "extra"],
            &["ctl", "spawn", "", "n"],
            &["ctl", "spawn", "p", ""],
            &["ctl", "spawn", "p", "n", "--tool"],
            &["ctl", "spawn", "p", "n", "--prompt"],
            &["ctl", "spawn", "p", "n", "--no-isolation", "--prompt"],
            &[
                "ctl", "spawn", "p", "n", "--tool", "claude", "--tool", "claude",
            ],
            &[
                "ctl", "spawn", "p", "n", "--tool", "claude", "--tool", "vim",
            ],
            &["ctl", "spawn", "p", "n", "--prompt", "a", "--prompt", "b"],
            &["ctl", "spawn", "p", "n", "--no-isolation", "--no-isolation"],
            &["ctl", "spawn", "p", "n", "--verbose"],
            &["ctl", "spawn", "p", "n", "-x"],
            &["ctl", "spawn", "p", "n", "--tool=claude"],
            &["ctl", "spawn", "p", "n", "--no-isolation", "extra"],
            &["ctl", "spawn", "--no-isolation", "p", "n"],
            &["ctl", "spawn", "--tool", "claude", "p", "n"],
            &["ctl", "delete", "x"],
            &["ctl", "cleanup"],
            &["ctl", "settings"],
            &["ctl", "SEND", "x", "p"],
            &["send", "x", "p"],
            &["spawn", "p", "n"],
            &["stop", "x"],
        ];
        for shape in shapes {
            assert_eq!(parse_of(shape), Invocation::Usage, "{shape:?}");
        }
    }

    #[test]
    fn a_non_utf8_argument_of_an_acting_verb_is_usage() {
        let bad = || OsString::from_vec(vec![b'a', 0xff]);
        let word = |text: &str| OsString::from(text);
        let forms: Vec<Vec<OsString>> = vec![
            vec![word("ctl"), word("send"), bad(), word("p")],
            vec![word("ctl"), word("send"), word("x"), bad()],
            vec![word("ctl"), word("stop"), bad()],
            vec![word("ctl"), word("spawn"), bad(), word("n")],
            vec![word("ctl"), word("spawn"), word("p"), bad()],
            vec![
                word("ctl"),
                word("spawn"),
                word("p"),
                word("n"),
                word("--tool"),
                bad(),
            ],
            vec![
                word("ctl"),
                word("spawn"),
                word("p"),
                word("n"),
                word("--prompt"),
                bad(),
            ],
        ];
        for args in forms {
            assert_eq!(parse(&args), Invocation::Usage, "{args:?}");
        }
    }

    #[test]
    fn only_the_acting_verbs_act() {
        assert!(!CtlVerb::List.acts());
        assert!(
            !CtlVerb::Output {
                session: "x".to_string()
            }
            .acts()
        );
        for invocation in [send("x", "p"), spawn("p", "n", None, true, None), stop("x")] {
            let Invocation::Ctl(verb) = invocation else {
                panic!("not a ctl verb");
            };
            assert!(verb.acts(), "{verb:?}");
        }
    }

    #[test]
    fn an_argument_that_is_not_utf8_is_usage() {
        let bad = OsString::from_vec(vec![b'a', 0xff]);
        let args = [OsString::from("ctl"), OsString::from("output"), bad.clone()];
        assert_eq!(parse(&args), Invocation::Usage);
        assert_eq!(parse(&[bad]), Invocation::Usage);
        let args = [
            OsString::from("ctl"),
            OsString::from("list"),
            OsString::from_vec(vec![0xff]),
        ];
        assert_eq!(parse(&args), Invocation::Usage);
    }

    #[test]
    fn the_usage_text_is_the_contract_text() {
        // contracts/cli.md §3, US6-4, FR-008.
        let contract = "\
usage: oxherd                                  open the manager
       oxherd --version                        print the version
       oxherd ctl list                         print every project and session as JSON
       oxherd ctl output <session>             print the screen or final output of a session as JSON
       oxherd ctl send <session> <prompt>      type a prompt into a session and submit it
       oxherd ctl spawn <project> <name> [--tool <claude|antigravity>] [--no-isolation] [--prompt <text>]
                                               start a session in a registered project
       oxherd ctl stop <session>               end a session (polite first, forced after a grace period)
<session> is a session name, <project>/<session>, or <project directory>/<session>.
<project> is a project name or a project directory.
send answers when the session host accepted the input, not when the agent read it;
confirm with oxherd ctl output <session>.
";
        assert_eq!(USAGE, contract);
    }
}
