# HyprWin System Architecture (v2)

HyprWin is a Windows-native tiling window manager, Lua (`hl.*`) configuration compiler, and DirectComposition desktop shell written in Rust—designed through a 4-milestone Strangler Fig roadmap to completely replace `explorer.exe` while staying lean, crash-proof, and visually faithful to Hyprland + Caelestia.

---

## 1. Process & Crate Topology

### Process Isolation (Fault & Security Boundaries)
- **Milestones 1–2 (1 multi-mode binary: `hyprwin.exe`)**:
  - `hyprwin.exe --watchdog` (< 3 MB, zero GPU/Lua deps): parent supervisor registered under `Winlogon\Shell`. Holds a Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`), shared-memory cloaked-`HWND` ledger (`CreateFileMappingW`), and kernel `RegisterHotKey` emergency recovery chord (`CTRL+ALT+Backspace`).
  - `hyprwin.exe --daemon` (< 12–15 MB, pure Win32/DWM/CCD/Lua/IPC): owns `SetWinEventHook`, dedicated `WH_KEYBOARD_LL` thread, Raw Input listener, Dwindle BSP engine, and `mlua` worker. Zero GPU or WinRT bloat. (Optional signed `uiAccess="true"` release manifest under `Program Files` for elevated-window control.)
  - `hyprwin.exe <cmd>` — lightweight CLI client.
- **Milestones 3–4 (2 binaries: `hyprwin.exe` + `hyprwin-shell.exe`)**:
  - `hyprwin-shell.exe` (< 40–65 MB, **Sparse MSIX Package Identity**): isolated D3D11 + Direct2D 1.3 + DirectWrite + DirectComposition UI process owning wallpaper, hover bar, launcher, sidebar, `Shell_TrayWnd` notification sink, and WinRT `UserNotificationListener`/SMTC/OCR workers.
  - GPU driver resets (`DXGI_ERROR_DEVICE_REMOVED`) or `CTRL+SUPER+R` shell restarts never disrupt tiling state, hooks, or workspaces.

### Workspace Crate Map
| Crate | Milestones | Responsibility |
|---|---|---|
| `hyprwin-core` | M1+ | Zero-OS-dep core: `PhysicalRect`/`LogicalRect`, `MonitorId`, dynamic monitor rules, `Rgba`, `CubicBezier`, arena `DwindleTree` (`O(1)` leaf index), exclusive `WorkspaceManager`, `HyprConfig`/`ShellConfig` schemas, edge-triggered `IdleMachine`, IPC protocol & CLI parser. |
| `hyprwin-lua` | M1+ | Isolates `mlua` (Lua 5.4, vendored) worker + compile-at-load `Arc<CompiledRuntimeConfig>` with `< 50 µs` IPC peephole optimization. |
| `hyprwin-win32` | M1+ | Isolates all `windows` crate FFI behind `PlatformBackend`, `CloakLedger`, RAII `Drop` guards, `PlatformEvent`, and Linux CI `MockBackend` pathology simulator. |
| `hyprwin` | M1+ | Single multi-mode binary (`--watchdog`, `--daemon`, `--check-config`, CLI). |
| `hyprwin-shell` | M3+ | Separate GPU shell binary crate (Direct3D 11 + Direct2D 1.3 + DirectWrite + DirectComposition + Linux-only `PaintCommand` golden rasterizer). |

---

## 2. Memory Allocation, Crash Recovery & Resource Discipline

1. **Global Allocator (`mimalloc`) & Release Unwinding**:
   - Windows release builds use `mimalloc` (`#[global_allocator]`) for lock-free thread-local heaps and low fragmentation.
   - `[profile.release]` uses **`panic = "unwind"`** (never `panic = "abort"`), ensuring Rust `Drop` guards for `HHOOK`, `HWINEVENTHOOK`, `HWND`, `HANDLE`, and COM interfaces actually run on panics.
2. **Crash-Proof Out-of-Process `CloakLedger`**:
   - Because `DWMWA_CLOAK` state persists inside `dwm.exe` across hard crashes (`SIGSEGV`, `TerminateProcess`, GPU TDR), `hyprwin --daemon` records every `(HWND, pid)` pair it cloaks into a pagefile-backed shared-memory `CloakLedger` owned by `hyprwin --watchdog`.
   - On any abnormal daemon exit, `hyprwin --watchdog` drains the ledger, verifies `IsWindow` + PID, uncloaks every window, restores `SPI_SETWORKAREA`, and restarts the daemon (falling back to `explorer.exe` if crash count exceeds 3 in 15s).
   - Window enumeration ignores Windows-owned suspended UWP ghosts where `DWMWA_CLOAKED` contains `DWM_CLOAKED_SHELL`.
