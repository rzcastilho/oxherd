//! The production writer: appends entries to `activity.log` in the state directory (research
//! R-10). Every I/O error ends the entry silently, and the next entry starts again (FR-018).

use std::fmt::{self, Debug};
use std::fs::{File, OpenOptions, Permissions};
use std::io::{self, Write as _};
use std::os::unix::fs::{FileExt as _, OpenOptionsExt, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::encode::encode;
use super::{ActivityLog, Entry};
use crate::store::{WriteStep, no_hook, write_atomic};

/// The name of the log file in the state directory (`Log.Location`).
const FILE_NAME: &str = "activity.log";

/// Where [`FileLog`] writes: `<dir>/activity.log`. The only place the file name is joined to a
/// directory, so a reader of the location cannot differ from the writer.
pub fn log_path(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

type Hook = Box<dyn FnMut(WriteStep) -> io::Result<()>>;

/// The size limit of the log file in bytes (`Log.Size limit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogLimit(u64);

impl LogLimit {
    /// 1 MiB.
    pub const DEFAULT: LogLimit = LogLimit(1_048_576);
    /// The smallest limit. With it, [`LogLimit::keep`] is more than one longest entry, so the
    /// newest entry always fits after a trim (A-2).
    pub const MIN_LIMIT: u64 = 8_192;

    /// A limit of `bytes`, raised to [`LogLimit::MIN_LIMIT`] when smaller.
    pub fn new(bytes: u64) -> Self {
        Self(bytes.max(Self::MIN_LIMIT))
    }

    /// The size a trim cuts to, including the new entry (`Log.Trim target`, A-P7).
    pub fn keep(self) -> u64 {
        self.0.saturating_mul(3) / 4
    }
}

/// Appends entries to `<dir>/activity.log`. It holds no open file and no buffer: each entry opens
/// the file, writes one line, and closes it, so a deleted or replaced file needs no repair.
pub struct FileLog {
    dir: PathBuf,
    limit: LogLimit,
    hook: Option<Hook>,
}

impl Debug for FileLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileLog")
            .field("dir", &self.dir)
            .field("limit", &self.limit)
            .field("hook", &self.hook.as_ref().map(|_| "<hook>"))
            .finish()
    }
}

impl FileLog {
    pub fn new(dir: PathBuf) -> Self {
        Self::with_limit(dir, LogLimit::DEFAULT)
    }

    pub fn with_limit(dir: PathBuf, limit: LogLimit) -> Self {
        Self {
            dir,
            limit,
            hook: None,
        }
    }

    /// A log whose trims call `hook` after every write step, to reproduce an interruption in tests.
    pub fn with_hook(
        dir: PathBuf,
        limit: LogLimit,
        hook: impl FnMut(WriteStep) -> io::Result<()> + 'static,
    ) -> Self {
        Self {
            dir,
            limit,
            hook: Some(Box::new(hook)),
        }
    }

    /// Writes one entry. Any error drops it.
    fn append(&mut self, at: SystemTime, entry: &Entry) -> io::Result<()> {
        let mut line = encode(at, entry);
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .mode(0o600)
            .open(log_path(&self.dir))?;
        let metadata = file.metadata()?;
        let length = metadata.len();

        // A file that already existed with a wider mode, or that a umask widened, is narrowed
        // before anything is written (FR-016).
        if metadata.permissions().mode() & 0o777 != 0o600 {
            file.set_permissions(Permissions::from_mode(0o600))?;
        }

        // A partial last line never joins the new entry (FR-014).
        let separated = length > 0 && last_byte(&file, length)? != b'\n';
        let prefix = u64::from(separated);

        if length + prefix + line.len() as u64 > self.limit.0 {
            let mut bytes = self.kept_tail(&file, length, separated, line.len())?;
            if !bytes.is_empty() && !bytes.ends_with(b"\n") {
                bytes.push(b'\n');
            }
            bytes.append(&mut line);
            return self.replace(&bytes);
        }
        if separated {
            line.insert(0, b'\n');
        }
        file.write_all(&line)
    }

    /// The newest whole lines of the file that fit in the trim target with a new line of
    /// `new_len` bytes (research R-11). Only that tail is read, however large the file is.
    fn kept_tail(
        &self,
        file: &File,
        length: u64,
        separated: bool,
        new_len: usize,
    ) -> io::Result<Vec<u8>> {
        let budget = self
            .limit
            .keep()
            .saturating_sub(new_len as u64)
            .saturating_sub(u64::from(separated))
            .min(length);
        let start = length - budget;
        // One byte earlier than the tail, to see whether the tail starts at a line start.
        let read_from = start.saturating_sub(1);
        let mut buffer = vec![0; (length - read_from) as usize];
        file.read_exact_at(&mut buffer, read_from)?;
        if start == 0 {
            return Ok(buffer);
        }
        let mut tail = buffer.split_off(1);
        if buffer[0] != b'\n' {
            // The tail starts inside a line: that line is cut, so it goes.
            let cut = tail
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(tail.len(), |at| at + 1);
            tail.drain(..cut);
        }
        Ok(tail)
    }

