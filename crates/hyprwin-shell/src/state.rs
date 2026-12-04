//! Dynamic interactive state model, component identifiers, and pointer/IPC actions
//! driving `hyprwin-shell` and per-component verification.

use std::collections::HashSet;

use hyprwin_core::{DrawerTarget, QuickToggleId, ShellConfig, ShellState, StatusIconId};

use crate::paint::{IconKind, PaintList};

/// Semantic accent role used for launcher app icon pills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppBadgeRole {
    Success,
    Primary,
    Warning,
    Info,
}

/// Top dashboard navigation tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DashboardTab {
    Dash,
    Media,
    Performance,
    Weather,
}

impl DashboardTab {
    /// Ordered dashboard tabs matching the top bar switcher.
    pub const ALL: [Self; 4] = [Self::Dash, Self::Media, Self::Performance, Self::Weather];

    /// Human-readable tab label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dash => "Dashboard",
            Self::Media => "Media",
            Self::Performance => "Performance",
            Self::Weather => "Weather",
        }
    }

    /// Icon shown above each tab label in Caelestia's `Tabs.qml`.
    pub const fn icon(self) -> IconKind {
        match self {
            Self::Dash => IconKind::DashboardGrid,
            Self::Media => IconKind::Music,
            Self::Performance => IconKind::SpeedGauge,
            Self::Weather => IconKind::Cloud,
        }
    }
}

/// Metadata for a media track surfaced in the Dashboard SMTC player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaTrack {
    pub title: String,
    pub source: String,
}

/// Playback state for the Dashboard SMTC media widget.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaState {
    pub tracks: Vec<MediaTrack>,
    pub track_index: usize,
    pub playing: bool,
    pub progress: f32,
}

impl MediaState {
    /// Returns the currently selected track.
    pub fn current_track(&self) -> Option<&MediaTrack> {
        self.tracks.get(self.track_index)
    }
}

/// Live system resource telemetry rendered across Dash and Performance tabs.
#[derive(Debug, Clone, PartialEq)]
pub struct TelemetryState {
    pub cpu_pct: u8,
    pub cpu_name: String,
    pub cpu_temp_c: u8,
    pub gpu_pct: u8,
    pub gpu_name: String,
    pub gpu_temp_c: u8,
    pub ram_mb: u32,
    pub ram_frac: f32,
    pub ram_used_gib: f32,
    pub ram_total_gib: f32,
    pub storage_pct: u8,
    pub storage_used_gib: u32,
    pub storage_total_gib: u32,
    pub storage_mount: String,
    pub net_down_history: Vec<f32>,
    pub net_up_history: Vec<f32>,
    pub net_down_label: String,
    pub net_up_label: String,
    pub net_total_label: String,
    pub battery_pct: u8,
    pub battery_charging: bool,
    pub battery_status: String,
}

/// Single day entry inside [`WeatherState::forecast`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeatherDay {
    pub day: String,
    pub date: String,
    pub icon: IconKind,
    pub min_c: i16,
    pub max_c: i16,
}

/// Complete atmospheric state rendered in Caelestia's `WeatherTab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeatherState {
    pub city: String,
    pub date_full: String,
    pub temp_c: i16,
    pub feels_like_c: i16,
    pub description: String,
    pub icon: IconKind,
    pub humidity_pct: u8,
    pub wind_kmh: u8,
    pub sunrise: String,
    pub sunset: String,
    pub forecast: Vec<WeatherDay>,
}

/// Launcher catalog entry with keyword tags for fuzzy matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherApp {
    pub icon: IconKind,
    pub title: String,
    pub subtitle: String,
    pub keywords: String,
    pub badge: AppBadgeRole,
}

/// Unique identifier for every renderable/interactive sub-component across the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComponentId {
    // Left vertical bar / taskbar / sidebar
    BarOsLogo,
    BarWorkspace(u8),
    BarActiveWindow,
    BarTrayItem(u8),
    BarClock,
    BarStatusIcon(StatusIconId),
    BarPowerButton,

    // Topbar dashboard
    DashboardTab(DashboardTab),
    DashboardClockCard,
    DashboardMediaPrev,
    DashboardMediaPlayPause,
    DashboardMediaNext,
    DashboardMediaScrub,
    DashboardTelemetryCard,
    DashboardTabBody,

    // Right sidebar utilities & OSD
    OsdVolumePill,
    KeepAwakeSwitch,
    AudioMuteToggle,
    AudioVolumeSlider,
    MicStatusRow,
    QuickToggle(QuickToggleId),

    // Bottom fuzzy launcher
    LauncherSearchInput,
    LauncherResultRow(usize),
}

