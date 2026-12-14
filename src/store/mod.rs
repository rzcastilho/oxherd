//! Saved state location, loading, and damaged-state handling.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::{Access, access};
use serde::{Deserialize, Serialize};

use crate::clock::{Clock, format_utc_timestamp};
use crate::error::LaunchError;
use crate::projects::name::{NameError, validate_name};
use crate::projects::{PathKey, Project, ProjectId, ProjectList};

mod atomic;
mod guard;
mod sink;

pub use atomic::{WriteStep, no_hook, write_atomic};
pub use guard::InstanceGuard;
pub use sink::{FileSink, SaveError, StateSink};

/// The saved-state format this build reads and writes.
pub const CURRENT_VERSION: u32 = 2;

/// The contents of `state.json`. Fields this build does not know are ignored when loading.
///
/// A version-1 file carries no project fields: it loads as no projects with
/// `next_project_id = 1` (contracts/state-store.md "Load classification").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedState {
    pub version: u32,
    pub next_project_id: u64,
    pub projects: Vec<StoredProject>,
}

/// One project as `state.json` holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredProject {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub repository: bool,
    pub folded: bool,
}

impl Default for SavedState {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            next_project_id: 1,
            projects: Vec::new(),
        }
    }
}

impl From<&ProjectList> for SavedState {
    fn from(list: &ProjectList) -> Self {
        Self {
            version: CURRENT_VERSION,
            next_project_id: list.next_id,
            projects: list
                .projects
                .iter()
                .map(|project| StoredProject {
                    id: project.id.0,
                    name: project.name.clone(),
                    path: project.path.clone(),
                    repository: project.repository,
                    folded: project.folded,
                })
                .collect(),
        }
    }
}

impl From<&SavedState> for ProjectList {
    fn from(state: &SavedState) -> Self {
        Self {
            projects: state
                .projects
                .iter()
                .map(|stored| Project {
                    id: ProjectId(stored.id),
                    name: stored.name.clone(),
                    path: stored.path.clone(),
                    repository: stored.repository,
                    folded: stored.folded,
                })
                .collect(),
            next_id: state.next_project_id,
        }
    }
}

impl SavedState {
    /// The first broken rule of a version-2 body in array order, worded as in
    /// contracts/state-store.md "Validation reasons".
    fn validate(&self) -> Result<(), String> {
        let next = self.next_project_id;
        if next == 0 {
            return Err("\"next_project_id\" is 0".to_string());
        }
        let mut ids: HashMap<u64, usize> = HashMap::new();
        let mut paths: HashMap<PathKey, usize> = HashMap::new();
        for (i, project) in self.projects.iter().enumerate() {
            let id = project.id;
            if id == 0 {
                return Err(format!("projects[{i}]: \"id\" is 0"));
            }
            if id >= next {
                return Err(format!(
                    "projects[{i}]: \"id\" {id} is not below \"next_project_id\" {next}"
                ));
            }
            if let Some(j) = ids.insert(id, i) {
                return Err(format!(
                    "projects[{i}]: \"id\" {id} duplicates projects[{j}]"
                ));
            }
            if !Path::new(&project.path).is_absolute() {
                return Err(format!(
                    "projects[{i}]: \"path\" is not absolute: {}",
                    project.path
                ));
            }
            if let Some(j) = paths.insert(PathKey::of(&project.path), i) {
                return Err(format!(
                    "projects[{i}]: \"path\" duplicates projects[{j}] ({})",
                    self.projects[j].path
                ));
            }
            match validate_name(&project.name) {
                Err(NameError::Empty) => {
                    return Err(format!("projects[{i}]: \"name\" is empty"));
                }
                Err(NameError::ControlCharacters) => {
                    return Err(format!(
                        "projects[{i}]: \"name\" contains control characters"
                    ));
                }
                Err(NameError::TooLong { .. }) => {
                    return Err(format!(
                        "projects[{i}]: \"name\" is longer than 255 characters"
                    ));
                }
                Ok(trimmed) if trimmed != project.name => {
                    return Err(format!(
                        "projects[{i}]: \"name\" has surrounding whitespace"
                    ));
                }
                Ok(_) => {}
            }
        }
        Ok(())
    }
}

