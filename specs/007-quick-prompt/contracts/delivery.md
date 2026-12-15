# Contract: Pending Prompt Delivery (At Most Once)

**Feature**: `007-quick-prompt` | Research: Q-09, Q-10, Q-14 | Data model §5.

## 1. When a pending prompt is delivered

A session `s` is delivered to in an observation tick (`App::poll_host`) only if all of these hold
**after** the tick's displayed changes are applied:

1. `s.pending_prompt` is `Some`.
2. The displayed status of `s` is `Idle`. It does not matter whether it changed to Idle in this
   tick or was already Idle, for example after a relaunch.
3. `liveness.state_of(s.handle)` of this tick is `Alive`. With `Liveness::Unknown`, nothing is
   delivered.
4. `s` is in neither `App.stopping` nor `App.pending_delete`.

When the status is Starting, Waiting, Working (with or without `?`), or Exited, the prompt is
never delivered. So a login, first-run, or folder-trust screen never receives it.

## 2. Order within the tick

```text
observe → ring_bell → apply_tick:
  a. sessions' = sessions.with_displayed(changes) (+ workspace removals)  -- Exited clears prompts
  b. D = { s in sessions' | §1 holds }
  c. next = sessions' with pending_prompt = None for every s in D
  d. save(next)
     ├─ Err  → memory: sessions' (statuses applied, prompts of D kept); notice save_status_failed;
     │          send nothing; D retried next tick
     └─ Ok   → memory: next; for s in D (in session id order):
                 send_text(s.handle, prompt)
                   ├─ Ok  → notice `Held prompt sent to "<name>".`; held_failures.remove(s)
                   └─ Err → memory: pending_prompt(s) = prompt;
                            if s ∉ held_failures: notice `Could not send the held prompt to
                            "<name>": <error>. It stays held and will be retried; attach to check
                            the agent.`; held_failures.insert(s)
  e. if any send failed: save(memory) again; Err → notice save_status_failed
     (the prompt stays pending in memory and is retried next tick)
```

When `changes` and `D` are both empty, `apply_tick` writes nothing, as before.

## 3. Guarantees (checked by tests)

| # | Guarantee | Check |
|---|---|---|
| G1 | No send before a committed save that cleared the prompt | unit: `MemorySink::failing(false, ..)` → `ScriptedHost.sent()` is empty and the prompt is still pending in memory |
| G2 | A prompt in saved state at launch was never sent | unit: crash hook between save and send (the sink commits, then the test drops `App` before `send_text`) → relaunch from the saved state → `sent()` empty, nothing pending |
| G3 | A failed send keeps the prompt, retries next tick, one notice | unit: `push_send(Err)` twice, then `Ok` → three `SendText` calls, one failure notice, one delivered notice |
| G4 | Never two deliveries | unit and integration: across restart, failed save, failed send, and every combination above, `sent()` count ≤ 1 per held prompt |
| G5 | Exited, Stop, and Delete discard | unit: a held prompt plus each of the three → `sent()` empty, saved `pending_prompt` null |
| G6 | Held through Waiting and Working | unit: Starting → Waiting (trust) → Working → Idle → exactly one send in the tick that first displays Idle (SC-003) |
| G7 | Unknown liveness or stopping blocks | unit: `Liveness::Unknown` tick with Idle → nothing sent; the next Alive tick sends |

## 4. Immediate Quick prompt vs. pending

- A Quick prompt to a session that is **not Starting** is sent at confirm (main-screen §4 row 7).
  It never touches `pending_prompt`.
- Two confirmed prompts to the same session are two sends, in confirm order. They are never
  coalesced or queued.
- A session that left Starting with its prompt still held can take immediate Quick prompts. Its
  held prompt is still delivered at its first Idle.
