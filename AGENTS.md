# Onset repository rules

## Single sources of truth

- **The Mac app runs the engine in Blood (`blood/`). Windows runs the one in Rust (`crates/`).** Read `blood/AGENTS.md` before you write Blood.
  - New behaviour of the Mac app goes into `blood/`. A fix of shared behaviour goes into both, and `make blood` compares them. Where only Blood has something, leave the case out of `blood/compare` and say why there.
- **Settings and shared copy are declared in both, with the same words (`crates/inflect-core` and `blood/core`).**
  - Every user-facing setting is declared once in `crates/inflect-core/src/settings_schema.rs` with its label, help line, type, default, platforms, and by-id `get_setting`/`set_setting` accessors. Non-user-facing fields on `Settings` must be listed in `NON_USER_FACING_SETTINGS` with a reason; unit tests fail otherwise.
  - Shared user-facing words shown across platforms (mode descriptions, status labels, delivery confirmations, history labels) live in `crates/inflect-core/src/copy.rs`.
- **Visual design tokens live in `design/tokens.toml`.**
  - Run `make tokens` (`python3 scripts/generate-tokens.py`) to regenerate `apps/macos/Inflect/Tokens.generated.swift`, `crates/inflect-core/src/tokens_generated.rs` and `blood/core/tokens_generated.blood`.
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
- After a merge that touches shared crates, design tokens, or parity, run:
  ```sh
  scripts/handoff.sh <old-commit> <new-commit>
  ```
  and send the plain-text output to the other platform's maintainers.
- When branches are merged, run `scripts/clean-worktrees.sh` to list the build folders of finished worktrees, and `--yes` to delete them. Each one holds up to 24 GB.
- Keep commits isolated from live user state: pass a temporary `INFLECT_HOME` and a unique `INFLECT_PASTEBOARD` when running checks or CLI commands.

## Model runs

One graphics chip does all speech and language model work, and one run can keep it busy. A second run beside it makes both slower.

- Run one model job at a time per agent.
- Try a change on a small part first, such as `score.py run --every 8`. Run everything only when that part shows a difference, and once before the change is merged.
- When only the clean-up changed, pass `--heard <earlier run>` so that `score.py` does not transcribe again.
- A script that calls a model writes each answer as it comes and skips the finished ones when it starts again. Split work that takes longer than 20 minutes: agents lose background jobs at a time limit.
- Start long work in the background and end the turn. Its end wakes you. Do not wait for your own job in a `sleep` loop.

## Runs that open windows

`--render-scenarios`, `--render-snapshots`, `--render-motion`, the Mac behaviour check and every start of the app use WindowServer. When it ends, macOS logs the user out and closes all their apps. That happened on 2026-12-27 during a picture run beside a speech model run.

- Run one at a time on the whole Mac, and never beside a model run: `heavy sim <command>`, after `pgrep -f '[s]core.py|[i]nflect-(stt|llm)-worker'` finds nothing.
- Commit or save your work before it.
- Do not leave windows open: use one again instead of making one for each picture.

## Design

- `design/DESIGN.md` says how every screen looks on all three platforms. Read it before you touch a view. A new colour, size or duration goes into `design/tokens.toml` first, a new part into `design/DESIGN.md`.