/// What reading `state.json` found (contracts/state-store.md "Load classification").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadOutcome {
    /// No file: first launch.
    Missing,
    Valid(SavedState),
    /// Unreadable or malformed; `error` is the reason, verbatim.
    Damaged {
        error: String,
    },
    /// Written by a newer version; `found` is its format number.
    Newer {
        found: u64,
    },
}

/// A `state.json` that could not be used and was renamed aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamagedCopy {
    /// `dir/state.json.damaged-YYYYMMDDTHHMMSSZ`, with `-2`, `-3`, … when that name is taken.
    pub path: PathBuf,
    /// Why the original could not be used, verbatim.
    pub error: String,
}

/// The state launch continues with, and the damaged copy kept on the way, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedState {
    pub state: SavedState,
    pub damaged: Option<DamagedCopy>,
}

/// Read and classify `state.json`. Only this file is read: never the temp file or damaged copies.
pub fn load(state_file: &Path) -> LoadOutcome {
    let bytes = match fs::read(state_file) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return LoadOutcome::Missing,
        Err(err) => return damaged(err.to_string()),
    };
    if bytes.is_empty() {
        return damaged("the file is empty");
    }
    // The version is read from a generic value first, so that a newer file is recognized even
    // when the rest of its shape is unknown (R-08).
    let value: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(err) => return damaged(err.to_string()),
    };
    let Some(object) = value.as_object() else {
        return damaged("the file does not hold a JSON object");
    };
    let found = match object.get("version") {
        None => return damaged("\"version\" is missing"),
        Some(version) => match version.as_u64() {
            Some(found) => found,
            None => return damaged("\"version\" is not an unsigned integer"),
        },
    };
    match found {
        0 => damaged("\"version\" is 0"),
        found if found > u64::from(CURRENT_VERSION) => LoadOutcome::Newer { found },
        // Version 1 predates projects: every other field is ignored and the file stays as it is
        // until the first change writes version 2 (research P-01).
        1 => LoadOutcome::Valid(SavedState {
            version: 1,
            ..SavedState::default()
        }),
        _ => match serde_json::from_value::<SavedState>(value) {
            Ok(state) => match state.validate() {
                Ok(()) => LoadOutcome::Valid(state),
                Err(reason) => damaged(reason),
            },
            Err(err) => damaged(err.to_string()),
        },
    }
}

fn damaged(error: impl Into<String>) -> LoadOutcome {
    LoadOutcome::Damaged {
        error: error.into(),
    }
}

/// Load saved state, or create it (launch step 5).
///
/// Missing: the default state is written. Valid: nothing is written. Damaged: the file is renamed
/// to a free `state.json.damaged-<timestamp>[-N]` name (never over an existing copy), the default
/// state is written, and the copy is reported. Newer: the file is left untouched and launch fails.
/// A failed rename or write is `StateUnusable`.
pub fn load_or_create(
    location: &StateLocation,
    clock: &dyn Clock,
) -> Result<LoadedState, LaunchError> {
    let unusable = |source: io::Error| LaunchError::StateUnusable {
        path: location.state_file.clone(),
        source,
    };
    match load(&location.state_file) {
        LoadOutcome::Valid(state) => Ok(LoadedState {
            state,
            damaged: None,
        }),
        LoadOutcome::Missing => {
            write_default(location).map_err(unusable)?;
            Ok(LoadedState {
                state: SavedState::default(),
                damaged: None,
            })
        }
        LoadOutcome::Newer { found } => Err(LaunchError::StateFromNewerVersion {
            path: location.state_file.clone(),
            found,
            supported: CURRENT_VERSION,
        }),
        LoadOutcome::Damaged { error } => {
            let copy = free_damaged_name(location, clock).map_err(unusable)?;
            fs::rename(&location.state_file, &copy).map_err(unusable)?;
            write_default(location).map_err(unusable)?;
            Ok(LoadedState {
                state: SavedState::default(),
                damaged: Some(DamagedCopy { path: copy, error }),
            })
        }
    }
}

