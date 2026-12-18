//! Operating system detection and the folders oxherd keeps its own files in.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::launch::LaunchEnv;

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
compile_error!("oxherd supports Linux and macOS only");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
}

impl Os {
    pub fn current() -> Self {
        #[cfg(target_os = "linux")]
        {
            Os::Linux
        }
        #[cfg(target_os = "macos")]
        {
            Os::MacOs
        }
    }
}

/// An environment variable that must hold a non-empty absolute path.
fn absolute_var(name: &str, value: Option<&OsStr>) -> Result<PathBuf, String> {
    match value {
        None => Err(format!("{name} is not set")),
        Some(v) if v.is_empty() => Err(format!("{name} is empty")),
        Some(v) if !Path::new(v).is_absolute() => Err(format!(
            "{name} is not an absolute path: {}",
            Path::new(v).display()
        )),
        Some(v) => Ok(PathBuf::from(v)),
    }
}

/// The folder of everything oxherd owns: `$HOME/.oxherd`, the same on Linux and macOS
/// (contracts/oxherd-home.md §1). `XDG_STATE_HOME` has no effect on it.
///
/// The `Err` text names `HOME` when it is unset, empty, or relative.
pub fn oxherd_home(env: &LaunchEnv) -> Result<PathBuf, String> {
    Ok(absolute_var("HOME", env.home.as_deref())?.join(".oxherd"))
}

/// The state directory of earlier versions, read once to copy old state (contracts/oxherd-home.md
/// §3). `None` when no base applies.
pub fn legacy_state_dir(os: Os, env: &LaunchEnv) -> Option<PathBuf> {
    let home = || absolute_var("HOME", env.home.as_deref()).ok();
    match os {
        Os::Linux => {
            let xdg = env
                .xdg_state_home
                .as_deref()
                .and_then(|v| absolute_var("XDG_STATE_HOME", Some(v)).ok());
            match xdg {
                Some(dir) => Some(dir.join("oxherd")),
                None => home().map(|home| home.join(".local/state/oxherd")),
            }
        }
        Os::MacOs => home().map(|home| home.join("Library/Application Support/oxherd")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(home: Option<&str>, xdg: Option<&str>) -> LaunchEnv {
        LaunchEnv {
            path: None,
            home: home.map(Into::into),
            xdg_state_home: xdg.map(Into::into),
            launch_dir: None,
            agent_env: Vec::new(),
            program: Some(PathBuf::from("/opt/oxherd/bin/oxherd")),
        }
    }

    #[test]
    fn oxherd_home_is_dot_oxherd_under_home() {
        let dir = oxherd_home(&env(Some("/home/u"), None));
        assert_eq!(dir, Ok(PathBuf::from("/home/u/.oxherd")));
    }

    #[test]
    fn oxherd_home_ignores_xdg_state_home() {
        let dir = oxherd_home(&env(Some("/home/u"), Some("/x/state")));
        assert_eq!(dir, Ok(PathBuf::from("/home/u/.oxherd")));
    }

    #[test]
    fn oxherd_home_unset_names_home() {
        assert_eq!(
            oxherd_home(&env(None, Some("/x/state"))).unwrap_err(),
            "HOME is not set"
        );
    }

    #[test]
    fn oxherd_home_empty_names_home() {
        assert_eq!(
            oxherd_home(&env(Some(""), None)).unwrap_err(),
            "HOME is empty"
        );
    }

    #[test]
    fn oxherd_home_relative_names_home() {
        assert_eq!(
            oxherd_home(&env(Some("rel/home"), None)).unwrap_err(),
            "HOME is not an absolute path: rel/home"
        );
    }

    #[test]
    fn legacy_linux_uses_xdg_state_home_when_absolute() {
        let dir = legacy_state_dir(Os::Linux, &env(Some("/home/u"), Some("/x/state")));
        assert_eq!(dir, Some(PathBuf::from("/x/state/oxherd")));
    }

    #[test]
    fn legacy_linux_xdg_needs_no_home() {
        let dir = legacy_state_dir(Os::Linux, &env(None, Some("/x/state")));
        assert_eq!(dir, Some(PathBuf::from("/x/state/oxherd")));
    }

    #[test]
    fn legacy_linux_empty_xdg_falls_back_to_home() {
        let dir = legacy_state_dir(Os::Linux, &env(Some("/home/u"), Some("")));
        assert_eq!(dir, Some(PathBuf::from("/home/u/.local/state/oxherd")));
    }

    #[test]
    fn legacy_linux_relative_xdg_falls_back_to_home() {
        let dir = legacy_state_dir(Os::Linux, &env(Some("/home/u"), Some("state")));
        assert_eq!(dir, Some(PathBuf::from("/home/u/.local/state/oxherd")));
    }

    #[test]
    fn legacy_linux_absent_xdg_falls_back_to_home() {
        let dir = legacy_state_dir(Os::Linux, &env(Some("/home/u"), None));
        assert_eq!(dir, Some(PathBuf::from("/home/u/.local/state/oxherd")));
    }

    #[test]
    fn legacy_linux_without_any_base_is_none() {
        assert_eq!(legacy_state_dir(Os::Linux, &env(None, None)), None);
        assert_eq!(legacy_state_dir(Os::Linux, &env(Some(""), None)), None);
        assert_eq!(
            legacy_state_dir(Os::Linux, &env(Some("rel"), Some(""))),
            None
        );
    }

    #[test]
    fn legacy_macos_uses_home_library_with_space() {
        let dir = legacy_state_dir(Os::MacOs, &env(Some("/Users/u"), None));
        assert_eq!(
            dir,
            Some(PathBuf::from("/Users/u/Library/Application Support/oxherd"))
        );
    }

    #[test]
    fn legacy_macos_ignores_xdg_state_home() {
        let dir = legacy_state_dir(Os::MacOs, &env(Some("/Users/u"), Some("/x/state")));
        assert_eq!(
            dir,
            Some(PathBuf::from("/Users/u/Library/Application Support/oxherd"))
        );
    }

    #[test]
    fn legacy_macos_without_usable_home_is_none() {
        assert_eq!(
            legacy_state_dir(Os::MacOs, &env(None, Some("/x/state"))),
            None
        );
        assert_eq!(legacy_state_dir(Os::MacOs, &env(Some(""), None)), None);
        assert_eq!(legacy_state_dir(Os::MacOs, &env(Some("rel"), None)), None);
    }

    #[test]
    fn current_matches_target() {
        #[cfg(target_os = "linux")]
        assert_eq!(Os::current(), Os::Linux);
        #[cfg(target_os = "macos")]
        assert_eq!(Os::current(), Os::MacOs);
    }
}
