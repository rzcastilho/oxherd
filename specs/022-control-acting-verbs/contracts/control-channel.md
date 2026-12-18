# Contract: Control Channel (changes for actions)

Extends `specs/021-control-read-verbs/contracts/control-channel.md`. Folders, file names, modes,
the atomic write, the 100 ms client poll, the 10 s timeout, the 500 ms manager check, the batch
of 16, oldest-first order, exactly-once answers, and the 60 s expiry are unchanged.

## 1. Read bound

- The manager reads at most 262,145 bytes (256 KiB + 1) of any `requests/<id>.json`, whatever the
  verb (C-15). `ControlDir::read` and the test inbox `MemoryInbox` apply the same bound.
- The size rules per verb are in [documents.md](./documents.md) §1.

## 2. Client protocol for actions

1. Parse arguments (usage on failure, no file written).
2. Encode the request; larger than 262,144 bytes → exit 1, no file written.
3. Prepare folders, write the request atomically (unchanged).
4. Poll `responses/<id>.json` every 100 ms for up to 10 s (unchanged).
5. At the timeout: withdraw (delete `requests/<id>.json`), take one last look for the answer. An
   answer present → use it. Otherwise print the action timeout message
   ([cli.md](./cli.md) §4.1) and exit 1. A request withdrawn before the manager read it has no
   effect.

## 3. Manager protocol for actions

Per served request, in the order of 021 §5:

1. Parse (size, UTF-8, object, verb, fields).
2. Run the verb's checks in order ([data-model.md](../data-model.md) §4–§6); stop at the first
   failure.
3. Carry out the action through the shared cores (CA-07). Main-screen activity entries are
   written here.
4. Write `responses/<id>.json` atomically; delete `requests/<id>.json`.
5. Record one `control_request` entry ([activity-log.md](./activity-log.md)).

Serving never changes `App.mode`, `App.selected`, folding, or `App.notices` (C-3, FR-021). Later
effects (held-prompt delivery notices, a stop that does not end, status-save failures) follow the
main-screen rules (C-22, research CA-17).

If writing the answer fails, the action has already been carried out. For a read, 021 keeps the
request for the next check. For an action, the manager instead deletes the request at once
(`ControlInbox::discard(id)`, new, in `src/store/control.rs`), so an action is never served twice;
the control entry records `failed` / `answer_not_written`, and the client ends with the action
timeout message ("may still have been carried out"). Research CA-20.

## 4. Failure handling

| Failure | Manager behavior | Client sees |
|---|---|---|
| Request > 256 KiB, or > 64 KiB for a read or `stop` | `malformed request` answer, nothing else | exit 1 |
| Action fails a check | error answer; control entry `failed` | exit 1, message |
| Manager stops between read and answer | creation is all-or-nothing; the client withdraws the request at its timeout; a request whose client also died expires after 60 s (a manager restarted within that minute serves it, as any request) | timeout message (actions) |
| Answer write fails after the action | action kept; request deleted at once (`discard`); no second action | timeout message (actions) |

## 5. Security

- Prompt text is on disk only in the owner-only request file (`0600` in a `0700` folder) between
  the client's write and the manager's delete, the client's withdrawal, or the 60 s expiry
  (C-18). It is never in an answer, a log, or an error.
- The prompt is also visible in the process arguments of `oxherd ctl send` / `spawn --prompt` while
  it runs (A-4).
