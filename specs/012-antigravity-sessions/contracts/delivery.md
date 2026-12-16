# Contract: Pending Prompt Delivery by Capability

**Feature**: `012-antigravity-sessions`. It amends
[007 delivery](../../007-quick-prompt/contracts/delivery.md) §1 condition 2 only.
Covers FR-013, FR-014, FR-015, SC-003, US3. Research: AG-04, AG-06.

## 1. When a pending prompt is delivered (amended)

A session `s` is delivered to in an observation tick only if all of these hold **after** the
tick's displayed changes are applied:

1. `s.pending_prompt` is `Some`.
2. **CHANGED**: the displayed status of `s` equals
   `status::delivery_status((services.adapter)(s.tool).capabilities())`. That is `Idle` for an
   adapter with the `idle` capability, and `Working` otherwise. It does not matter whether `s`
   reached that status in this tick or was already in it, for example after a relaunch or after a
   failed send.
3. `liveness.state_of(s.handle)` of this tick is `Alive` (unchanged).
4. `s` is in neither `App.stopping` nor `App.pending_delete` (unchanged).

The order within the tick (save without the prompt, then send, then restore and save again on a
failed send) is unchanged (007 §2).

## 2. Holding (unchanged code, new reach)

- A Quick prompt confirmed for a session that **displays Starting** is held
  (`confirm_quick_prompt`). An Antigravity session now displays Starting until readiness holds, so
  the rule reaches it.
- The form's initial prompt is saved with the new record, which is Starting.
- A second prompt is refused with the existing text, and a failed save holds nothing.
- While displayed Starting, nothing is typed into the session, whatever its screen shows. The
  delivery condition (Working or Idle) cannot hold while the session is Starting.

## 3. Guarantees (checked by tests)

| # | Guarantee | Check |
|---|---|---|
| D1 | No delivery to a session without Idle while Starting | unit (`src/ui/mod.rs`): a fake from `ready_on(&["ready"])` and a held prompt; screens `[startup] × 5` give `ScriptedHost.sent()` empty and the prompt still pending |
| D2 | Exactly one delivery at the first Working | unit: screens `[startup, ready, ready, ready, other]` give one `SendText`, in the tick that first displays Working `?` |
| D3 | The same run with Idle recognition delivers only at Idle | unit: `FakeDetection::new` with `working` / `ready → Idle` answers, screens `[startup, working, working, idle, idle]`: no send at Working, one send in the tick that first displays Idle |
| D4 | Readiness interrupted restarts the hold | unit: `[ready, startup, ready]` stays Starting with nothing sent; one more `ready` gives Working `?` and one send |
| D5 | Restored after a failed send, retried while Working | unit: `push_send(Err)` then `Ok`: two `SendText` calls, one failure notice, one sent notice |
| D6 | Across a relaunch with saved `working` and a held prompt | unit: relaunch state with `status = working`, `pending_prompt = Some`; the first Alive tick gives one send |
| D7 | Never twice across a restart and an injected save failure | unit: the 007 G2 crash hook and `MemorySink::failing`, for a fake from `ready_on`: `sent().len() <= 1` (SC-003) |
| D8 | Exited, Stop, and Delete discard | unit: held prompt plus each of the three gives `sent()` empty and saved `pending_prompt` null (007 G5, run with the readiness fake) |
| D9 | A Quick prompt after readiness is sent at once | unit: a Working `?` session from `ready_on` gets one `SendText` at confirm, no selection warning, and `pending_prompt` untouched |
| D10 | Integration, real tmux | `tests/antigravity_sessions.rs`: a fake `antigravity` prints a startup screen, waits for a trigger file, then prints a ready box. A prompt held at creation reaches the pane once after the trigger (the fake records its stdin to a file), and nothing reaches it before |

## 4. Unchanged for Claude Code

Claude Code declares `idle`, so its condition 2 is "displayed Idle", exactly as in 007. Every
existing delivery test passes unchanged.
