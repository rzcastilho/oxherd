# Data Model: Activate A Session With A Mouse Click On The Bottom Bar

Phase 1 of [plan.md](./plan.md). Nothing here is persisted. The saved state stays v17, and `settings.mouse_enabled` already exists.

## RegionToken (`src/ui/session_bar.rs`)

An opaque value that names one bar entry inside tmux (C-16, FR-011).

| Field | Type | Rule |
|-------|------|------|
| `0` | `String` | Only `[0-9a-z]`, length 1–15. Built only through `RegionToken::new(&str) -> Option<Self>`. |

Produced values:

| Session | Token | Max length |
|---------|-------|------------|
| Main (`Handle::main()`) | `m` | 1 |
| Created (`Handle::of(SessionId(n))`) | `s` + base36(n) | 14 |
| Unassigned (`Handle::listed(name)`) | `u` + base36(serial) from `RegionTokens` | 14 |

Rules:
- A token never contains name text.
- A token never depends on the entry's position.
- Two different handles never get the same token in one manager run.

## RegionTokens (`src/ui/session_bar.rs`, held on `App`)

| Field | Type | Rule |
|-------|------|------|
| `assigned` | `BTreeMap<Handle, RegionToken>` | Unassigned handles only. An entry is added at first sight and is never removed or reused during the run. |
| `next` | `u64` | The next serial. It starts at 0 and only grows. |

`token_for(&mut self, handle: &Handle) -> RegionToken`: Main gives `m`, `oxherd-<n>` gives `s<base36 n>` (stateless), and any other handle is looked up or assigned. A `Handle::listed` name that happens to look like `oxherd-<n>` is still classified by the subject kind of the bar list (`BarSubject`), not by text.

## HostVersion (`src/session_host/mod.rs`)

| Field | Type | Rule |
|-------|------|------|
| `major` | `u16` | from `tmux X.Y…` or `tmux next-X.Y` |
| `minor` | `u16` | digits after the dot; trailing letters (`3.3a`) are ignored |

- `HostVersion::parse(stdout: &str) -> Option<Self>` returns `None` for any other form (C-22).
- `has_status_clicks(self) -> bool` is `(major, minor) >= (3, 4)`.

`SessionHostStatus::Available { program, version: Option<HostVersion> }`: the probe fills `version` from the `-V` stdout.

## HostMouse (`src/session_host/mod.rs`)

`enum HostMouse { Off, On }`, the effective mouse of the host for one create, attach or `set_bars`.

- `On` holds only when `settings.mouse_enabled` is true and the probe version has status clicks. Otherwise it is `Off`.
- It is carried in `CreateRequest.mouse`, in the new argument `SessionGateway::attach(handle, bars, keys, theme, mouse)`, and as `SessionBar.clickable` (`clickable == (mouse == On)`).

## Changes to existing entities

### BarEntry (`src/session_host/bar.rs`)

| Field | Change |
|-------|--------|
| `token` | **new** `Option<RegionToken>`. It is `Some` only when the entry's session is in the switch cycle and is not the attached session. |
| `target` | **new** `Option<Handle>`. It is the handle that the token maps to; `Some` exactly when `token` is `Some`. |

### SessionBar (`src/session_host/bar.rs`)

| Field | Change |
|-------|--------|
| `clickable` | **new** `bool`. With `false`, `render` writes no range and `session_key_table` writes no click binding, whatever the entries hold. |

The click pairs of a bar are `entries.filter_map(|e| Some((e.token?, e.target?)))`, in bar order. With `clickable == false` the list is empty.

### App (`src/ui/mod.rs`)

| Field | Change |
|-------|--------|
| `region_tokens` | **new** `RegionTokens` |
| `host_status_clicks` | **new** `bool`, read at launch from `SessionHostStatus::Available.version` |

## State transitions

```text
Mouse setting × host capability   at create / attach / set_bars
  on  × ≥3.4   → HostMouse::On  → mouse on, ranges on clickable entries, MouseDown1Status bound in table
  on  × <3.4   → HostMouse::Off → mouse off, no ranges, no click binding   (no error)
  on  × None   → HostMouse::Off → same as above                            (C-22)
  off × any    → HostMouse::Off → same as above; chain identical to the one before this feature
```

Click resolution inside tmux (no manager needed):

```text
MouseDown1Status (left, no modifier, inside a user range)
  → #{mouse_status_range} = token
  → if-shell -F '#{&&:#{==:…,token},#{N/s:<handle>}}' matches at most one entry of the current table
  → switch-client -t "=<handle>"
  → no match, or the handle's session was removed (N/s is 0): nothing happens, no message
Anything else on the bar (no range, other button, release, drag, C-/M- press) → no bound key → nothing
```

## Validation rules (from requirements)

- FR-008, FR-011: tokens match `^[0-9a-z]{1,15}$`; every produced token has at most 14 characters.
- FR-009: with `On`, the only mouse key in any table is `MouseDown1Status` in the per-session tables.
- FR-007: an attach with `Off` after one with `On` leaves no click binding (the table is cleared first).
- FR-012: `render` with `clickable = true` and its range markup removed equals `render` with `clickable = false`.
