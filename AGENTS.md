# Onset repository rules

## Single sources of truth

- **Behaviour, settings, and shared copy live in the Rust engine (`crates/inflect-core`, `crates/inflect-engine`).**
  - Every user-facing setting is declared once in `crates/inflect-core/src/settings_schema.rs` with its label, help line, type, default, platforms, and by-id `get_setting`/`set_setting` accessors. Non-user-facing fields on `Settings` must be listed in `NON_USER_FACING_SETTINGS` with a reason; unit tests fail otherwise.
  - Shared user-facing words shown across platforms (mode descriptions, status labels, delivery confirmations, history labels) live in `crates/inflect-core/src/copy.rs`.
- **Visual design tokens live in `design/tokens.toml`.**
  - Run `make tokens` (`python3 scripts/generate-tokens.py`) to regenerate `apps/macos/Inflect/Tokens.generated.swift` and `crates/inflect-core/src/tokens_generated.rs`.
  - Never edit generated token files by hand; `make check` fails when they are stale.
- **Feature parity lives in `docs/parity.toml`.**
  - Any commit that changes a shared crate or user-visible behaviour updates `docs/parity.toml` and runs `make parity-gen` (`python3 scripts/parity.py --generate`) to regenerate `docs/PARITY.md` in the same commit.
  - Never edit `docs/PARITY.md` by hand; `make parity` fails when it is stale or when a described setting, built-in mode, app style group, or platform status is missing.

## Platform shells

- Platform apps (`apps/macos`, `apps/windows`, and future shells) own only platform-native UI, packaging, and OS adapters.
- Do not duplicate engine rules, setting labels, shared copy, or palette hex values in a shell.
- When adding a described setting that applies to macOS, wire its control with an accessibility identifier equal to the setting id so `apps/macos/Checks/Behavior.swift` passes.

## Checks and handoff

- Run `make check` before committing.
- Run `make gate` before merging to `main`.
- When several agents share one Mac, start every build, test, model run and simulator with `scripts/heavy <build|test|bench|sim> <command>`. It queues them so that they fit in memory.
- After a merge that touches shared crates, design tokens, or parity, run:
  ```sh
  scripts/handoff.sh <old-commit> <new-commit>
  ```
  and send the plain-text output to the other platform's maintainers.
- Keep commits isolated from live user state: pass a temporary `INFLECT_HOME` and a unique `INFLECT_PASTEBOARD` when running checks or CLI commands.

## Design

- `design/DESIGN.md` says how every screen looks on all three platforms. Read it before you touch a view. A new colour, size or duration goes into `design/tokens.toml` first, a new part into `design/DESIGN.md`.
