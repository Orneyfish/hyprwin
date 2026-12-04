# Base Setup Specification (Extracted from Active Linux Environment)

This document records the exact behavior, visual design, keybindings, and shell configuration of the active Hyprland + Lua + Quickshell (`caelestia`) setup to serve as the canonical target for **HyprWin**.

## 1. Configuration Architecture (`hyprland.lua`)

- Entry point: `hyprland.lua` loads core helpers and services, then layers modules in deterministic order:
  1. `hyprland.lib`, `hyprland.services`
  2. `hyprland.env` → optional `custom.env`
  3. `hyprland.execs`, `hyprland.general`, `hyprland.rules`, `hyprland.colors`, `hyprland.keybinds`
  4. Optional overrides: `custom.execs`, `custom.general`, `custom.rules`, `custom.keybinds`
  5. Optional `workspaces.lua` and `monitors.lua`
  6. `hyprland.shellOverrides.main`
- Uses the `hl.*` Lua DSL (`hl.config`, `hl.monitor`, `hl.gesture`, `hl.curve`, `hl.animation`, `hl.bind`, `hl.dsp.*`, `hl.window_rule`, `hl.layer_rule`, `hl.workspace_rule`, `hl.env`).
- Shell variant: `qsConfig = "caelestia"`, settings command `qs -c caelestia ipc call nexus open`.

## 2. Monitor Layout (`custom/general.lua`)

Dynamic, code-owned monitor rules (no static coordinate persistence):
- Internal panel (`desc:BOE 0x0A69` on Linux reference; mapped on Windows to internal eDP/embedded display): `mode = "preferred"`, `position = "0x0"`, `scale = 1.0`.
- Wildcard external monitor (`output = ""`): `mode = "highres"` (highest native resolution at highest supported refresh rate for that resolution), `position = "auto-right"`, `scale = 1.0`.

## 3. Tiling, Borders, Rounding, Blur, Shadow (`hyprland/general.lua` + `hyprland/colors.lua`)

- **Layout**: `dwindle` with `preserve_split = true`, `smart_split = false`, `smart_resizing = false`.
- **Gaps & Snap**:
  - `gaps_in = 4`, `gaps_out = 5`, `gaps_workspaces = 50`
  - `snap.enabled = true`, `window_gap = 4`, `monitor_gap = 5`, `respect_gaps = true`
  - `special:special` workspace rule: `gaps_out = 30`
- **Borders & Colors**:
  - `border_size = 1`, `resize_on_border = true`, `no_focus_fallback = true`, `allow_tearing = true`
  - Active border: `rgba(50453a77)` (warm bronze translucent; overrides base cyan `rgba(0DB7D455)`)
  - Inactive border: `rgba(211a1433)`
  - Pinned window border (`pin = 1`): gradient `rgba(fbba73AA) rgba(fbba7377)`
  - Background color: `rgba(19120cFF)`
- **Decoration**:
  - `rounding = 18`, `rounding_power = 2.5`
  - `blur`: `enabled = true`, `xray = true`, `special = false`, `new_optimizations = true`, `size = 10`, `passes = 3`, `brightness = 1`, `noise = 0.05`, `contrast = 0.89`, `vibrancy = 0.5`, `vibrancy_darkness = 0.5`, `popups = false`, `input_methods = true`
  - `shadow`: `enabled = true`, `range = 20`, `offset = {0, 2}`, `render_power = 4`, `color = "rgba(00000020)"` (disabled on tiled windows via `float = 0 -> no_shadow = true`)
  - `dim_inactive = true`, `dim_strength = 0.05`, `dim_special = 0.2`

## 4. Animation Curves & Leaves (`hyprland/general.lua`)

Custom cubic beziers:
- `expressiveFastSpatial`: `(0.42, 1.67), (0.21, 0.90)`
- `expressiveSlowSpatial`: `(0.39, 1.29), (0.35, 0.98)`
- `expressiveDefaultSpatial`: `(0.38, 1.21), (0.22, 1.00)`
- `emphasizedDecel`: `(0.05, 0.70), (0.10, 1.00)`
- `emphasizedAccel`: `(0.30, 0.00), (0.80, 0.15)`
- `standardDecel`: `(0.00, 0.00), (0.00, 1.00)`
- `menu_decel`: `(0.10, 1.00), (0.00, 1.00)`
- `menu_accel`: `(0.52, 0.03), (0.72, 0.08)`
- `stall`: `(1.00, -0.10), (0.70, 0.85)`

