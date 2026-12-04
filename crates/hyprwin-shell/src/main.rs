//! `hyprwin-shell` binary entrypoint (Caelestia UI preview rasterizer & Windows D2D/DComp host).

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use hyprwin_core::ShellConfig;
use hyprwin_shell::{
    CaelestiaScheme, FontSet, SceneMode, build_scene, render_to_png_file, run_component_test_suite,
    validate_layout_bounds,
};

#[cfg(target_os = "windows")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("hyprwin-shell {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--check-ui") => match run_check_ui() {
            Ok(msg) => {
                println!("{msg}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("UI check failed: {err}");
                ExitCode::FAILURE
            }
        },
        Some("--test-components") => match run_test_components() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("component verification failed: {err}");
                ExitCode::FAILURE
            }
        },
        Some("--render-preview") => match run_render_preview(&args[1..]) {
            Ok(msg) => {
                println!("{msg}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("preview render failed: {err}");
                ExitCode::FAILURE
            }
        },
        None | Some("--help" | "-h") => {
            print_usage();
            ExitCode::SUCCESS
        }
        Some(flag) => {
            eprintln!("unknown option `{flag}`");
            print_usage();
            ExitCode::FAILURE
        }
    }
}

fn print_usage() {
    println!(
        "hyprwin-shell {} — Caelestia native shell\n\
         Usage:\n  \
           hyprwin-shell --check-ui\n  \
           hyprwin-shell --test-components\n  \
           hyprwin-shell --render-preview <out.png> [--scene full|clean] [--theme twilight|espresso] [--width 1920] [--height 1080] [--scheme <path>] [--font <ui.ttf>] [--font-bold <ui-bold.ttf>] [--font-mono <mono.ttf>]",
        env!("CARGO_PKG_VERSION")
    );
}

fn run_check_ui() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let full = build_scene(1920, 1080, SceneMode::FullOverview, &scheme, &cfg);
    validate_layout_bounds(&full)?;
    let clean = build_scene(1920, 1080, SceneMode::CleanDesktop, &scheme, &cfg);
    validate_layout_bounds(&clean)?;
    Ok(format!(
        "ok: Caelestia UI validated ({} full commands, {} clean commands, 0 panel overlaps)",
        full.commands.len(),
        clean.commands.len()
    ))
}

fn run_test_components() -> Result<(), String> {
    let reports = run_component_test_suite()?;
    for rep in &reports {
        println!("[PASS] {}: {}", rep.name, rep.detail);
    }
    println!(
        "ok: all {} component test groups passed (0 overlaps)",
        reports.len()
    );
    Ok(())
}

struct PreviewOpts {
    out_path: PathBuf,
    scene: SceneMode,
    theme: String,
    width: u32,
    height: u32,
    scheme_path: Option<PathBuf>,
    font_ui: Option<PathBuf>,
    font_bold: Option<PathBuf>,
    font_mono: Option<PathBuf>,
}

fn parse_preview_opts(args: &[String]) -> Result<PreviewOpts, String> {
    let out_path = PathBuf::from(
        args.first()
            .ok_or_else(|| "missing output PNG path after `--render-preview`".to_string())?,
    );
    let mut opts = PreviewOpts {
        out_path,
        scene: SceneMode::FullOverview,
        theme: "twilight".to_string(),
        width: 1920,
        height: 1080,
        scheme_path: None,
        font_ui: None,
        font_bold: None,
        font_mono: None,
    };

    let mut i = 1_usize;
    while i < args.len() {
        let next = |flag: &str| -> Result<String, String> {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("missing value after `{flag}`"))
        };
        match args[i].as_str() {
            "--scene" => {
                opts.scene = match next("--scene")?.as_str() {
                    "full" => SceneMode::FullOverview,
                    "clean" => SceneMode::CleanDesktop,
                    other => {
                        return Err(format!("unknown scene `{other}` (use `full` or `clean`)"));
                    }
                };
            }
            "--theme" => {
                opts.theme = next("--theme")?;
            }
            "--width" => {
                let val = next("--width")?;
                opts.width = val
                    .parse::<u32>()
                    .map_err(|e| format!("invalid width `{val}`: {e}"))?;
            }
            "--height" => {
                let val = next("--height")?;
                opts.height = val
                    .parse::<u32>()
                    .map_err(|e| format!("invalid height `{val}`: {e}"))?;
            }
            "--scheme" => opts.scheme_path = Some(PathBuf::from(next("--scheme")?)),
            "--font" => opts.font_ui = Some(PathBuf::from(next("--font")?)),
            "--font-bold" => opts.font_bold = Some(PathBuf::from(next("--font-bold")?)),
            "--font-mono" => opts.font_mono = Some(PathBuf::from(next("--font-mono")?)),
            other => return Err(format!("unknown flag `{other}`")),
        }
        i += 2;
    }

    Ok(opts)
}

fn read_opt_font(path: Option<&PathBuf>) -> Result<Option<Vec<u8>>, String> {
    match path {
        Some(p) => std::fs::read(p)
            .map(Some)
            .map_err(|e| format!("failed to read font `{}`: {e}", p.display())),
        None => Ok(None),
    }
}

fn run_render_preview(args: &[String]) -> Result<String, String> {
    let opts = parse_preview_opts(args)?;

    let scheme = if let Some(path) = opts.scheme_path {
        let json = std::fs::read_to_string(&path)
            .map_err(|e| format!("failed to read `{}`: {e}", path.display()))?;
        CaelestiaScheme::from_scheme_json(&json).map_err(|e| e.to_string())?
    } else {
        match opts.theme.as_str() {
            "twilight" => CaelestiaScheme::caelestia_twilight(),
            "espresso" => CaelestiaScheme::espresso_tonalspot(),
            other => {
                return Err(format!(
                    "unknown theme `{other}` (use `twilight` or `espresso`)"
                ));
            }
        }
    };

    let ui_bytes = read_opt_font(opts.font_ui.as_ref())?;
    let bold_bytes = read_opt_font(opts.font_bold.as_ref())?;
    let mono_bytes = read_opt_font(opts.font_mono.as_ref())?;
    let fonts = FontSet {
        ui_regular: ui_bytes.as_deref(),
        ui_bold: bold_bytes.as_deref(),
        mono: mono_bytes.as_deref(),
    };

    let cfg = ShellConfig::caelestia_defaults();
    let list = build_scene(opts.width, opts.height, opts.scene, &scheme, &cfg);
    validate_layout_bounds(&list)?;
    render_to_png_file(&list, fonts, &opts.out_path).map_err(|e| e.to_string())?;

    Ok(format!(
        "rendered {}x{} {:?} (`{}`) preview to {} ({} commands)",
        opts.width,
        opts.height,
        opts.scene,
        scheme.name,
        opts.out_path.display(),
        list.commands.len()
    ))
}
