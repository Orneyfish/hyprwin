//! `hyprwin-shell` binary entrypoint (Caelestia UI preview rasterizer & Windows D2D/DComp host).

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use hyprwin_core::ShellConfig;
use hyprwin_shell::{
    CaelestiaScheme, SceneMode, build_scene, render_to_png_file, validate_layout_bounds,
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
           hyprwin-shell --render-preview <out.png> [--scene full|clean] [--width 1920] [--height 1080] [--scheme <path>] [--font <path>]",
        env!("CARGO_PKG_VERSION")
    );
}

fn run_check_ui() -> Result<String, String> {
    let scheme = CaelestiaScheme::espresso_tonalspot();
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

fn run_render_preview(args: &[String]) -> Result<String, String> {
    let out_path = PathBuf::from(
        args.first()
            .ok_or_else(|| "missing output PNG path after `--render-preview`".to_string())?,
    );
    let mut scene = SceneMode::FullOverview;
    let mut width = 1920_u32;
    let mut height = 1080_u32;
    let mut scheme_path: Option<PathBuf> = None;
    let mut font_path: Option<PathBuf> = None;

    let mut i = 1_usize;
    while i < args.len() {
        match args[i].as_str() {
            "--scene" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value after `--scene`".to_string())?;
                scene = match val.as_str() {
                    "full" => SceneMode::FullOverview,
                    "clean" => SceneMode::CleanDesktop,
                    other => {
                        return Err(format!("unknown scene `{other}` (use `full` or `clean`)"));
                    }
                };
                i += 2;
            }
            "--width" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value after `--width`".to_string())?;
                width = val
                    .parse::<u32>()
                    .map_err(|e| format!("invalid width `{val}`: {e}"))?;
                i += 2;
            }
            "--height" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value after `--height`".to_string())?;
                height = val
                    .parse::<u32>()
                    .map_err(|e| format!("invalid height `{val}`: {e}"))?;
                i += 2;
            }
            "--scheme" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value after `--scheme`".to_string())?;
                scheme_path = Some(PathBuf::from(val));
                i += 2;
            }
            "--font" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value after `--font`".to_string())?;
                font_path = Some(PathBuf::from(val));
                i += 2;
            }
            other => return Err(format!("unknown flag `{other}`")),
        }
    }

    let scheme = if let Some(path) = scheme_path {
        let json = std::fs::read_to_string(&path)
            .map_err(|e| format!("failed to read `{}`: {e}", path.display()))?;
        CaelestiaScheme::from_scheme_json(&json).map_err(|e| e.to_string())?
    } else {
        CaelestiaScheme::espresso_tonalspot()
    };

    let font_bytes = if let Some(path) = font_path {
        Some(
            std::fs::read(&path)
                .map_err(|e| format!("failed to read font `{}`: {e}", path.display()))?,
        )
    } else {
        None
    };

    let cfg = ShellConfig::caelestia_defaults();
    let list = build_scene(width, height, scene, &scheme, &cfg);
    validate_layout_bounds(&list)?;
    render_to_png_file(&list, font_bytes.as_deref(), &out_path).map_err(|e| e.to_string())?;

    Ok(format!(
        "rendered {}x{} {:?} preview to {} ({} commands)",
        width,
        height,
        scene,
        out_path.display(),
        list.commands.len()
    ))
}
