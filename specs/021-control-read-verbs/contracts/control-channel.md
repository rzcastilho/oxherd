# Contract: Control Channel

How a `ctl` client and the running manager exchange one request and one answer. Body shapes are
in [documents.md](./documents.md); lifecycle in [data-model.md](../data-model.md) §10; rationale in
[research.md](../research.md) CR-03 … CR-11.

## 1. Folders

| Path | Mode |
|---|---|
| `$HOME/.oxherd/control/` | `0700` |
| `$HOME/.oxherd/control/requests/` | `0700` |
| `$HOME/.oxherd/control/responses/` | `0700` |

- The manager creates missing folders at launch step 2 and narrows wider modes (same rule as the
  state folder). A failure there is a launch failure naming the folder (P-A5).
- The client creates missing folders with mode `0700`; it never changes the mode of an existing one.
- Both sides recreate a folder that disappears while they run.

## 2. File names

- Request: `requests/<id>.json`. Answer: `responses/<id>.json`. Temp: `<id>.json.tmp`.
- `<id>` matches `^[A-Za-z0-9-]{1,64}$`.
- Every other regular file in `requests/` is a bad name: the manager deletes it at its next check
  and records one failed entry (verb `unknown`, reason `bad_name`), with no answer (C-2).
  Directories and other non-regular entries are ignored.

## 3. Atomic write (both sides)

`store::atomic::write_atomic(dir, "<id>.json", bytes, …)`: remove a leftover temp, create
`<id>.json.tmp` with mode `0600`, write, fsync, rename onto `<id>.json`, fsync the folder. Readers
open only `<id>.json` names, so they never see a partial file (FR-012).

## 4. Client protocol

1. Resolve `$HOME/.oxherd`; prepare folders (§1).
2. Write the request (§3).
3. Every 100 ms on the injected timer: if `responses/<id>.json` exists, read it whole, delete it
   (FR-024), parse it, print, exit.
4. At 10 s: delete `requests/<id>.json` (absent is fine); check the answer once more and use it if
   present (C-11); otherwise print *the manager is not running* and exit 1 (FR-016).
5. The client reads only `responses/<its id>.json` (FR-018).

## 5. Manager protocol (every `control_check`, 500 ms, in every manager state)

1. **Expire**: delete every file in `requests/` and `responses/` (temps included) whose mtime is
   more than 60 s before the injected wall clock. No answer, no entry (C-10, FR-019).
2. **Bad names**: delete them, one failed entry each (§2).
3. **Select**: valid `<id>.json` requests, oldest first by mtime, then by id; at most 16.
4. For each request:
   1. If `responses/<id>.json` exists: delete the request; no second answer, no entry.
   2. Read at most 65,536 + 1 bytes; validate ([documents.md](./documents.md) §1).
   3. Build the answer from in-memory state (list) or one host call (output).
   4. Write the answer (§3), then delete the request.
   5. Record exactly one activity entry ([activity-log.md](./activity-log.md)). If the answer write
      failed, the entry is failed with reason `answer_not_written` and the request stays for the
      next check.
5. Schedule the next check at `now + control_check`.

The check runs inside `App::tick`, so it runs on the main screen, with any overlay or dialog open,
and inside the attached loop (C-13). Its answer is written within 2 s of the request file being
complete (FR-015). Serving never changes saved state, sessions, workspaces, projects, the selected
row, the mode, or the screen (FR-010, US3 scenario 3).

## 6. Failure handling (manager)

- A folder that cannot be listed or a file that cannot be read is skipped for this check; nothing
  panics and the manager keeps running (constitution VII, US6).
- A request whose bytes are malformed is answered with `malformed request` (C-12).
- No retry of a failed host call within one request (C-8).

## 7. Security and privacy

- Only the owning user can read or write the folders (`0700`) and files (`0600`).
- Answers to `output` hold agent text: deleted by the client at once, expired by the manager after
  60 s, never copied to the activity log or any other file (C-17; plan Complexity Tracking).
- No socket, no listener, no network (FR-013).