    /// Replaces the file with `bytes` in one atomic step (`Log.Temp file`).
    fn replace(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut none = no_hook;
        let hook: &mut dyn FnMut(WriteStep) -> io::Result<()> = match self.hook.as_mut() {
            Some(hook) => hook.as_mut(),
            None => &mut none,
        };
        write_atomic(&self.dir, FILE_NAME, bytes, hook)
    }
}

/// The last byte of `file`, which is `length` bytes long and not empty.
fn last_byte(file: &File, length: u64) -> io::Result<u8> {
    let mut byte = [0];
    file.read_exact_at(&mut byte, length - 1)?;
    Ok(byte[0])
}

impl ActivityLog for FileLog {
    fn record(&mut self, at: SystemTime, entry: &Entry) {
        // The entry is dropped on an error; the next one tries again (FR-018).
        let _ = self.append(at, entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::WriteStep;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, UNIX_EPOCH};
    use tempfile::TempDir;

    fn stopped(session: &str) -> Entry {
        Entry::SessionStopped {
            session: session.to_string(),
            project: None,
        }
    }

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn lines(dir: &TempDir) -> Vec<String> {
        fs::read_to_string(dir.path().join(FILE_NAME))
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn file_log_writes_to_log_path() {
        let dir = TempDir::new().unwrap();
        assert_eq!(log_path(dir.path()), dir.path().join("activity.log"));
        assert!(!log_path(dir.path()).exists());
        let mut log = FileLog::new(dir.path().to_path_buf());
        log.record(at(1), &stopped("a"));
        assert!(log_path(dir.path()).is_file());
    }

    #[test]
    fn two_entries_append_as_two_lines_in_order() {
        let dir = TempDir::new().unwrap();
        let mut log = FileLog::new(dir.path().to_path_buf());
        log.record(at(1), &stopped("a"));
        log.record(at(2), &stopped("b"));
        let lines = lines(&dir);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("\"session\":\"a\""), "{}", lines[0]);
        assert!(lines[1].contains("\"session\":\"b\""), "{}", lines[1]);
    }

    #[test]
    fn deleted_file_is_created_again() {
        let dir = TempDir::new().unwrap();
        let mut log = FileLog::new(dir.path().to_path_buf());
        log.record(at(1), &stopped("a"));
        fs::remove_file(dir.path().join(FILE_NAME)).unwrap();
        log.record(at(2), &stopped("b"));
        let lines = lines(&dir);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("\"session\":\"b\""), "{}", lines[0]);
    }

