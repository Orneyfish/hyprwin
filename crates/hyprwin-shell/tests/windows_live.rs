#![cfg(target_os = "windows")]

use hyprwin_shell::d2d_backend::DCompRenderer;

#[test]
fn windows_live_d3d11_and_directcomposition_init() -> Result<(), String> {
    let renderer = DCompRenderer::initialize()
        .map_err(|e| format!("DCompRenderer::initialize failed: {e}"))?;
    renderer
        .commit()
        .map_err(|e| format!("DCompRenderer::commit failed: {e}"))?;
    renderer.trim_driver_memory();
    Ok(())
}