/// The first of `state.json.damaged-<ts>`, `…-<ts>-2`, `…-<ts>-3`, … that does not exist.
/// The check cannot race with another oxherd: the instance guard is held.
fn free_damaged_name(location: &StateLocation, clock: &dyn Clock) -> io::Result<PathBuf> {
    let base = format!("state.json.damaged-{}", format_utc_timestamp(clock.now()));
    let mut candidate = location.dir.join(&base);
    let mut n = 2u32;
    loop {
        match fs::symlink_metadata(&candidate) {
            Ok(_) => {
                candidate = location.dir.join(format!("{base}-{n}"));
                n += 1;
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(candidate),
            Err(err) => return Err(err),
        }
    }
}

/// The default state, pretty-printed with a trailing newline.
fn write_default(location: &StateLocation) -> io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(&SavedState::default()).map_err(io::Error::other)?;
    bytes.push(b'\n');
    write_atomic(&location.dir, "state.json", &bytes, &mut no_hook)
}

/// Where the per-user state lives (contracts/state-store.md "Directory contents").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateLocation {
    pub dir: PathBuf,
    pub state_file: PathBuf,
    pub temp_file: PathBuf,
    pub lock_file: PathBuf,
}

impl StateLocation {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            state_file: dir.join("state.json"),
            temp_file: dir.join("state.json.tmp"),
            lock_file: dir.join("oxherd.lock"),
            dir,
        }
    }
}

/// Make the state directory exist, be private, and be usable (launch step 2).
///
/// Missing parents get default modes. A directory created here gets mode `0700`; an existing one
/// loses its group and other bits. Any failure is `StateDirUnusable`.
pub fn prepare_dir(location: &StateLocation) -> Result<(), LaunchError> {
    prepare(&location.dir).map_err(|source| LaunchError::StateDirUnusable {
        path: location.dir.clone(),
        source,
    })
}

