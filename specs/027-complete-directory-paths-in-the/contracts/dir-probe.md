# Contract: Directory listing and the off-path reader

Internal Rust interfaces between the UI and the file system. Data types: [data-model.md](../data-model.md) §1–2.

## 1. `DirProbe::read_entries`

```rust
pub trait DirProbe: Debug {
    // … existing: canonicalize, metadata_is_dir, list, git_entry
    /// Up to `limit` raw entries of `dir`, and whether more exist. Read-only.
    fn read_entries(&self, dir: &Path, limit: usize) -> io::Result<DirListing>;
}
```

| Case | Result |
|---|---|
| `dir` missing, not a directory, or not readable | `Err(io::Error)` from `read_dir` (OS text kept). |
| Entry is a directory | `RawEntry { is_dir: true }` |
| Entry is a link to a directory | `is_dir: true`, `name` is the link name |
| Entry is a file, a link to a file, or a broken link | `is_dir: false` |
| Iterator item is `Err` (vanished / unreadable entry) | not in `entries`; counts toward `limit`; not an error |
| More than `limit` items | `entries` holds the items of the first `limit` reads; `more: true` |

Guarantees: never writes, renames, creates, or deletes; never panics; no `cfg(target_os)`.

Forwarders: `impl DirProbe for Arc<T>` and the test `Rc<T>` forward the call.
Fakes: `ScriptedProbe.read_entries: Result<DirListing, Fault>` (default `Ok(DirListing::default())`),
`ScriptedProbe.listed: RefCell<Vec<PathBuf>>`; `PathProbe` returns `Unsupported`.

Required test (C-13): a real temporary directory with a file `f`, a directory `d`, a link `l → d`,
and a broken link `b → nowhere` gives four entries whose `is_dir`, by name, are
`b: false, d: true, f: false, l: true`; with `limit = 2`, `entries.len() == 2` and `more == true`.

## 2. `DirReader`

```rust
pub const READ_LIMIT: usize = 5_000;
pub const COMPLETION_TIMEOUT: Duration = Duration::from_secs(2);
pub const READ_POLL: Duration = Duration::from_millis(25);

pub trait DirReader: Debug {
    /// Starts one read. The caller only calls it when `busy()` is false.
    fn start(&mut self, request: ReadRequest);
    /// The outcome of the read, once; `None` while it runs or when none was started.
    fn poll(&mut self) -> Option<ReadOutcome>;
    /// A read was started and its outcome was not taken yet (also after the app's deadline).
    fn busy(&self) -> bool;
}
```

### `ThreadDirReader` (production)

- `ThreadDirReader::new(probe: Arc<dyn DirProbe + Send + Sync>)`; built in `src/launch.rs` with
  `Arc::new(StdDirProbe)`.
- `start`: `mpsc::channel`, `std::thread::spawn` a closure that runs
  `canonical = probe.canonicalize(&dir).ok()`, then `probe.read_entries(&dir, limit)`, and sends
  `ReadOutcome { id, result }` (error text = `io::Error::to_string`). A failed send (receiver gone)
  is ignored.
- `poll`: `try_recv`. `Ok(v)` → clear the receiver, return `Some(v)`. `Empty` → `None`.
  `Disconnected` → clear the receiver, `None`.
- `busy`: the receiver is held.
- At most one thread is alive per reader, plus none extra: the app never calls `start` while
  `busy()` (C-12).

### `HeldReader` (test fake, `#[cfg(test)]`)

- `HeldReader::new() -> (HeldReader, HeldHandle)`; both share `Rc<RefCell<HeldState>>`.
- `HeldHandle::requests() -> Vec<ReadRequest>` — every `start`, in order.
- `HeldHandle::answer(result: Result<ReadAnswer, String>)` — makes the outcome of the latest
  request available to the next `poll`.
- `HeldHandle::set_immediate(answer)` — every later `start` is answered at once (for tests that
  do not test pending reads).
- `busy()` is `true` from `start` until `poll` returns the outcome.
- No thread, no sleep, no clock.

## 3. App side

- `Services.reader: Box<dyn DirReader>`; `LaunchDeps.reader: fn() -> Box<dyn DirReader>`.
- Test rigs in `src/ui/testing.rs` (`services_over`, `services_full`, `services_with`) get a
  default `HeldReader` in immediate mode with an empty listing, plus a variant that returns the
  handle.
- `App::tick` always calls `reader.poll()` while `reader.busy()` (also when `Completion` is not
  `Pending`), so a late outcome is drained and dropped and `busy()` can become `false`.
