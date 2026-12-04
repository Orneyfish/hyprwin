# Review rules

Read by the super-agents reviewer and by `/code-review`. Keep it short and specific to this project; delete what does not apply.

## What counts as a failure
- Behaviour differs from `specs/<feature>/RD.md` or from an eval in `specs/<feature>/evals.md`.
- A crash, unhandled error, or silent failure on a path a user can actually reach.
- Desktop lockout or shell bricking: replacing `explorer.exe` without a verified fallback/recovery path, enabling `panic = "abort"` without out-of-process watchdog recovery, missing `CloakLedger` tracking on `DWMWA_CLOAK`, failing to ignore `DWM_CLOAKED_SHELL` UWP ghosts, or leaking global Win32 hooks (`WH_KEYBOARD_LL`, `HWINEVENTHOOK`).
- Memory or resource regressions: adding `wgpu`/DX12 to the shell, per-frame or per-event heap allocations on hot paths, leaked Win32 `HANDLE`/`HWND`/`HHOOK`/`HWINEVENTHOOK`/`HICON`/GDI/D2D/DComp objects without RAII `Drop` guards, busy-polling loops instead of `MsgWaitForMultipleObjectsEx`, or installing a permanent `WH_MOUSE_LL` hook.
- Unsafe Rust or FFI unsoundness: any `unsafe` block missing a `// SAFETY:` invariant comment, unchecked Win32 error codes, synchronous `EndDeferWindowPos` without `IsHungAppWindow`/`SWP_ASYNCWINDOWPOS` protection, `SC_MONITORPOWER` sent to `HWND_BROADCAST`, or cross-thread handle/UI/COM apartment misuse.
- IPC security defects: Named Pipes without `PIPE_REJECT_REMOTE_CLIENTS` and a current-user-SID Medium-IL SDDL DACL, or missing `MAX_IPC_FRAME_BYTES` bounds checks.
- Multi-monitor, DPI, or fullscreen regressions: hardcoded monitor coordinates instead of dynamic rules, conflating `PhysicalRect` and `LogicalRect`, uncompensated `GetWindowRect` tiling missing `DWMWA_EXTENDED_FRAME_BOUNDS`, or interfering with exclusive-fullscreen / `immediate` games.
- Config parity or hot-reload breakage: breaking the `hl.*` Lua DSL or `shell.json` schema contract, spawning a subprocess per keypress on `hyprwin`/`ipc` binds, blocking the compositor thread with Lua execution, or losing managed windows/workspaces on live reload.
- Platform portability breakage: leaking Windows-only imports outside `#[cfg(target_os = "windows")]` in `hyprwin-win32` so Linux workspace tests fail.

## Severity
- **blocker**: user desktop lockout, cloaked windows stranded on exit, unauthenticated Named Pipe command execution, data/config loss, unsafe UB, or a core feature does not work.
- **major**: a reachable path breaks or misbehaves (e.g. broken layout rule, leaked GDI/Win32 handle, missed DPI/extended-frame update, blocking hook callback), but recovery works.
- **minor**: cosmetic, wording, or an unlikely edge.
- Done requires: no open blocker or major (high-risk features on shell replacement, Win32 hooks, Named Pipe security, or unsafe FFI: no open minor either).

## Ignore
- Formatting, naming taste, and anything `rustfmt` or `clippy` already enforces.
- Theoretical problems with no reachable path.
- Code the change did not touch, unless the change made it reachable.

## Report format
One line per finding: `F<n> [severity] [class] file:line - what is wrong - how to reproduce`. For a document the location is `file: section` instead of `file:line`.
`class` names the kind of mistake, not the instance (e.g. `missing-raii-drop`, `unhandled-uipi-error`, `cloak-leak-on-crash`, `hot-path-alloc`, `missing-pipe-dacl`), so it can be fixed everywhere it occurs.
Only report what you can show with evidence. Nothing found: write `no findings`.

## How to test this project
- Build & typecheck: `cargo check --workspace --all-targets`
- Test suite: `cargo test --workspace`
- Lint: `cargo clippy --workspace --all-targets -- -D warnings`
- Format check: `cargo fmt --all -- --check`
- Daemon & config smoke check: `cargo run -p hyprwin -- --check-config`
- CLI command parser smoke checks: `cargo run -p hyprwin -- drawers toggle bar` and `cargo run -p hyprwin -- dispatch workspace 2`
- Isolated state for parallel runs: pass `HYPRWIN_CONFIG_DIR="$(mktemp -d)"` and a unique `HYPRWIN_IPC_NAME="hyprwin-test-<id>"` per worker so parallel tickets never share config files or IPC pipes/sockets.
- Pre-merge checks: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

## Budget
Read by the router (`superagent`) only. It is the router's own count, not a hard stop. Use `none` for no limit.
- Max workers at once: 4
- Max agent starts: 40

## Rules learned over time
<!-- One line each. Add when a review missed a bug that surfaced later, or flagged the same non-problem more than once. -->
