# Contract: Delivery to the Main Session

When queued lines reach `oxherd-main`. Decisions EH-04 to EH-08, EH-09.

## 1. Order inside one poll (`poll_host`)

1. Snapshot silenced ids (`stopping ∪ pending_delete`).
2. Existing steps: `advance_stops`, `ended_by`, `observe` (with the cue for Main), `ring_bell`.
3. `apply_tick` → event lines pushed (sorted by list row order); ledger updated for Exited.
4. `waiting_seen` updated.
5. Heartbeat: if `heartbeat_due` passed and no heartbeat waits and the report is non-empty, push
   the marker; set `heartbeat_due = wall + minutes*60`.
6. `gate.observe(main status)`; then delivery check (§2). At most one message.

## 2. Delivery table

| Main exists | Main displayed | Attached via manager | Pane | Gate | Queue | Result |
|-------------|----------------|----------------------|------|------|-------|--------|
| no | — | — | — | — | — (nothing is queued) | nothing |
| yes | Starting / Working / Waiting (incl. cue) / Exited | any | any | any | any | lines wait |
| yes | Idle | yes | any | any | any | lines wait |
| yes | Idle | no | not Alive | any | any | lines wait |
| yes | Idle | no | Alive | closed | any | lines wait |
| yes | Idle | no | Alive | open | empty, or only an empty heartbeat | nothing sent (empty heartbeat removed) |
| yes | Idle | no | Alive | open | non-empty | one message sent; queue emptied; gate closed |

## 3. Gate (C-24)

After a delivery the gate is closed. It opens again when Main is observed non-Idle and then
Idle, or when 60 s of the injected `PollTimer` pass while Main still shows Idle.

## 4. Attached (C-4, C-27)

`main_attached` is true from the start of the attach in `perform_main` until `wait_for_client`
returns; no quiet time after detach. A client attached to the private tmux server from outside
the manager is not detected.

## 5. Failure

`send_text` error: queue and gate unchanged; retry at the next poll. No notice, no activity
entry, no log line.

## 6. Lifetime

The queue lives in memory. Closing, crashing or killing the manager loses it; nothing is
replayed at the next launch (C-7). Cap 100 entries; the oldest is dropped (C-8).

## 7. Settings effect (at the next poll)

| Change | Effect |
|--------|--------|
| `main_events` on → off | queued `[EVENT]` entries dropped; heartbeat untouched |
| `main_events` off → on | heartbeat deadline and ledger restart now (C-28) |
| `heartbeat_minutes` N → 0 | waiting heartbeat dropped; no deadline |
| `heartbeat_minutes` 0 → N | deadline `now + N min`; ledger restarts now (C-28) |
| `heartbeat_minutes` N → M | deadline `now + M min`; ledger kept |
