//! Process arguments: which of the manager, a control command or the usage text a run is.
//!
//! Exactly three shapes are valid: no arguments, `ctl list`, and `ctl output <session>`. Every
//! other form, `--help` and `--version` included, is usage (data-model.md §1, research CR-01).

use std::ffi::OsString;

/// The usage text of contracts/cli.md §3.
pub const USAGE: &str = "usage: oxherd                        open the manager\n       \
                         oxherd ctl list               print every project and session as JSON\n       \
                         oxherd ctl output <session>   print the screen or final output of a session as JSON\n\
                         <session> is a session name, <project>/<session>, or <project directory>/<session>.\n";

/// What one run of `oxherd` is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// No arguments: launch and open the main screen (FR-001).
    Manager,
    /// `ctl list` or `ctl output <session>`: ask the running manager.
    Ctl(CtlVerb),
    /// Anything else: print [`USAGE`] to standard error and exit 1, touching no file.
    Usage,
}

/// The verb of a `ctl` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CtlVerb {
    List,
    /// `session` is the argument as given: not empty, valid UTF-8.
    Output {
        session: String,
    },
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
        ["ctl", "list"] => Invocation::Ctl(CtlVerb::List),
        ["ctl", "output", session] if !session.is_empty() => Invocation::Ctl(CtlVerb::Output {
            session: (*session).to_string(),
        }),
        _ => Invocation::Usage,
    }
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
            &["ctl", "stop", "x"],
            &["ctl", ""],
            &["ctl", "LIST"],
            &["list"],
            &["output", "x"],
            &["--help"],
            &["-h"],
            &["--version"],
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
        assert_eq!(
            USAGE,
            "usage: oxherd                        open the manager\n       \
             oxherd ctl list               print every project and session as JSON\n       \
             oxherd ctl output <session>   print the screen or final output of a session as JSON\n\
             <session> is a session name, <project>/<session>, or <project directory>/<session>.\n"
        );
    }
}
