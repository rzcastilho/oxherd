# Contract: `oxherd --version` (delta to spec 021 `contracts/cli.md`)

Rationale in [research.md](../research.md) RB-10. Supersedes spec 021 C-15 and FR-009 for the
single shape `oxherd --version` only (spec C-17, FR-019).

## 1. Argument forms (added row)

| Arguments | Behavior | Exit |
|---|---|---|
| `--version` (the only argument) | Prints `oxherd <version>` and LF on standard output. Standard error empty. Reads and writes no file, needs no `HOME`, terminal, or tmux, opens no manager. | 0 |

`<version>` is `CARGO_PKG_VERSION` (the `[package]` version of `Cargo.toml`), with no `v`.

These shapes stay usage (stderr = usage text, stdout empty, exit 1): `-V`, `version`, `--help`,
`-h`, `--version x`, `--version --version`, `x --version`, `ctl --version`, a non-UTF-8 argument.

A failed write to standard output (closed pipe): nothing else is printed, exit 1.

## 2. Usage text (exact, new second line)

The line below is inserted after the first line of `USAGE`. `oxherd` starts at column 8 and the
description at column 48, like the other lines (24 spaces between `--version` and `print`).

```text
usage: oxherd                                  open the manager
       oxherd --version                        print the version
       oxherd ctl list                         print every project and session as JSON
…(rest unchanged)
```

## 3. Files changed by this delta

- `src/control/args.rs`: `Invocation::Version`, `VERSION_LINE`, `USAGE`, module doc, unit tests
  (`the_usage_text_is_the_contract_text`, `every_other_shape_is_usage` drops `--version` and adds
  `-V`, `version`, `--version x`, `ctl --version`; new `only_the_version_flag_alone_is_version`).
- `src/main.rs`: `Invocation::Version => version()`.
- `tests/control_cli.rs`: `every_invalid_form_prints_usage_and_touches_nothing` drops
  `["--version"]` and adds `["--version", "x"]` and `["-V"]`.
- `tests/launch_cli.rs`: new `version_prints_the_package_version_and_touches_nothing`.
- `specs/021-control-read-verbs/contracts/cli.md`: §1 row and "anything else" list, §3 usage text,
  with a note that 025 C-17 superseded the `--version` shape.