/// Semantic user/IPC actions dispatched when clicking components or invoking binds.
#[derive(Debug, Clone, PartialEq)]
pub enum ComponentAction {
    ToggleDrawer(DrawerTarget),
    SwitchWorkspace(u8),
    FocusActiveWindow,
    ActivateTrayItem(u8),
    ToggleClockCalendar,
    InspectStatusIcon(StatusIconId),
    SelectDashboardTab(DashboardTab),
    MediaPrev,
    MediaTogglePlayPause,
    MediaNext,
    MediaSeek(f32),
    SetVolumePercent(u8),
    ToggleKeepAwake,
    ToggleAudioMute,
    ToggleMicMute,
    ToggleQuickSetting(QuickToggleId),
    FocusLauncherSearch,
    LaunchApp(String),
}

/// Complete mutable UI state rendered by [`crate::layout::build_scene_with_model`].
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug)]
pub struct ShellModel {
    pub shell_state: ShellState,
    pub active_workspace: u8,
    pub occupied_workspaces: [bool; 5],
    pub active_window_title: String,
    pub active_window_icon: IconKind,
    pub clock_hour: String,
    pub clock_minute: String,
    pub date_label: String,
    pub shell_status: String,
    pub rss_status: String,
    pub username: String,
    pub uptime_label: String,
    pub audio_device: String,
    pub keep_awake: bool,
    pub dashboard_tab: DashboardTab,
    pub media: MediaState,
    pub telemetry: TelemetryState,
    pub weather: WeatherState,
    pub volume_percent: u8,
    pub audio_muted: bool,
    pub mic_muted: bool,
    pub osd_visible: bool,
    pub active_toggles: HashSet<QuickToggleId>,
    pub launcher_query: String,
    pub launcher_selected: usize,
    pub launcher_fuzzy: bool,
    pub launcher_apps: Vec<LauncherApp>,
    pub last_action: Option<ComponentAction>,
}

impl ShellModel {
    /// Returns the full showcase state matching the default Caelestia `FullOverview` scene.
    pub fn demo_default(cfg: &ShellConfig) -> Self {
        let mut shell_state = ShellState::new();
        shell_state.toggle_drawer(DrawerTarget::Bar);
        shell_state.toggle_drawer(DrawerTarget::Dashboard);
        shell_state.toggle_drawer(DrawerTarget::Sidebar);
        shell_state.toggle_drawer(DrawerTarget::Launcher);

        let active_toggles = HashSet::from([
            QuickToggleId::Wifi,
            QuickToggleId::Bluetooth,
            QuickToggleId::Rog,
            QuickToggleId::GameMode,
        ]);

        Self {
            shell_state,
            active_workspace: 2,
            occupied_workspaces: [true, true, true, false, false],
            active_window_title: "kitty".to_string(),
            active_window_icon: IconKind::Terminal,
            clock_hour: "17".to_string(),
            clock_minute: "34".to_string(),
            date_label: "Friday, Dec 4".to_string(),
            shell_status: "Shell: Winlogon Ready".to_string(),
            rss_status: "5.2 / 30 GiB | 2560x1440".to_string(),
            username: "orneyfish".to_string(),
            uptime_label: "up 4h 18m".to_string(),
            audio_device: "Speakers (Realtek / WASAPI)".to_string(),
            keep_awake: false,
            dashboard_tab: DashboardTab::Dash,
            media: MediaState {
                tracks: vec![
                    MediaTrack {
                        title: "Aurora Midnight".to_string(),
                        source: "Spotify (SMTC)".to_string(),
                    },
                    MediaTrack {
                        title: "Nordic Drift".to_string(),
                        source: "Spotify (SMTC)".to_string(),
                    },
                    MediaTrack {
                        title: "Wayland Sunsets".to_string(),
                        source: "Local FLAC".to_string(),
                    },
                ],
                track_index: 0,
                playing: true,
                progress: 0.62,
            },
            telemetry: default_telemetry(),
            weather: default_weather(),
            volume_percent: 68,
            audio_muted: false,
            mic_muted: false,
            osd_visible: true,
            active_toggles,
            launcher_query: "hypr".to_string(),
            launcher_selected: 0,
            launcher_fuzzy: cfg.launcher.fuzzy_apps,
            launcher_apps: default_launcher_apps(),
            last_action: None,
        }
    }