fn prepare(dir: &Path) -> io::Result<()> {
    match fs::metadata(dir) {
        Ok(meta) if !meta.is_dir() => {
            return Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                "exists and is not a directory",
            ));
        }
        Ok(meta) => {
            let mode = meta.permissions().mode();
            if mode & 0o077 != 0 {
                fs::set_permissions(dir, fs::Permissions::from_mode(mode & !0o077))?;
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            if let Some(parent) = dir.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::DirBuilder::new().mode(0o700).create(dir)?;
            // The creation mode is filtered by the umask; make it exactly 0700.
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        Err(err) => return Err(err),
    }
    access(dir, Access::WRITE_OK | Access::EXEC_OK).map_err(io::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn location_names() {
        let loc = StateLocation::new(PathBuf::from("/s/oxherd"));
        assert_eq!(loc.state_file, PathBuf::from("/s/oxherd/state.json"));
        assert_eq!(loc.temp_file, PathBuf::from("/s/oxherd/state.json.tmp"));
        assert_eq!(loc.lock_file, PathBuf::from("/s/oxherd/oxherd.lock"));
    }

    #[test]
    fn creates_missing_directory_with_mode_0700() {
        let tmp = tempfile::tempdir().unwrap();
        let loc = StateLocation::new(tmp.path().join("a/b/oxherd"));
        prepare_dir(&loc).unwrap();
        assert!(loc.dir.is_dir());
        assert_eq!(mode_of(&loc.dir), 0o700);
    }

    #[test]
    fn existing_0755_directory_becomes_0700() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("oxherd");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        prepare_dir(&StateLocation::new(dir.clone())).unwrap();
        assert_eq!(mode_of(&dir), 0o700);
    }

    #[test]
    fn existing_private_directory_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("oxherd");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        prepare_dir(&StateLocation::new(dir.clone())).unwrap();
        assert_eq!(mode_of(&dir), 0o700);
    }

    #[test]
    fn file_in_place_of_directory_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("oxherd");
        fs::write(&dir, b"x").unwrap();
        let err = prepare_dir(&StateLocation::new(dir.clone())).unwrap_err();
        assert!(
            matches!(&err, LaunchError::StateDirUnusable { path, .. } if *path == dir),
            "{err:?}"
        );
    }

    #[test]
    fn file_in_place_of_parent_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().join("home");
        fs::write(&parent, b"x").unwrap();
        let err = prepare_dir(&StateLocation::new(parent.join("oxherd"))).unwrap_err();
        assert!(
            matches!(err, LaunchError::StateDirUnusable { .. }),
            "{err:?}"
        );
    }

    #[test]
    fn read_only_parent_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().join("ro");
        fs::create_dir(&parent).unwrap();
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o500)).unwrap();
        // A user who bypasses permission checks (root) cannot produce this failure.
        let bypassed = fs::File::create(parent.join("probe")).is_ok();
        let result = prepare_dir(&StateLocation::new(parent.join("oxherd")));
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
        if bypassed {
            return;
        }
        assert!(
            matches!(result, Err(LaunchError::StateDirUnusable { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn unwritable_existing_directory_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("oxherd");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
        let bypassed = fs::File::create(dir.join("probe")).is_ok();
        let result = prepare_dir(&StateLocation::new(dir.clone()));
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        if bypassed {
            return;
        }
        assert!(
            matches!(result, Err(LaunchError::StateDirUnusable { .. })),
            "{result:?}"
        );
    }

    // ---- load classification ----

    use crate::clock::FixedClock;
    use std::time::{Duration, UNIX_EPOCH};

    fn load_bytes(bytes: &[u8]) -> LoadOutcome {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("state.json");
        fs::write(&file, bytes).unwrap();
        load(&file)
    }

    fn damaged_error(bytes: &[u8]) -> String {
        match load_bytes(bytes) {
            LoadOutcome::Damaged { error } => error,
            other => panic!("expected Damaged for {bytes:?}, got {other:?}"),
        }
    }

    #[test]
    fn an_absent_file_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(&tmp.path().join("state.json")), LoadOutcome::Missing);
    }

    #[test]
    fn version_1_is_valid_and_unknown_fields_are_ignored() {
        let empty = SavedState {
            version: 1,
            next_project_id: 1,
            projects: Vec::new(),
        };
        assert_eq!(
            load_bytes(b"{\"version\": 1}"),
            LoadOutcome::Valid(empty.clone())
        );
        assert_eq!(
            load_bytes(b"{\"version\":1,\"projects\":[1,2],\"x\":{\"y\":null}}"),
            LoadOutcome::Valid(empty)
        );
    }

    #[test]
    fn a_newer_version_is_newer_whatever_else_the_file_holds() {
        assert_eq!(
            load_bytes(b"{\"version\":3}"),
            LoadOutcome::Newer { found: 3 }
        );
        assert_eq!(
            load_bytes(b"{\"version\":99,\"x\":1}"),
            LoadOutcome::Newer { found: 99 }
        );
        // Larger than `u32`: still newer.
        assert_eq!(
            load_bytes(b"{\"version\":4294967296}"),
            LoadOutcome::Newer {
                found: 4_294_967_296
            }
        );
    }

    #[test]
    fn damaged_inputs_carry_their_reason() {
        assert_eq!(damaged_error(b""), "the file is empty");
        assert_eq!(
            damaged_error(b"not json"),
            serde_json::from_slice::<serde_json::Value>(b"not json")
                .unwrap_err()
                .to_string()
        );
        assert_eq!(damaged_error(b"[]"), "the file does not hold a JSON object");
        assert_eq!(
            damaged_error(b"\"text\""),
            "the file does not hold a JSON object"
        );
        assert_eq!(damaged_error(b"{}"), "\"version\" is missing");
        assert_eq!(
            damaged_error(b"{\"version\":\"1\"}"),
            "\"version\" is not an unsigned integer"
        );
        assert_eq!(
            damaged_error(b"{\"version\":-1}"),
            "\"version\" is not an unsigned integer"
        );
        assert_eq!(
            damaged_error(b"{\"version\":1.5}"),
            "\"version\" is not an unsigned integer"
        );
        assert_eq!(damaged_error(b"{\"version\":0}"), "\"version\" is 0");
    }

    #[test]
    fn a_directory_or_unreadable_file_is_damaged_with_the_os_error() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("state.json");
        fs::create_dir(&file).unwrap();
        let expected = io::Error::from_raw_os_error(21).to_string();
        assert_eq!(load(&file), LoadOutcome::Damaged { error: expected });
    }

    #[test]
    fn the_temp_file_and_damaged_copies_are_never_read() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("state.json.tmp"), b"garbage").unwrap();
        fs::write(tmp.path().join("state.json.damaged-20260101T000000Z"), b"x").unwrap();
        assert_eq!(load(&tmp.path().join("state.json")), LoadOutcome::Missing);
    }

    // ---- load_or_create ----

    const FIXED_TIMESTAMP: &str = "20261214T090807Z";

    /// contracts/state-store.md "Default".
    const DEFAULT_TEXT: &str =
        "{\n  \"version\": 2,\n  \"next_project_id\": 1,\n  \"projects\": []\n}\n";

    fn clock() -> FixedClock {
        FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_287))
    }

    fn location(tmp: &tempfile::TempDir) -> StateLocation {
        let location = StateLocation::new(tmp.path().join("oxherd"));
        prepare_dir(&location).unwrap();
        location
    }

    fn copy_name(suffix: &str) -> String {
        format!("state.json.damaged-{FIXED_TIMESTAMP}{suffix}")
    }

    #[test]
    fn a_missing_file_is_created_with_the_default_state_and_mode_0600() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.state, SavedState::default());
        assert_eq!(loaded.damaged, None);
        assert_eq!(
            fs::read_to_string(&location.state_file).unwrap(),
            DEFAULT_TEXT
        );
        assert_eq!(mode_of(&location.state_file), 0o600);
        assert!(!location.temp_file.exists());
    }

    #[test]
    fn a_valid_file_is_not_touched() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"{\"version\":1,\"x\":2}").unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        assert_eq!(
            fs::read(&location.state_file).unwrap(),
            b"{\"version\":1,\"x\":2}"
        );
    }

    #[test]
    fn a_damaged_file_is_renamed_aside_and_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"not json").unwrap();
        fs::set_permissions(&location.state_file, fs::Permissions::from_mode(0o640)).unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        let copy = location.dir.join(copy_name(""));
        let damaged = loaded.damaged.unwrap();
        assert_eq!(damaged.path, copy);
        assert!(damaged.error.contains("expected"), "{}", damaged.error);
        assert_eq!(fs::read(&copy).unwrap(), b"not json");
        // The copy keeps the mode it had; the replacement is private.
        assert_eq!(mode_of(&copy), 0o640);
        assert_eq!(
            fs::read_to_string(&location.state_file).unwrap(),
            DEFAULT_TEXT
        );
        assert_eq!(mode_of(&location.state_file), 0o600);
    }

    #[test]
    fn taken_damaged_names_are_skipped_never_overwritten() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(location.dir.join(copy_name("")), b"first").unwrap();
        fs::write(location.dir.join(copy_name("-2")), b"second").unwrap();
        fs::write(&location.state_file, b"[]").unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(
            loaded.damaged.unwrap().path,
            location.dir.join(copy_name("-3"))
        );
        assert_eq!(
            fs::read(location.dir.join(copy_name(""))).unwrap(),
            b"first"
        );
        assert_eq!(
            fs::read(location.dir.join(copy_name("-2"))).unwrap(),
            b"second"
        );
        assert_eq!(fs::read(location.dir.join(copy_name("-3"))).unwrap(), b"[]");
    }

    #[test]
    fn a_dangling_symlink_counts_as_a_taken_name() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        std::os::unix::fs::symlink("/nonexistent/target", location.dir.join(copy_name("")))
            .unwrap();
        fs::write(&location.state_file, b"[]").unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(
            loaded.damaged.unwrap().path,
            location.dir.join(copy_name("-2"))
        );
    }

    #[test]
    fn a_newer_file_fails_launch_and_stays_exactly_as_it_was() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"{\"version\":7,\"x\":1}").unwrap();

        let err = load_or_create(&location, &clock()).unwrap_err();

        assert!(
            matches!(
                &err,
                LaunchError::StateFromNewerVersion { path, found: 7, supported: 2 }
                    if *path == location.state_file
            ),
            "{err:?}"
        );
        assert_eq!(
            fs::read(&location.state_file).unwrap(),
            b"{\"version\":7,\"x\":1}"
        );
        let names: Vec<_> = fs::read_dir(&location.dir).unwrap().collect();
        assert_eq!(names.len(), 1, "{names:?}");
    }

    #[test]
    fn a_failed_write_is_state_unusable() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        // A directory where the temp file goes: removing it as a file fails.
        fs::create_dir(&location.temp_file).unwrap();

        let err = load_or_create(&location, &clock()).unwrap_err();

        assert!(
            matches!(&err, LaunchError::StateUnusable { path, .. } if *path == location.state_file),
            "{err:?}"
        );
    }

    #[test]
    fn a_failed_write_after_the_rename_keeps_the_damaged_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"not json").unwrap();
        fs::create_dir(&location.temp_file).unwrap();

        let err = load_or_create(&location, &clock()).unwrap_err();

        assert!(matches!(err, LaunchError::StateUnusable { .. }), "{err:?}");
        assert_eq!(
            fs::read(location.dir.join(copy_name(""))).unwrap(),
            b"not json"
        );
    }

    // ---- version 2 ----

    fn stored(id: u64, name: &str, path: &str, repository: bool, folded: bool) -> StoredProject {
        StoredProject {
            id,
            name: name.to_string(),
            path: path.to_string(),
            repository,
            folded,
        }
    }

    fn state_text(next: u64, projects: &[StoredProject]) -> String {
        let state = SavedState {
            version: 2,
            next_project_id: next,
            projects: projects.to_vec(),
        };
        serde_json::to_string_pretty(&state).unwrap()
    }

    fn two_projects() -> Vec<StoredProject> {
        vec![
            stored(1, "api", "/home/dev/code/api", true, false),
            stored(2, "notes", "/home/dev/notes", false, true),
        ]
    }

    #[test]
    fn a_valid_version_2_file_loads_with_its_projects() {
        let text = state_text(3, &two_projects());
        assert_eq!(
            load_bytes(text.as_bytes()),
            LoadOutcome::Valid(SavedState {
                version: 2,
                next_project_id: 3,
                projects: two_projects(),
            })
        );
    }

    #[test]
    fn version_2_unknown_fields_are_ignored_and_not_written_back() {
        let text = r#"{"version":2,"next_project_id":2,"extra":1,"projects":[
            {"id":1,"name":"api","path":"/a","repository":true,"folded":false,"color":"red"}]}"#;
        let LoadOutcome::Valid(state) = load_bytes(text.as_bytes()) else {
            panic!("expected Valid");
        };
        let written = serde_json::to_string(&state).unwrap();
        assert!(
            !written.contains("extra") && !written.contains("color"),
            "{written}"
        );
    }

    #[test]
    fn the_default_and_pretty_output_match_the_contract_field_order() {
        let text = serde_json::to_string_pretty(&SavedState::default()).unwrap();
        assert_eq!(text + "\n", DEFAULT_TEXT);
        let text = serde_json::to_string_pretty(&SavedState {
            version: 2,
            next_project_id: 3,
            projects: two_projects(),
        })
        .unwrap();
        let order: Vec<usize> = [
            "\"version\"",
            "\"next_project_id\"",
            "\"projects\"",
            "\"id\"",
            "\"name\"",
            "\"path\"",
            "\"repository\"",
            "\"folded\"",
        ]
        .iter()
        .map(|key| text.find(key).unwrap())
        .collect();
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    }

    #[test]
    fn a_version_2_body_that_does_not_deserialize_is_damaged_with_the_serde_error() {
        assert_eq!(
            damaged_error(b"{\"version\":2,\"next_project_id\":1}"),
            "missing field `projects`"
        );
        assert_eq!(
            damaged_error(b"{\"version\":2,\"projects\":[]}"),
            "missing field `next_project_id`"
        );
        assert!(
            damaged_error(
                br#"{"version":2,"next_project_id":2,"projects":[{"id":"1","name":"a","path":"/a","repository":true,"folded":false}]}"#
            )
            .starts_with("invalid type: string \"1\"")
        );
    }

    #[test]
    fn every_broken_rule_is_damaged_with_its_exact_reason() {
        let long = "x".repeat(256);
        let cases: Vec<(String, &str)> = vec![
            (state_text(0, &[]), "\"next_project_id\" is 0"),
            (
                state_text(2, &[stored(0, "a", "/a", true, false)]),
                "projects[0]: \"id\" is 0",
            ),
            (
                state_text(3, &[stored(5, "a", "/a", true, false)]),
                "projects[0]: \"id\" 5 is not below \"next_project_id\" 3",
            ),
            (
                state_text(
                    3,
                    &[
                        stored(1, "a", "/a", true, false),
                        stored(1, "b", "/b", true, false),
                    ],
                ),
                "projects[1]: \"id\" 1 duplicates projects[0]",
            ),
            (
                state_text(2, &[stored(1, "a", "rel/a", true, false)]),
                "projects[0]: \"path\" is not absolute: rel/a",
            ),
            (
                state_text(
                    3,
                    &[
                        stored(1, "a", "/tmp/x/api", true, false),
                        stored(2, "b", "/tmp/x/API", true, false),
                    ],
                ),
                "projects[1]: \"path\" duplicates projects[0] (/tmp/x/api)",
            ),
            (
                state_text(2, &[stored(1, "", "/a", true, false)]),
                "projects[0]: \"name\" is empty",
            ),
            (
                state_text(2, &[stored(1, "  ", "/a", true, false)]),
                "projects[0]: \"name\" is empty",
            ),
            (
                state_text(2, &[stored(1, "a\u{0}b", "/a", true, false)]),
                "projects[0]: \"name\" contains control characters",
            ),
            (
                state_text(2, &[stored(1, &long, "/a", true, false)]),
                "projects[0]: \"name\" is longer than 255 characters",
            ),
            (
                state_text(2, &[stored(1, " a", "/a", true, false)]),
                "projects[0]: \"name\" has surrounding whitespace",
            ),
        ];
        for (text, reason) in cases {
            assert_eq!(damaged_error(text.as_bytes()), reason);
        }
    }

    #[test]
    fn the_first_broken_rule_in_array_order_is_reported() {
        // Entry 1 has a bad name and entry 2 a duplicate id: entry 1 comes first.
        let text = state_text(
            4,
            &[
                stored(1, "a", "/a", true, false),
                stored(2, "", "/b", true, false),
                stored(1, "c", "/c", true, false),
            ],
        );
        assert_eq!(
            damaged_error(text.as_bytes()),
            "projects[1]: \"name\" is empty"
        );
    }

    #[test]
    fn a_name_of_255_wide_characters_is_valid() {
        let name = "日".repeat(255);
        let text = state_text(2, &[stored(1, &name, "/a", true, false)]);
        assert!(matches!(load_bytes(text.as_bytes()), LoadOutcome::Valid(_)));
    }

    #[test]
    fn saved_state_and_project_list_convert_both_ways_without_loss() {
        let state = SavedState {
            version: 2,
            next_project_id: 7,
            projects: two_projects(),
        };
        let list = ProjectList::from(&state);
        assert_eq!(list.next_id, 7);
        assert_eq!(list.projects[1].id, ProjectId(2));
        assert_eq!(list.projects[1].name, "notes");
        assert!(list.projects[1].folded);
        assert_eq!(SavedState::from(&list), state);
    }

    #[test]
    fn an_empty_list_converts_to_the_default_state() {
        assert_eq!(
            SavedState::from(&ProjectList::default()),
            SavedState::default()
        );
    }

    #[test]
    fn a_version_1_file_is_valid_not_rewritten_and_not_damaged() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location(&tmp);
        fs::write(&location.state_file, b"{\"version\":1,\"projects\":[1,2]}").unwrap();

        let loaded = load_or_create(&location, &clock()).unwrap();

        assert_eq!(loaded.damaged, None);
        assert_eq!(ProjectList::from(&loaded.state), ProjectList::default());
        assert_eq!(
            fs::read(&location.state_file).unwrap(),
            b"{\"version\":1,\"projects\":[1,2]}"
        );
    }
}
