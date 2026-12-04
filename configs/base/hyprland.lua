-- HyprWin baseline configuration (Windows v2 port of active Hyprland Lua + Caelestia setup)

-- Dynamic monitor layout: internal display pinned at origin, external monitors auto-right
hl.monitor({
    output = "internal",
    mode = "preferred",
    position = "0x0",
    scale = 1.0,
})
hl.monitor({
    output = "",
    mode = "highres",
    position = "auto-right",
    scale = 1.0,
})

-- Precision Touchpad gestures (consumed via Raw Input HID in M4)
hl.gesture({ fingers = 3, direction = "swipe", action = "move" })
hl.gesture({ fingers = 3, direction = "pinch", action = "fullscreen" })
hl.gesture({ fingers = 4, direction = "horizontal", action = "workspace" })
hl.gesture({ fingers = 4, direction = "up", action = "ipc:drawers toggle dashboard" })
hl.gesture({ fingers = 4, direction = "down", action = "ipc:drawers toggle dashboard" })

-- Core layout, decoration, input, and misc settings
hl.config({
    general = {
        gaps_in = 4,
        gaps_out = 5,
        gaps_workspaces = 50,
        border_size = 1,
        col = {
            active_border = "rgba(50453a77)",
            inactive_border = "rgba(211a1433)",
        },
        resize_on_border = true,
        no_focus_fallback = true,
        allow_tearing = true,
        snap = {
            enabled = true,
            window_gap = 4,
            monitor_gap = 5,
            respect_gaps = true,
        },
    },
    decoration = {
        -- Squircles & xray glass apply to HyprWin shell surfaces; third-party windows use native DWM + Band-2 borders
        rounding = 18,
        rounding_power = 2.5,
        blur = {
            enabled = true,
            xray = true,
            special = false,
            new_optimizations = true,
            size = 10,
            passes = 3,
            brightness = 1.0,
            noise = 0.05,
            contrast = 0.89,
            vibrancy = 0.5,
            vibrancy_darkness = 0.5,
        },
        shadow = {
            enabled = true,
            range = 20,
            offset = { 0, 2 },
            render_power = 4,
            color = "rgba(00000020)",
        },
        dim_inactive = true,
        dim_strength = 0.05,
        dim_special = 0.2,
    },
    dwindle = {
        preserve_split = true,
        smart_split = false,
        smart_resizing = false,
    },
    input = {
        kb_layout = "us",
        numlock_by_default = true,
        repeat_delay = 250,
        repeat_rate = 35,
        follow_mouse = 1,
        touchpad = {
            natural_scroll = true,
            disable_while_typing = true,
            clickfinger_behavior = false,
            scroll_factor = 0.7,
        },
    },
    misc = {
        background_color = "rgba(19120cFF)",
        vrr = 0,
        focus_on_activate = true,
    },
    binds = {
        hide_special_on_workspace_change = true,
    },
})

-- Curves
hl.curve("expressiveFastSpatial", { type = "bezier", points = { { 0.42, 1.67 }, { 0.21, 0.90 } } })
hl.curve("expressiveSlowSpatial", { type = "bezier", points = { { 0.39, 1.29 }, { 0.35, 0.98 } } })
hl.curve("expressiveDefaultSpatial", { type = "bezier", points = { { 0.38, 1.21 }, { 0.22, 1.00 } } })
hl.curve("emphasizedDecel", { type = "bezier", points = { { 0.05, 0.70 }, { 0.10, 1.00 } } })
hl.curve("emphasizedAccel", { type = "bezier", points = { { 0.30, 0.00 }, { 0.80, 0.15 } } })
hl.curve("standardDecel", { type = "bezier", points = { { 0.00, 0.00 }, { 0.00, 1.00 } } })
hl.curve("menu_decel", { type = "bezier", points = { { 0.10, 1.00 }, { 0.00, 1.00 } } })
hl.curve("menu_accel", { type = "bezier", points = { { 0.52, 0.03 }, { 0.72, 0.08 } } })
hl.curve("stall", { type = "bezier", points = { { 1.00, -0.10 }, { 0.70, 0.85 } } })

-- Animations
hl.animation({ leaf = "windowsIn", enabled = true, speed = 3.0, bezier = "emphasizedDecel", style = "popin 80%" })
hl.animation({ leaf = "windowsOut", enabled = true, speed = 2.0, bezier = "emphasizedDecel", style = "popin 90%" })
hl.animation({ leaf = "windowsMove", enabled = true, speed = 3.0, bezier = "emphasizedDecel", style = "slide" })
hl.animation({ leaf = "workspaces", enabled = true, speed = 7.0, bezier = "menu_decel", style = "slide" })

-- Window & workspace rules (Windows fullscreen games auto-detected via SHQueryUserNotificationState)
hl.window_rule({ match = { pin = 1 }, border_color = "rgba(fbba73AA) rgba(fbba7377)" })
hl.window_rule({ match = { float = 0 }, no_shadow = true })
hl.window_rule({
    match = { title = "^([Pp]icture[-\\s]?[Ii]n[-\\s]?[Pp]icture)(.*)$" },
    float = true,
    keep_aspect_ratio = true,
    pin = true,
    size = { "(monitor_w*0.25)", "(monitor_h*0.25)" },
    move = { "(monitor_w*0.73)", "(monitor_h*0.72)" },
})
hl.workspace_rule({ workspace = "special:special", gaps_out = 30 })

-- Core keybinds (compiled at load into zero-spawn in-process IPC/dispatch actions)
hl.bind("ALT + Tab", hl.dsp.window.cycle_next(), { description = "Window: Cycle next" })
hl.bind("SUPER + J", hl.dsp.ipc("drawers toggle bar"), { description = "Shell: Toggle bar" })
hl.bind("SUPER + A", hl.dsp.ipc("drawers toggle sidebar"), { description = "Shell: Toggle sidebar" })
-- Replaces Linux CTRL+ALT+Delete (kernel SAS on Windows)
hl.bind("SUPER + Escape", hl.dsp.ipc("drawers toggle session"), { description = "Shell: Toggle session menu" })
hl.bind("SUPER + Slash", hl.dsp.ipc("drawers toggle cheatsheet"), { description = "Shell: Toggle cheatsheet" })
hl.bind("SUPER + SHIFT + S", hl.dsp.ipc("picker openClip"), { description = "Utilities: Screen snip" })
hl.bind("SUPER + H", hl.dsp.ipc("dispatch minimizetoggle"), { description = "Window: Minimize / restore" })