    /// Returns the clean desktop state (only left bar visible, all overlay drawers closed).
    pub fn clean_default(cfg: &ShellConfig) -> Self {
        let mut model = Self::demo_default(cfg);
        model.shell_state = ShellState::new();
        model.shell_state.toggle_drawer(DrawerTarget::Bar);
        model.osd_visible = false;
        model
    }

    /// Filters launcher entries using the active `launcher_query`.
    pub fn filtered_launcher_apps(&self, fuzzy: bool) -> Vec<&LauncherApp> {
        let query = self.launcher_query.trim().to_ascii_lowercase();
        if query.is_empty() {
            return self.launcher_apps.iter().collect();
        }
        self.launcher_apps
            .iter()
            .filter(|app| {
                let title_lower = app.title.to_ascii_lowercase();
                let sub_lower = app.subtitle.to_ascii_lowercase();
                let kw_lower = app.keywords.to_ascii_lowercase();
                if title_lower.contains(&query)
                    || sub_lower.contains(&query)
                    || kw_lower.contains(&query)
                {
                    return true;
                }
                if !fuzzy {
                    return false;
                }
                title_lower
                    .split_whitespace()
                    .chain(kw_lower.split_whitespace())
                    .any(|token| is_subsequence(&query, token))
            })
            .collect()
    }

    /// Applies a semantic [`ComponentAction`] and records it in `last_action`.
    pub fn apply_action(&mut self, action: ComponentAction) {
        self.last_action = Some(action.clone());
        match action {
            ComponentAction::ToggleDrawer(drawer) => {
                self.shell_state.toggle_drawer(drawer);
            }
            ComponentAction::SwitchWorkspace(ws) => {
                let clamped = ws.clamp(1, 5);
                self.active_workspace = clamped;
                self.occupied_workspaces[usize::from(clamped - 1)] = true;
            }
            ComponentAction::FocusActiveWindow
            | ComponentAction::ActivateTrayItem(_)
            | ComponentAction::InspectStatusIcon(_)
            | ComponentAction::FocusLauncherSearch => {}
            ComponentAction::ToggleClockCalendar => {
                self.shell_state.toggle_drawer(DrawerTarget::Dashboard);
            }
            ComponentAction::SelectDashboardTab(tab) => {
                self.dashboard_tab = tab;
            }
            ComponentAction::MediaPrev => {
                if !self.media.tracks.is_empty() {
                    let len = self.media.tracks.len();
                    self.media.track_index = (self.media.track_index + len - 1) % len;
                    self.media.progress = 0.0;
                }
            }
            ComponentAction::MediaTogglePlayPause => {
                self.media.playing = !self.media.playing;
            }
            ComponentAction::MediaNext => {
                if !self.media.tracks.is_empty() {
                    self.media.track_index = (self.media.track_index + 1) % self.media.tracks.len();
                    self.media.progress = 0.0;
                }
            }
            ComponentAction::MediaSeek(frac) => {
                self.media.progress = frac.clamp(0.0, 1.0);
            }
            ComponentAction::SetVolumePercent(vol) => {
                self.volume_percent = vol.min(100);
                self.audio_muted = false;
                self.osd_visible = true;
            }
            ComponentAction::ToggleKeepAwake => {
                self.keep_awake = !self.keep_awake;
            }
            ComponentAction::ToggleAudioMute => {
                self.audio_muted = !self.audio_muted;
                self.osd_visible = true;
            }
            ComponentAction::ToggleMicMute => {
                self.mic_muted = !self.mic_muted;
                if self.mic_muted {
                    self.active_toggles.insert(QuickToggleId::Mic);
                } else {
                    self.active_toggles.remove(&QuickToggleId::Mic);
                }
            }
            ComponentAction::ToggleQuickSetting(id) => {
                if !self.active_toggles.remove(&id) {
                    self.active_toggles.insert(id);
                }
                if id == QuickToggleId::Mic {
                    self.mic_muted = self.active_toggles.contains(&QuickToggleId::Mic);
                }
            }
            ComponentAction::LaunchApp(title) => {
                self.active_window_title = title;
                self.shell_state.toggle_drawer(DrawerTarget::Launcher);
            }
        }
    }