3. **Zero-Allocation Hot Paths & Handle Leak Audits**:
   - Layout calculation (`layout_workspace_into`), Bezier sampling, and hotkey lookup reuse pre-allocated buffers—zero heap allocations per tick/event.
   - Real Windows leak targets: track GDI/USER object counts via `GetGuiResources` and release ephemeral GPU surfaces on drawer close.
4. **Realistic Resource Budgets**:
   - Watchdog: **< 3 MB** RSS
   - Compositor Daemon: **< 12–15 MB** RSS, **< 0.1%** idle CPU
   - Full Shell (`hyprwin-shell.exe`): **< 40–65 MB** RSS (excluding transient decoded 4K wallpaper staging), **0%** idle CPU

---

## 3. Native Graphics, DWM Capabilities & Fluid Animations

**No `wgpu` / DX12.** `wgpu` + DX12 pulls ~120–250 MB of NVIDIA driver/swapchain overhead. `hyprwin-shell.exe` renders exclusively with **Direct3D 11 + Direct2D 1.3 + DirectWrite + DirectComposition (`IDCompositionVirtualSurface`)**:

- **Zero-Cost Authentic `xray = true` Glass**:
  - On wallpaper change only: downsample on CPU (`128x128`) for < 2 ms Material You palette extraction, and run one HLSL Dual-Kawase + contrast/vibrancy/grain pass into a single **1/4-res (~0.9 MB VRAM)** blurred wallpaper texture, immediately freeing scratch targets.
  - All Caelestia drawers sample that shared 0.9 MB texture in screen-space UV clipped by an analytical **power-2.5 superellipse SDF** (`rounding = 18`, `rounding_power = 2.5`) with DirectWrite ClearType text.
  - Ephemeral `IDCompositionVirtualSurface`s are dropped when drawers close, and `IDXGIDevice3::Trim()` runs on idle.
  - `tray.recolour = true` pre-bakes each `HICON` once on `NIM_ADD`/`NIM_MODIFY` into a `32x32` alpha atlas (~128 KB).
