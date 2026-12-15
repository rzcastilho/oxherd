//! Operating system detection and the per-user state directory.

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

/// The per-user state directory (contracts/state-store.md "Location").
///
/// The `Err` text names the variable that was unset, empty, or relative.
pub fn state_dir_for(os: Os, env: &LaunchEnv) -> Result<PathBuf, String> {
    match os {
        Os::Linux => {
            let xdg = env
                .xdg_state_home
                .as_deref()
                .and_then(|v| absolute_var("XDG_STATE_HOME", Some(v)).ok());
            match xdg {
                Some(dir) => Ok(dir.join("oxherd")),
                None => {
                    let home = absolute_var("HOME", env.home.as_deref())?;
                    Ok(home.join(".local/state/oxherd"))
                }
            }
        }
        Os::MacOs => {
            let home = absolute_var("HOME", env.home.as_deref())?;
            Ok(home.join("Library/Application Support/oxherd"))
        }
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
        }
    }

    #[test]
    fn linux_uses_xdg_state_home_when_absolute() {
        let dir = state_dir_for(Os::Linux, &env(Some("/home/u"), Some("/x/state")));
        assert_eq!(dir, Ok(PathBuf::from("/x/state/oxherd")));
    }

    #[test]
    fn linux_xdg_needs_no_home() {
        let dir = state_dir_for(Os::Linux, &env(None, Some("/x/state")));
        assert_eq!(dir, Ok(PathBuf::from("/x/state/oxherd")));
    }

    #[test]
    fn linux_empty_xdg_falls_back_to_home() {
        let dir = state_dir_for(Os::Linux, &env(Some("/home/u"), Some("")));
        assert_eq!(dir, Ok(PathBuf::from("/home/u/.local/state/oxherd")));
    }

    #[test]
    fn linux_relative_xdg_falls_back_to_home() {
        let dir = state_dir_for(Os::Linux, &env(Some("/home/u"), Some("state")));
        assert_eq!(dir, Ok(PathBuf::from("/home/u/.local/state/oxherd")));
    }

    #[test]
    fn linux_absent_xdg_falls_back_to_home() {
        let dir = state_dir_for(Os::Linux, &env(Some("/home/u"), None));
        assert_eq!(dir, Ok(PathBuf::from("/home/u/.local/state/oxherd")));
    }

    #[test]
    fn linux_home_unset_names_home() {
        let err = state_dir_for(Os::Linux, &env(None, None)).unwrap_err();
        assert_eq!(err, "HOME is not set");
    }

    #[test]
    fn linux_home_empty_names_home() {
        let err = state_dir_for(Os::Linux, &env(Some(""), None)).unwrap_err();
        assert_eq!(err, "HOME is empty");
    }

    #[test]
    fn linux_home_relative_names_home() {
        let err = state_dir_for(Os::Linux, &env(Some("rel/home"), None)).unwrap_err();
        assert_eq!(err, "HOME is not an absolute path: rel/home");
    }

    #[test]
    fn linux_invalid_xdg_and_invalid_home_reports_home() {
        let err = state_dir_for(Os::Linux, &env(Some("rel"), Some(""))).unwrap_err();
        assert!(err.starts_with("HOME "), "{err}");
    }

    #[test]
    fn macos_uses_home_library_with_space() {
        let dir = state_dir_for(Os::MacOs, &env(Some("/Users/u"), None));
        assert_eq!(
            dir,
            Ok(PathBuf::from("/Users/u/Library/Application Support/oxherd"))
        );
    }

    #[test]
    fn macos_ignores_xdg_state_home() {
        let dir = state_dir_for(Os::MacOs, &env(Some("/Users/u"), Some("/x/state")));
        assert_eq!(
            dir,
            Ok(PathBuf::from("/Users/u/Library/Application Support/oxherd"))
        );
    }

    #[test]
    fn macos_home_problems_name_home() {
        assert_eq!(
            state_dir_for(Os::MacOs, &env(None, None)).unwrap_err(),
            "HOME is not set"
        );
        assert_eq!(
            state_dir_for(Os::MacOs, &env(Some(""), None)).unwrap_err(),
            "HOME is empty"
        );
        assert_eq!(
            state_dir_for(Os::MacOs, &env(Some("rel"), None)).unwrap_err(),
            "HOME is not an absolute path: rel"
        );
    }

    #[test]
    fn current_matches_target() {
        #[cfg(target_os = "linux")]
        assert_eq!(Os::current(), Os::Linux);
        #[cfg(target_os = "macos")]
        assert_eq!(Os::current(), Os::MacOs);
    }
}