    /// Hit-tests `(x, y)` against `list`, maps the topmost interactive component
    /// to a [`ComponentAction`], and applies it to `self`.
    pub fn click_at(&mut self, list: &PaintList, x: f32, y: f32) -> Option<ComponentAction> {
        let region = *list.hit_test(x, y)?;
        let action = match region.id {
            ComponentId::BarOsLogo => ComponentAction::ToggleDrawer(DrawerTarget::Launcher),
            ComponentId::BarWorkspace(ws) => ComponentAction::SwitchWorkspace(ws),
            ComponentId::BarActiveWindow => ComponentAction::FocusActiveWindow,
            ComponentId::BarTrayItem(idx) => ComponentAction::ActivateTrayItem(idx),
            ComponentId::BarClock => ComponentAction::ToggleClockCalendar,
            ComponentId::BarStatusIcon(id) => ComponentAction::InspectStatusIcon(id),
            ComponentId::BarPowerButton => ComponentAction::ToggleDrawer(DrawerTarget::Session),
            ComponentId::DashboardTab(tab) => ComponentAction::SelectDashboardTab(tab),
            ComponentId::DashboardMediaPrev => ComponentAction::MediaPrev,
            ComponentId::DashboardMediaPlayPause => ComponentAction::MediaTogglePlayPause,
            ComponentId::DashboardMediaNext => ComponentAction::MediaNext,
            ComponentId::DashboardMediaScrub => {
                let frac = ((x - region.rect.x) / region.rect.w.max(1.0)).clamp(0.0, 1.0);
                ComponentAction::MediaSeek(frac)
            }
            ComponentId::OsdVolumePill | ComponentId::AudioMuteToggle => {
                ComponentAction::ToggleAudioMute
            }
            ComponentId::KeepAwakeSwitch => ComponentAction::ToggleKeepAwake,
            ComponentId::AudioVolumeSlider => {
                let frac = ((x - region.rect.x) / region.rect.w.max(1.0)).clamp(0.0, 1.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let vol = (frac * 100.0).round() as u8;
                ComponentAction::SetVolumePercent(vol)
            }
            ComponentId::MicStatusRow => ComponentAction::ToggleMicMute,
            ComponentId::QuickToggle(id) => ComponentAction::ToggleQuickSetting(id),
            ComponentId::LauncherSearchInput => ComponentAction::FocusLauncherSearch,
            ComponentId::LauncherResultRow(idx) => {
                self.launcher_selected = idx;
                let title = self
                    .filtered_launcher_apps(self.launcher_fuzzy)
                    .get(idx)
                    .map_or_else(|| "Unknown".to_string(), |a| a.title.clone());
                ComponentAction::LaunchApp(title)
            }
            ComponentId::DashboardClockCard
            | ComponentId::DashboardTelemetryCard
            | ComponentId::DashboardTabBody => return None,
        };
        self.apply_action(action.clone());
        Some(action)
    }
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut chars = needle.chars();
    let Some(mut cur) = chars.next() else {
        return true;
    };
    for h in haystack.chars() {
        if h == cur {
            let Some(next) = chars.next() else {
                return true;
            };
            cur = next;
        }
    }
    false
}

fn default_launcher_apps() -> Vec<LauncherApp> {
    vec![
        LauncherApp {
            icon: IconKind::Terminal,
            title: "Kitty".to_string(),
            subtitle: "Terminal Emulator  ·  SUPER+Return".to_string(),
            keywords: "hypr kitty shell terminal console".to_string(),
            badge: AppBadgeRole::Success,
        },
        LauncherApp {
            icon: IconKind::Code,
            title: "Antigravity".to_string(),
            subtitle: "Code Editor  ·  SUPER+C".to_string(),
            keywords: "hypr antigravity ide rust editor".to_string(),
            badge: AppBadgeRole::Primary,
        },
        LauncherApp {
            icon: IconKind::Rog,
            title: "ROG Control".to_string(),
            subtitle: "ASUS Performance & Fans  ·  XF86Launch1".to_string(),
            keywords: "hypr rog asus fan power".to_string(),
            badge: AppBadgeRole::Warning,
        },
        LauncherApp {
            icon: IconKind::Folder,
            title: "Explorer (SeparateProcess)".to_string(),
            subtitle: "File Browser  ·  SUPER+E".to_string(),
            keywords: "hypr files explorer windows folder".to_string(),
            badge: AppBadgeRole::Info,
        },
    ]
}

fn default_telemetry() -> TelemetryState {
    TelemetryState {
        cpu_pct: 12,
        cpu_name: "12th Gen Intel Core i9-12900H".to_string(),
        cpu_temp_c: 52,
        gpu_pct: 8,
        gpu_name: "NVIDIA RTX 3070 Ti Laptop".to_string(),
        gpu_temp_c: 47,
        ram_mb: 38,
        ram_frac: 0.17,
        ram_used_gib: 5.2,
        ram_total_gib: 30.0,
        storage_pct: 30,
        storage_used_gib: 571,
        storage_total_gib: 1900,
        storage_mount: "/  NVMe 1.9T".to_string(),
        net_down_history: vec![
            0.18, 0.24, 0.42, 0.35, 0.62, 0.58, 0.78, 0.64, 0.51, 0.72, 0.88, 0.67, 0.55, 0.74,
            0.82, 0.69,
        ],
        net_up_history: vec![
            0.08, 0.10, 0.14, 0.12, 0.22, 0.19, 0.28, 0.24, 0.18, 0.26, 0.34, 0.25, 0.20, 0.30,
            0.32, 0.27,
        ],
        net_down_label: "42.8 MB/s".to_string(),
        net_up_label: "6.4 MB/s".to_string(),
        net_total_label: "↓1.8G ↑240M".to_string(),
        battery_pct: 100,
        battery_charging: true,
        battery_status: "Full".to_string(),
    }
}

fn default_weather() -> WeatherState {
    WeatherState {
        city: "Bengaluru".to_string(),
        date_full: "Friday, December 4".to_string(),
        temp_c: 18,
        feels_like_c: 17,
        description: "Clear Twilight Sky".to_string(),
        icon: IconKind::MoonStars,
        humidity_pct: 54,
        wind_kmh: 8,
        sunrise: "06:28".to_string(),
        sunset: "17:52".to_string(),
        forecast: vec![
            WeatherDay {
                day: "Today".to_string(),
                date: "Dec 4".to_string(),
                icon: IconKind::MoonStars,
                min_c: 14,
                max_c: 24,
            },
            WeatherDay {
                day: "Sat".to_string(),
                date: "Dec 5".to_string(),
                icon: IconKind::PartlyCloudy,
                min_c: 15,
                max_c: 25,
            },
            WeatherDay {
                day: "Sun".to_string(),
                date: "Dec 6".to_string(),
                icon: IconKind::Sun,
                min_c: 16,
                max_c: 26,
            },
            WeatherDay {
                day: "Mon".to_string(),
                date: "Dec 7".to_string(),
                icon: IconKind::Cloud,
                min_c: 15,
                max_c: 23,
            },
            WeatherDay {
                day: "Tue".to_string(),
                date: "Dec 8".to_string(),
                icon: IconKind::Rain,
                min_c: 14,
                max_c: 21,
            },
            WeatherDay {
                day: "Wed".to_string(),
                date: "Dec 9".to_string(),
                icon: IconKind::PartlyCloudy,
                min_c: 14,
                max_c: 24,
            },
            WeatherDay {
                day: "Thu".to_string(),
                date: "Dec 10".to_string(),
                icon: IconKind::Sun,
                min_c: 15,
                max_c: 26,
            },
        ],
    }
}