Leaf animations:
- `windowsIn`: speed `3.0`, `emphasizedDecel`, `popin 80%`
- `fadeIn`: speed `3.0`, `emphasizedDecel`
- `windowsOut`: speed `2.0`, `emphasizedDecel`, `popin 90%`
- `fadeOut`: speed `2.0`, `emphasizedDecel`
- `windowsMove`: speed `3.0`, `emphasizedDecel`, `slide`
- `border`: speed `10.0`, `emphasizedDecel`
- `layersIn`: speed `2.7`, `emphasizedDecel`, `popin 93%`
- `layersOut`: speed `2.4`, `menu_accel`, `popin 94%`
- `fadeLayersIn`: speed `0.5`, `menu_decel`
- `fadeLayersOut`: speed `2.7`, `stall`
- `workspaces`: speed `7.0`, `menu_decel`, `slide`
- `specialWorkspaceIn`: speed `2.8`, `emphasizedDecel`, `slidevert`
- `specialWorkspaceOut`: speed `1.2`, `emphasizedAccel`, `slidevert`
- `zoomFactor`: speed `3.0`, `standardDecel`

## 5. Input, Gestures & Misc (`hyprland/general.lua` + `custom/general.lua`)

- Keyboard: `kb_layout = "us"`, `numlock_by_default = true`, `repeat_delay = 250`, `repeat_rate = 35`.
- Mouse: `follow_mouse = 1`, `off_window_axis_events = 2`.
- Touchpad: `natural_scroll = true`, `disable_while_typing = true`, `clickfinger_behavior = false` (corner right-click enabled on single-button clickpads), `scroll_factor = 0.7`.
- Gestures:
  - 3-finger swipe → move window
  - 3-finger pinch → fullscreen
  - 4-finger horizontal → workspace switch (`workspace_swipe_distance = 700`, `cancel_ratio = 0.2`, `min_speed_to_force = 5`, `direction_lock = true`, `direction_lock_threshold = 10`, `create_new = true`)
  - 4-finger up / down → toggle workspace overview (`quickshell:overviewWorkspacesToggle`)
- Misc: `vrr = 0`, `mouse_move_enables_dpms = true`, `key_press_enables_dpms = true`, `animate_manual_resizes = false`, `animate_mouse_windowdragging = false`, `focus_on_activate = true`, `scroll_event_delay = 0`, `hide_special_on_workspace_change = true`, `zoom_factor` clamped `1.0..=3.0` (`±0.3` steps).

## 6. Window & Layer Rules (`hyprland/rules.lua` + `custom/rules.lua`)

- Floating & centered modals: `Open File`, `Select a File`, `Open Folder`, `Save As`, `Library`, `File Upload`, `*wants to save`, `*wants to open`, `Choose wallpaper` (`60% x 65%`), audio/network/settings dialogs (`45% x 45%`).
- Picture-in-Picture (`Picture-in-Picture`): `float`, `keep_aspect_ratio`, `pin`, `size = 25% x 25%`, `move = (73%, 72%)`.
- Screen-sharing banner (`*is sharing (a window|your screen)*`): `float`, `pin`, centered near bottom (`y = monitor_h - window_h - 12`).
- Immediate / tearing mode (no compositor interference): `*.exe`, `*minecraft*`, `steam_app*` (mapped on Windows to game processes / fullscreen DirectX/Vulkan titles).
- Utility popups:
  - `btop-monitor` → `float`, `55% x 55%`, centered.
  - `LocalSend` / file share → `float`, `45% x 55%`, centered.
  - `ROG Control` (Windows counterpart: G-Helper / ASUS Armory hook) → main window `float` + `center`; companion windows (`Fans and Power`, `Keyboard Lighting`, `Extra`) `float` + `move = (40, (monitor_h - window_h)/2)`.
- Layer rules: `xray = true` across shell surfaces, `blur` + `ignore_alpha = 0.6` on bar/dock/indicator/overview/cheatsheet, `no_anim` on selection/overview/picker/osk/indicator.

## 7. Keybindings (`hyprland/keybinds.lua` + `custom/keybinds.lua`)

- **Shell & Drawers**:
  - Double-tap `Super` → app launcher
  - `SUPER + Tab` → workspace overview / window switcher
  - `SUPER + J` → toggle bar (`drawers toggle bar`)
  - `SUPER + A / B / O` → toggle sidebar (`drawers toggle sidebar`)
  - `CTRL + ALT + Delete` → session menu (`drawers toggle session`)
  - `SUPER + Slash` → styled keybind cheatsheet
  - `CTRL + SUPER + R` → restart shell widgets
  - `CTRL + SUPER + T` / `CTRL + SUPER + ALT + T` / `CTRL + SUPER + SHIFT + D` → wallpaper selector / random wallpaper / light-dark scheme toggle
