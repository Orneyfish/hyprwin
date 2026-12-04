# HyprWin

Native Rust port of **Hyprland**, its **Lua (`hl.*`) configuration DSL**, and the **Quickshell / Caelestia** desktop shell for Windows—engineered with `mimalloc`, D3D11/Direct2D/DirectComposition, and an out-of-process crash-recovery watchdog to completely replace `explorer.exe`.

## v2 Architecture Highlights

- **Crash-Proof Out-of-Process Watchdog (`--watchdog`)**: Owns a Win32 Job Object, `ShellDesktopSwitchEvent` logon signal, kernel `RegisterHotKey` recovery chord (`CTRL+ALT+Backspace`), and a shared-memory `CloakLedger` that uncloaks all windows even after `TerminateProcess` or segfaults.
- **Fault-Isolated GPU Shell (M3 `hyprwin-shell.exe`)**: Uses **Direct3D 11 + Direct2D 1.3 + DirectWrite + DirectComposition** (`IDCompositionVirtualSurface`) instead of `wgpu`/DX12—saving 100–200 MB of NVIDIA driver overhead, rendering 1/4-res pre-blurred `xray` glass + power-2.5 squircles, and surviving shell restarts (`CTRL+SUPER+R`) with zero tiling disruption.
- **Zero-`WM_SIZE` Fluid Motion (M2) & Lock-Free Input**: Dedicated `WH_KEYBOARD_LL` thread + zero `WH_MOUSE_LL` (1px hover-edge HWND + async Raw Input), `DwmRegisterThumbnail` Transition Stage animations, and compile-at-load Lua IPC fast paths (`< 50 µs`).
- **4-Milestone Strangler Fig Rollout**: M1 Hyprland Core (side-by-side) → M2 Hyprland Polish → M3 Native Caelestia Shell → M4 Complete `Winlogon\Shell` cutover. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Workspace Crates

| Crate | Responsibility |
|---|---|
| `hyprwin-core` | Platform-independent geometry (`PhysicalRect`/`LogicalRect`, `MonitorId`, `output = "internal"` resolution), RGBA colors, cubic-bezier curves, `O(1)`-indexed arena `DwindleTree`, exclusive `WorkspaceManager`, `HyprConfig`/`ShellConfig` schemas, edge-triggered `IdleMachine`, IPC protocol & CLI parser. |
| `hyprwin-lua` | Hyprland Lua (`hl.*`) schema, base-setup defaults, validation, compile-at-load IPC peephole optimizer, and planned `mlua` Lua 5.4 worker. |
| `hyprwin-win32` | OS abstraction trait (`PlatformBackend`), shared-memory `CloakLedger`, `PlatformEvent` stream, deterministic `MockBackend` pathology simulator, and `#[cfg(target_os = "windows")]` Win32/DWM implementation boundary. |
| `hyprwin` | Unified multi-mode binary (`--watchdog`, `--daemon`, `--check-config`, `--dump-defaults`, and CLI client). |
| `hyprwin-shell` | Caelestia-style desktop shell (Left Bar, Top Dashboard, Bottom-Right Quick Access Toggles, Fuzzy Launcher, OSD) with Windows D3D11/D2D/DirectComposition backend & `tiny-skia` preview rasterizer. |

## Verification Commands

```bash
# Format check
cargo fmt --all -- --check

# Lint (strict workspace clippy)
cargo clippy --workspace --all-targets -- -D warnings

# Cross-check Windows MSVC target (including DWM, hooks, pipes, D3D11/DComp)
cargo xwin clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings

# Run all unit & integration tests
cargo test --workspace

# Validate baseline configuration, monitor resolution, idle machine, & watchdog recovery
cargo run -p hyprwin -- --check-config

# Validate Caelestia UI shell layout & render 1920x1080 preview
cargo run -p hyprwin-shell -- --check-ui
```

## Documentation

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — v2 process topology, memory discipline, D3D11/DComp rendering, `explorer.exe` replacement, 4-milestone roadmap, and explicit cut list.
- [docs/BASE_SETUP.md](docs/BASE_SETUP.md) — Exact specification extracted from the active Linux Hyprland Lua + Caelestia setup and its Windows v2 mappings.
- [configs/base/hyprland.lua](configs/base/hyprland.lua) & [configs/base/shell.json](configs/base/shell.json) — Windows-ported baseline configuration files.
