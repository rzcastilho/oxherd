# 06 — Non-Functional Requirements

## Performance

| ID | Requirement |
|---|---|
| NFR-1.1 | The manager is interactive within 1 second of launch with 10 sessions present. |
| NFR-1.2 | A status change appears in the list within 2 seconds. |
| NFR-1.3 | Key presses in the list produce visible feedback within 100 milliseconds. |
| NFR-1.4 | Attach and detach complete within 500 milliseconds. |
| NFR-1.5 | With 10 sessions and no user input, the manager's own processor use stays negligible (target: under 2% of one core on average). |
| NFR-1.6 | The manager's own memory footprint stays small and flat over days of uptime; it does not grow with agent output volume. |

## Scale

| ID | Requirement |
|---|---|
| NFR-2.1 | Designed for 10 concurrent sessions; remains usable up to 30. |
| NFR-2.2 | Designed for up to 20 registered projects. |
| NFR-2.3 | The session limit protects the machine: agent tools, not the manager, dominate resource use. |

## Reliability

| ID | Requirement |
|---|---|
| NFR-3.1 | A manager crash never stops, corrupts, or detaches an agent session. |
| NFR-3.2 | Saved state is written so that an interruption mid-write leaves the previous valid state readable. |
| NFR-3.3 | If saved state is unreadable, the manager starts with defaults, preserves the unreadable copy, and rediscovers running sessions (FR-7.4). |
| NFR-3.4 | Workspace creation and deletion are all-or-nothing from the user's point of view. |
| NFR-3.5 | The manager never deletes files outside workspaces it created. |

## Security and privacy

| ID | Requirement |
|---|---|
| NFR-4.1 | The manager stores and transmits no credentials or tokens. |
| NFR-4.2 | The manager opens no network listener and sends no data off the machine. No telemetry. |
| NFR-4.3 | Saved state is readable only by the owning user. |
| NFR-4.4 | The manager stores no agent conversation content or prompt history. |
| NFR-4.5 | Agents run with exactly the user's permissions; the manager neither raises nor restricts them. The agent tools' own permission prompts are the safety boundary. |
| NFR-4.6 | Text sent through Quick prompt goes to the agent verbatim and is never interpreted by the manager as a command. |

## Usability and accessibility

| ID | Requirement |
|---|---|
| NFR-5.1 | Every function is operable by keyboard alone. |
| NFR-5.2 | No information is conveyed by color alone. |
| NFR-5.3 | Both themes meet a contrast ratio of at least 4.5:1 for text. |
| NFR-5.4 | The list remains usable at 80 columns by 24 rows, and degrades by dropping lower-priority columns (time in status, then tool, then branch) in narrower windows. |
| NFR-5.5 | Primary key hints are always on screen. |
| NFR-5.6 | Error messages say what happened, what was left unchanged, and what the user can do next. |

## Internationalization

| ID | Requirement |
|---|---|
| NFR-6.1 | The interface is in English only. |
| NFR-6.2 | Project names, session previews, and prompts handle any Unicode text, including wide characters, without breaking layout. |

## Observability

| ID | Requirement |
|---|---|
| NFR-7.1 | The manager keeps a local, size-bounded log of its own actions: session create/stop/delete, workspace operations, status transitions, and errors. |
| NFR-7.2 | The log contains no prompt text and no agent output. |
| NFR-7.3 | A diagnostic view or command reports detected tools, session host state, and the location of saved state and log. |

## Maintainability

| ID | Requirement |
|---|---|
| NFR-8.1 | Support for each agent tool is self-contained, so a change in one tool's behavior is fixed in one place. |
| NFR-8.2 | Status detection for each tool is verifiable against recorded samples of that tool's output. |
| NFR-8.3 | Installation is a single self-contained program plus the session host as its only external dependency beyond git and the agent tools. |

## Portability

| ID | Requirement |
|---|---|
| NFR-9.1 | Every functional requirement holds on both Linux and macOS; there are no platform-exclusive features. |
| NFR-9.2 | Performance targets in NFR-1 apply on both platforms, on both common processor architectures of each. |
| NFR-9.3 | Saved state, log, and settings live in the conventional per-user location of each platform. |
| NFR-9.4 | Path handling is correct on both case-sensitive and case-insensitive file systems; two names that differ only by letter case are treated as the same name. |
| NFR-9.5 | Saved state is not required to be portable between machines or platforms. |
| NFR-9.6 | Each release is verified on both platforms before it is considered done. |

## Compliance

Not applicable: single-user local tool that handles no third-party personal data. This becomes relevant if the tool is ever shared or collects usage data.