- **Smooth Motion Without `WM_SIZE` Thrash (Milestone 2)**:
  - Never animate `popin` or workspace slides by calling `SetWindowPos`/`DeferWindowPos` 165 times/sec.
  - Use a **Zero-Copy `DwmRegisterThumbnail` Transition Stage**: cloak participating `HWND`s -> animate live GPU DWM thumbnails on a transient click-through stage `HWND` paced by `DwmFlush()` (cropping ~7px `DWMWA_EXTENDED_FRAME_BOUNDS` border delta via `rcSource`) -> issue **one** `DeferWindowPos` at final bounds -> uncloak.
  - **Z-Band DirectComposition Overlay**: because tiled Dwindle windows are disjoint, one Band-2 overlay `HWND` (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`) per monitor renders tiled alpha borders (`rgba(50453a77)`, pinned `rgba(fbba73AA)`) and inactive dim scrims (`0.05`) without per-window overlay Z-order fights. Floating windows use native `DWMWCP_ROUND` + `DWMWA_BORDER_COLOR`.
- **DWM Boundary Contract & Game Bypass**:
  - Custom blur/`xray`/18px squircles apply to **HyprWin-owned shell surfaces**, not arbitrary third-party opaque Win32 windows.
  - Physical virtual-screen coordinates (`PhysicalRect`) are strictly typed separately from DPI-independent `LogicalRect`; `DWMWA_EXTENDED_FRAME_BOUNDS` invisible ~7px Win11 shadow borders are compensated via `PhysicalRect::expand(frame_insets)`.
  - `SHQueryUserNotificationState` (`QUNS_RUNNING_D3D_FULL_SCREEN`) + borderless/allowlist game detection automatically suspends Band-2 overlays and Transition Stage animations so VRR/MPO/tearing stay untouched.
- **Hung-Window & UIPI Protection**:
  - Before `BeginDeferWindowPos`, check `IsHungAppWindow(hwnd)` (skipping hung windows for deferred retry) and use `SWP_ASYNCWINDOWPOS`. Gracefully handle `ERROR_ACCESS_DENIED` on elevated windows when running without `uiAccess="true"`.

---

## 4. Complete `explorer.exe` Replacement (`Winlogon\Shell`)

- **Tier 1 (Full Replacement — Milestone 4)** & **Tier 2 (Safe Hybrid Fallback — Milestone 3)**:
  - `hyprwin --watchdog` signals `OpenEventW(EVENT_MODIFY_STATE, L"ShellDesktopSwitchEvent")` immediately on logon to prevent Windows' 30-second black login delay.
  - Ensures `sihost.exe` and `ctfmon.exe` remain running for UWP/MSIX activation, Settings (`ms-settings:`), and IME/emoji input.
  - Sets `Explorer\Advanced\SeparateProcess = 1` so folder windows launch strictly as standalone `CabinetWClass` browsers without hijacking the desktop shell.
  - `hyprwin-shell.exe` hosts `Shell_TrayWnd` + `TrayNotifyWnd` + `Shell_SecondaryTrayWnd`, broadcasts `RegisterWindowMessageW("TaskbarCreated")`, implements `WM_COPYDATA` `SHELLTRAYDATA` (`dwSignature = 0x34753423` with 32-bit handle thunking on x64) **and** `dwData == 3` (`Shell_NotifyIconGetRect`) + `ABM_*` AppBar reservations.
  - Registers a **Sparse MSIX Package Identity** during `hyprwin shell install` so WinRT `UserNotificationListener` works legitimately.
  - **Security**: Always lock via real **`LockWorkStation()`** (never a fake `winsta0\default` lock screen).
  - **Hardware Workers**: All blocking COM/WinRT/I2C calls (WASAPI audio, SMTC media, WMI + 40–120ms DDC/CI brightness, DXGI Desktop Duplication + `Windows.Media.Ocr`, `AddClipboardFormatListener`) run on dedicated **MTA worker threads** inside `hyprwin-shell.exe`. Never send `SC_MONITORPOWER` to `HWND_BROADCAST`—post only to HyprWin's own hidden `HWND`.

---

## 5. Input, Lua Engine & Dual-Pipe IPC

- **Input Architecture**:
  - `WH_KEYBOARD_LL` runs on a **dedicated, minimal-work thread** reading only an atomic `Arc<CompiledRuntimeConfig>` snapshot and pushing events via lock-free channel (< 1 ms callback, immune to Windows' 300ms `LowLevelHooksTimeout`), paired with a hook heartbeat.
  - **Zero permanent `WH_MOUSE_LL`** (eliminates 8000Hz gaming mouse lag): `bar.showOnHover` uses a 1px edge-trigger `HWND` (`WM_MOUSEMOVE` + `TrackMouseEvent`); `follow_mouse` and Precision Touchpad HID frames (`HID_USAGE_PAGE_DIGITIZER`) use asynchronous `RegisterRawInputDevices(RIDEV_INPUTSINK)`.
- **Lua 5.4 (`mlua`) Compile-at-Load & Worker Isolation**:
  - `mlua` executes strictly on a background worker thread with a 16 MB memory cap and `HookTriggers` instruction timeout (500 ms load / 20 ms closure).
  - Evaluates `hyprland.lua` into `Arc<CompiledRuntimeConfig>`, compiling `hyprwin ...` / `qs ipc call ...` binds at load time into zero-spawn `CompiledAction::ShellIpc` / `InternalDispatch` (< 50 µs dispatch, zero `CreateProcessW` per keypress).
  - `hyprwin reload` evaluates in a fresh staging VM, validates invariants, swaps atomically, or surfaces an error toast without breaking the active desktop.
- **Authenticated Dual Named Pipes**:
  - Command pipe (`\\.\pipe\hyprwin-<uid>`) + push event pipe (`\\.\pipe\hyprwin-<uid>-events`) enforce `PIPE_REJECT_REMOTE_CLIENTS`, user-SID Medium-IL SDDL DACL (blocking Low-IL/AppContainer injection), and 64 KiB length-prefixed JSON framing (`MAX_IPC_FRAME_BYTES`).

---

## 6. Phased Strangler-Fig Roadmap

1. **Milestone 1 — Hyprland Core (`hyprwin.exe`, side-by-side with `explorer.exe`)**:
   Watchdog + shared-memory `CloakLedger`, `EnumDisplayMonitors`/`QueryDisplayConfig` + `DWMWA_EXTENDED_FRAME_BOUNDS`, Dwindle BSP + `DWMWA_CLOAK` workspaces, `mlua` compile-at-load + hot-reload, lock-free `WH_KEYBOARD_LL`, secured Named Pipe IPC, native `DWMWCP_ROUND` + `DWMWA_BORDER_COLOR`.
   *Gate:* 1 week daily driving, `< 12 MB` RSS, `< 0.1%` idle CPU, 0 stuck windows under `taskkill /F`.
2. **Milestone 2 — Hyprland Polish (`hyprwin.exe`, side-by-side)**:
   Band-2 DComp tiled borders/dimming, `DwmRegisterThumbnail` Transition Stage animations, `WM_DISPLAYCHANGE` hotplug, `SHQueryUserNotificationState` game bypass, Core Audio/SMTC/idle (`LockWorkStation()`), optional signed `uiAccess="true"` build.
   *Gate:* Smooth 165 Hz motion, zero VRR/game stutter, `< 18 MB` RSS.
3. **Milestone 3 — Native Caelestia Shell (`hyprwin.exe` + `hyprwin-shell.exe`)**:
   D3D11/D2D/DWrite/DComp shell (hover bar, 1/4-res `xray` glass, Material You palette, `nucleo-matcher` launcher, sidebar quick toggles, OSD, cheatsheet, Sparse MSIX notifications). Taskbar hidden; `CTRL+SUPER+R` restarts shell independently.
   *Gate:* Combined RSS `< 65 MB`, zero tiling/hook impact on shell restart.
4. **Milestone 4 — Complete `explorer.exe` Replacement (`Winlogon\Shell`)**:
   `ShellDesktopSwitchEvent`, `sihost.exe`/`ctfmon.exe`, `SeparateProcess=1`, `Shell_TrayWnd` (`SHELLTRAYDATA` + `Shell_NotifyIconGetRect`), DXGI capture + `Windows.Media.Ocr`, clipboard picker, Raw Input PTP gestures, async DDC/CI + WMI brightness.
   *Gate:* Cold boot directly into HyprWin without `explorer.exe` desktop process, verified rollback in Windows 11 VM + bare metal.

---

## 7. Explicit YAGNI Cut List & Platform Mappings

| Linux `BASE_SETUP.md` Item | v2 Decision | Windows Mapping |
|---|---|---|
| `CTRL + ALT + Delete` session menu | **CUT** (Kernel SAS) | Rebound to `SUPER + Escape` (`CTRL+ALT+Backspace` reserved for watchdog recovery). |
| Custom `hyprlock` / Quickshell lock overlay | **CUT** (Insecure) | Always invoke native `LockWorkStation()`. |
| Per-app foreign `xray` blur, `dim_inactive`, `rounding_power = 2.5` | **CUT** | Full shaders/blur/squircles on `hyprwin-shell` surfaces only; native DWM corners + Band-2 borders on third-party apps. |
| `match = { title = ".*\\.exe$" }` | **CUT** (Wine artifact) | `SHQueryUserNotificationState` + fullscreen rect + explicit game allowlist. |
| `zoom_factor` (`magnification.dll`) | **CUT / DEFER** | Breaks HDR/VRR/multi-DPI; bind native `magnify.exe` or defer post-M4. |
| `xwayland`, `wlogout`, `fuzzel`, `cliphist`, `grim`/`slurp`, `playerctl`, `wpctl`, `kitty` | **CUT** | Native Win32/WinRT APIs + Windows terminals (`wezterm`, `alacritty`, `wt`). |
| Embedded ASUS hardware control (`ROG Control`) | **CUT** (Delegate) | Keep window rules for **G-Helper**; `rog` quick toggle focuses/launches G-Helper. |
| `wgpu` / DX12 renderer | **CUT** | `D3D11 + Direct2D 1.3 + DirectWrite + DirectComposition`. |

---

## 8. Cross-OS Verification Strategy (Linux Host → Windows Target)

1. **Instant Linux Tests (`cargo test --workspace`)**: Pure Rust `hyprwin-core` + `hyprwin-lua` + `MockBackend` Pathology Simulator (UIPI `AccessDenied`, hung `EndDeferWindowPos`, `SIGKILL` `CloakLedger` drain, mixed-DPI conversion).
2. **Linux MSVC Cross-Check (`cargo xwin clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings`)**: Compiles and typechecks all real `windows` FFI code on Linux in seconds.
3. **Linux Headless Shell Verification (M3)**: Dev-only `PaintCommand` golden PNG rasterizer (`tiny-skia` + `cosmic-text`) renders Caelestia UI stills/animations on Linux without touching Windows binaries.
4. **Windows 11 QEMU/KVM Snapshot VM (Never Wine)**: All real DWM cloaking, hooks, `Shell_TrayWnd`, Sparse MSIX, and `Winlogon\Shell` cold-boot testing runs in a snapshotted Windows 11 VM with 2-second rollback before touching bare metal.