    #[test]
    fn unwritable_path_drops_the_entry_without_panic() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        fs::create_dir(&path).unwrap();
        let mut log = FileLog::new(dir.path().to_path_buf());
        log.record(at(1), &stopped("dropped"));
        assert!(path.is_dir());
        fs::remove_dir(&path).unwrap();
        log.record(at(2), &stopped("kept"));
        let lines = lines(&dir);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("\"session\":\"kept\""), "{}", lines[0]);
    }

    #[test]
    fn a_missing_directory_drops_the_entry_without_panic() {
        let dir = TempDir::new().unwrap();
        let mut log = FileLog::new(dir.path().join("absent"));
        log.record(at(1), &stopped("a"));
        assert!(!dir.path().join("absent").exists());
    }

    const LIMIT: u64 = 8_192;

    fn numbered(i: usize) -> Entry {
        stopped(&format!("s{i}"))
    }

    fn line_of(i: usize) -> Vec<u8> {
        encode(at(i as u64), &numbered(i))
    }

    fn index_of(line: &str) -> usize {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        value["session"].as_str().unwrap()[1..].parse().unwrap()
    }

    fn bytes(dir: &TempDir) -> Vec<u8> {
        fs::read(dir.path().join(FILE_NAME)).unwrap()
    }

    fn seed(dir: &TempDir, content: &[u8]) {
        fs::write(dir.path().join(FILE_NAME), content).unwrap();
    }

    /// `count` whole numbered lines, as one buffer.
    fn seeded_lines(count: usize) -> Vec<u8> {
        (0..count).flat_map(line_of).collect()
    }

    #[test]
    fn log_limit_below_the_minimum_is_raised() {
        assert_eq!(LogLimit::new(0), LogLimit::new(LogLimit::MIN_LIMIT));
        assert_eq!(LogLimit::new(100).0, LogLimit::MIN_LIMIT);
        assert_eq!(
            LogLimit::new(LogLimit::MIN_LIMIT - 1).0,
            LogLimit::MIN_LIMIT
        );
        assert_eq!(LogLimit::new(LogLimit::MIN_LIMIT).0, 8_192);
        assert_eq!(LogLimit::new(20_000).0, 20_000);
        assert_eq!(LogLimit::new(u64::MAX).0, u64::MAX);
        assert_eq!(LogLimit::DEFAULT.0, 1_048_576);
    }

    #[test]
    fn ten_limits_of_entries_stay_bounded_after_every_write() {
        for limit in [8_192_u64, 16_384] {
            let dir = TempDir::new().unwrap();
            let mut log = FileLog::with_limit(dir.path().to_path_buf(), LogLimit::new(limit));
            let mut written = 0_u64;
            let mut count = 0;
            let mut first = 0;
            let mut before = 0;
            while written < limit * 10 {
                let line = line_of(count);
                log.record(at(count as u64), &numbered(count));
                written += line.len() as u64;

                let content = bytes(&dir);
                assert!(content.len() as u64 <= limit, "{} > {limit}", content.len());
                let text = String::from_utf8(content.clone()).unwrap();
                let lines: Vec<&str> = text.lines().collect();
                assert_eq!(format!("{}\n", lines.last().unwrap()).as_bytes(), line);
                for l in &lines {
                    serde_json::from_str::<serde_json::Value>(l).unwrap();
                }
                let now_first = index_of(lines[0]);
                if (content.len() as u64) < before {
                    assert!(now_first > first, "a trim must drop the oldest lines");
                }
                first = now_first;
                before = content.len() as u64;
                count += 1;
            }
            assert!(first > 0, "the oldest entries are gone");
        }
    }

    #[test]
    fn trim_keeps_newest_whole_lines_within_three_quarters() {
        assert_eq!(LogLimit::new(LIMIT).keep(), 6_144);
        assert_eq!(LogLimit::DEFAULT.keep(), 786_432);

        let dir = TempDir::new().unwrap();
        let limit = LogLimit::new(LIMIT);
        let mut log = FileLog::with_limit(dir.path().to_path_buf(), limit);
        let mut shrunk = false;
        let mut previous = 0;
        for i in 0..300 {
            log.record(at(i as u64), &numbered(i));
            let len = bytes(&dir).len() as u64;
            if len < previous {
                shrunk = true;
                assert!(len <= limit.keep(), "{len} > {}", limit.keep());
                // The newest lines that fit are kept: one more line would pass the target.
                let text = String::from_utf8(bytes(&dir)).unwrap();
                let first = index_of(text.lines().next().unwrap());
                assert!(len + line_of(first - 1).len() as u64 > limit.keep());
            }
            previous = len;
        }
        assert!(shrunk);
        let text = String::from_utf8(bytes(&dir)).unwrap();
        let indexes: Vec<usize> = text.lines().map(index_of).collect();
        assert_eq!(*indexes.last().unwrap(), 299);
        assert!(indexes.windows(2).all(|pair| pair[1] == pair[0] + 1));
    }

    #[test]
    fn oversized_existing_file_is_trimmed_at_next_write() {
        let dir = TempDir::new().unwrap();
        let mut content = Vec::new();
        let mut i = 0;
        while content.len() < 100 * 1024 {
            content.extend(line_of(i));
            i += 1;
        }
        seed(&dir, &content);
        let mut log = FileLog::with_limit(dir.path().to_path_buf(), LogLimit::new(LIMIT));
        log.record(at(9_999), &stopped("new"));
        let after = bytes(&dir);
        assert!(after.len() <= 6_144, "{}", after.len());
        let newest = encode(at(9_999), &stopped("new"));
        assert!(after.ends_with(&newest));
        assert!(content.ends_with(&after[..after.len() - newest.len()]));
    }

    #[test]
    fn partial_last_line_gets_a_newline_before_the_entry() {
        let dir = TempDir::new().unwrap();
        seed(&dir, b"{\"time\":\"cut");
        let mut log = FileLog::new(dir.path().to_path_buf());
        log.record(at(1), &stopped("a"));
        let mut expected = b"{\"time\":\"cut\n".to_vec();
        expected.extend(encode(at(1), &stopped("a")));
        assert_eq!(bytes(&dir), expected);
    }

    #[test]
    fn partial_last_line_before_a_trim_is_separated_too() {
        let dir = TempDir::new().unwrap();
        let mut content = seeded_lines(200);
        content.extend(b"{\"partial\"");
        seed(&dir, &content);
        let mut log = FileLog::with_limit(dir.path().to_path_buf(), LogLimit::new(LIMIT));
        log.record(at(1), &stopped("a"));
        let after = bytes(&dir);
        assert!(after.len() <= 6_144);
        let text = String::from_utf8(after).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(text.ends_with('\n'));
        assert_eq!(lines[lines.len() - 2], "{\"partial\"");
        assert!(lines[lines.len() - 1].contains("\"session\":\"a\""));
    }

    #[test]
    fn partial_line_at_the_cut_is_never_kept() {
        let dir = TempDir::new().unwrap();
        let content = seeded_lines(200);
        let whole: Vec<Vec<u8>> = (0..200).map(line_of).collect();
        seed(&dir, &content);
        let mut log = FileLog::with_limit(dir.path().to_path_buf(), LogLimit::new(LIMIT));
        log.record(at(1), &stopped("a"));
        let after = bytes(&dir);
        let newest = encode(at(1), &stopped("a"));
        let kept = &after[..after.len() - newest.len()];
        assert!(!kept.is_empty());
        // Every kept line is one whole seeded line.
        let mut rest = kept;
        while !rest.is_empty() {
            let end = rest.iter().position(|b| *b == b'\n').unwrap() + 1;
            assert!(whole.iter().any(|l| l == &rest[..end]), "cut line kept");
            rest = &rest[end..];
        }
    }

    #[test]
    fn non_utf8_and_non_json_lines_are_ordinary_lines() {
        let dir = TempDir::new().unwrap();
        let mut content = Vec::new();
        while content.len() < 20_000 {
            content.extend(b"\xff\xfe not json \x80\n");
            content.extend(b"plain text\n");
        }
        seed(&dir, &content);
        let mut log = FileLog::with_limit(dir.path().to_path_buf(), LogLimit::new(LIMIT));
        log.record(at(1), &stopped("a"));
        let after = bytes(&dir);
        let newest = encode(at(1), &stopped("a"));
        assert!(after.len() <= 6_144);
        assert!(after.ends_with(&newest));
        let kept = &after[..after.len() - newest.len()];
        assert!(kept.starts_with(b"\xff\xfe not json \x80\n") || kept.starts_with(b"plain text\n"));
        assert!(kept.ends_with(b"\n"));
    }

    /// Seeds an oversized log, then records one entry and stops after `stop_after`.
    fn interrupted_trim(dir: &TempDir, stop_after: WriteStep) {
        seed(dir, &seeded_lines(200));
        let mut log = FileLog::with_hook(
            dir.path().to_path_buf(),
            LogLimit::new(LIMIT),
            move |step| {
                if step == stop_after {
                    Err(std::io::Error::other("stopped"))
                } else {
                    Ok(())
                }
            },
        );
        log.record(at(1), &stopped("a"));
    }

    #[test]
    fn interrupted_trim_leaves_previous_log_readable() {
        let old = seeded_lines(200);
        let expected_dir = TempDir::new().unwrap();
        seed(&expected_dir, &old);
        FileLog::with_limit(expected_dir.path().to_path_buf(), LogLimit::new(LIMIT))
            .record(at(1), &stopped("a"));
        let new = bytes(&expected_dir);
        assert_ne!(new, old);

        let steps = [
            (WriteStep::TempCreated, &old),
            (WriteStep::TempWritten, &old),
            (WriteStep::TempFlushed, &old),
            (WriteStep::Renamed, &new),
            (WriteStep::DirFlushed, &new),
        ];
        for (stop_after, expected) in steps {
            let dir = TempDir::new().unwrap();
            interrupted_trim(&dir, stop_after);
            assert_eq!(&bytes(&dir), expected, "stopped after {stop_after:?}");
        }
    }

    #[test]
    fn a_hooked_log_hides_the_closure_in_debug() {
        let dir = TempDir::new().unwrap();
        let plain = format!("{:?}", FileLog::new(dir.path().to_path_buf()));
        assert!(plain.contains("hook: None"), "{plain}");
        let hooked = format!(
            "{:?}",
            FileLog::with_hook(dir.path().to_path_buf(), LogLimit::DEFAULT, |_| Ok(()))
        );
        assert!(hooked.contains("<hook>"), "{hooked}");
    }

    #[test]
    fn new_file_has_mode_0600() {
        let dir = TempDir::new().unwrap();
        let mut log = FileLog::new(dir.path().to_path_buf());
        log.record(at(1), &stopped("a"));
        let mode = fs::metadata(dir.path().join(FILE_NAME))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn wider_mode_is_narrowed_before_the_next_entry() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut log = FileLog::new(dir.path().to_path_buf());
        log.record(at(1), &stopped("a"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        log.record(at(2), &stopped("b"));
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(lines(&dir).len(), 2);
    }
}