- **Windows & Screen**:
  - `ALT + Tab` → cycle windows (`cycle_next`)
  - `SUPER + H` → minimize / restore last hidden window toggle
  - `SUPER + Minus / Equal` (and numpad `-` / `+`) → cursor/screen zoom `1.0..=3.0` (`±0.3`)
- **Utilities**:
  - `SUPER + V` → clipboard history picker
  - `SUPER + Period` → emoji picker
  - `SUPER + SHIFT + S` → region screenshot (`picker openClip`)
  - `SUPER + SHIFT + A` → region visual search
  - `SUPER + SHIFT + X` → region OCR to clipboard
  - `SUPER + SHIFT + C` → color picker (`#RRGGBB` to clipboard)
  - `Print` / `CTRL + Print` → fullscreen screenshot to clipboard (and `Pictures/Screenshots` file)
  - `SUPER + CTRL + Escape` → toggle floating performance monitor
- **Hardware, Media & Lid (`locked = true`)**:
  - Volume up/down/mute (`XF86AudioRaiseVolume`, `XF86AudioLowerVolume`, `XF86AudioMute`, `SUPER + SHIFT + M`)
  - Mic mute (`XF86AudioMicMute`, `ALT + XF86AudioMute`, `SUPER + ALT + M`)
  - Media (`XF86AudioPlay/Pause/Next/Prev`, `SUPER + SHIFT + P/N/B`, `SUPER + SHIFT + ALT + mouse:275/276`)
  - Brightness (`XF86MonBrightnessUp/Down`, `5%` step)
  - Lid switch (`switch:on/off:Lid Switch`): if external monitor connected, disable internal panel and lock session; otherwise suspend; re-enable internal panel on open
  - Performance profile hotkeys (`XF86Launch1`, `CTRL + SHIFT + F12`, `CTRL + SHIFT + F5`, `CTRL + SHIFT + ALT + F5`)

## 8. Quickshell / Caelestia Shell (`~/.config/caelestia/shell.json`)

- `appearance.transparency.enabled = true`
- `background.wallpaperEnabled = true`
- `bar`: `persistent = false`, `showOnHover = true`
  - `statusIcons`: enabled = `lockStatus`, `audio`, `network`, `bluetooth`, `battery`; disabled = `microphone`, `kbLayout`
  - `tray`: `background = true`, `recolour = true`
- `general.apps.terminal = ["kitty"]` (Windows: configurable terminal e.g. `wezterm` / `alacritty` / `wt`)
- `general.idle.timeouts`:
  1. `180s` → `lock` (`inhibitWhenAudio: false`, `inhibitWhenCharging: true`, `respectInhibitors: true`)
  2. `300s` → `dpms off` / return `dpms on` (`inhibitWhenAudio: false`, `inhibitWhenCharging: false`, `respectInhibitors: true`)
  3. `600s` → `suspendThenHibernate` (`inhibitWhenAudio: false`, `inhibitWhenCharging: true`, `respectInhibitors: true`)
- `launcher`: `showOnHover = false`, `useFuzzy.apps = true`
- `services.gpuType = "Nvidia"`
- `utilities.quickToggles`: enabled = `wifi`, `bluetooth`, `display`, `rog`, `mic`, `settings`, `gameMode`, `dnd`; disabled = `vpn`

---

## 9. Windows v2 Platform Mapping (EGM Audit Decisions)

- `CTRL + ALT + Delete` (kernel SAS on Windows) → remapped to **`SUPER + Escape`** for session menu; **`CTRL + ALT + Backspace`** reserved as kernel `RegisterHotKey` emergency recovery chord.
- `hyprlock` / custom user-mode lock overlay → mapped to native **`LockWorkStation()`** (real `Winlogon` desktop security).
- `match = { title = ".*\\.exe$" }` (Linux Wine/Proton tearing rule) → replaced with **`SHQueryUserNotificationState` (`QUNS_RUNNING_D3D_FULL_SCREEN`)** + fullscreen/process allowlist.
- `ROG Control` → delegated to **G-Helper** on Windows (window rules + `rog` quick toggle launch/focus).
- Default terminal apps (`shell.json`) → `["wezterm", "alacritty", "wt"]`.
- `blur.xray` / `rounding_power = 2.5` → applied cleanly to HyprWin-owned `hyprwin-shell` DirectComposition surfaces; third-party apps use native `DWMWCP_ROUND` + Band-2 DComp borders.
