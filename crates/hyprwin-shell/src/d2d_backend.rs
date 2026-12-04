//! Native Windows Direct3D 11 + Direct2D 1.3 + DirectWrite + `DirectComposition` shell backend.

#![allow(dead_code, unsafe_code)]

use windows::Win32::Foundation::BOOL;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGIDevice3};
use windows::core::{Error as WinError, Interface};

/// Holds the shared D3D11 + DXGI + `DirectComposition` device pair for `hyprwin-shell`.
#[derive(Debug)]
pub struct DCompRenderer {
    pub d3d_device: ID3D11Device,
    pub dcomp_device: IDCompositionDevice,
}

impl DCompRenderer {
    /// Initializes hardware D3D11 (falling back to WARP inside VMs/sandboxes without GPU)
    /// and binds an `IDCompositionDevice` for zero-VRAM virtual surfaces.
    ///
    /// # Errors
    /// Returns a Win32/COM error if neither hardware nor WARP D3D11 initialization succeeds.
    pub fn initialize() -> Result<Self, WinError> {
        let d3d_device = create_d3d11_device(D3D_DRIVER_TYPE_HARDWARE)
            .or_else(|_| create_d3d11_device(D3D_DRIVER_TYPE_WARP))?;
        let dxgi_device: IDXGIDevice = d3d_device.cast()?;

        // SAFETY: `dxgi_device` is a valid COM pointer obtained from `d3d_device.cast()`
        // with `D3D11_CREATE_DEVICE_BGRA_SUPPORT` enabled.
        let dcomp_device: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device)? };

        Ok(Self {
            d3d_device,
            dcomp_device,
        })
    }

    /// Calls `IDXGIDevice3::Trim()` when all drawers close so the driver reclaims staging buffers.
    pub fn trim_driver_memory(&self) {
        if let Ok(dxgi3) = self.d3d_device.cast::<IDXGIDevice3>() {
            // SAFETY: `dxgi3` is a live `IDXGIDevice3` interface backed by `self.d3d_device`.
            unsafe { dxgi3.Trim() };
        }
    }

    /// Commits pending `DirectComposition` visual tree updates atomically.
    ///
    /// # Errors
    /// Returns a COM error if `IDCompositionDevice::Commit` fails.
    pub fn commit(&self) -> Result<(), WinError> {
        // SAFETY: `self.dcomp_device` is a valid initialized `IDCompositionDevice`.
        unsafe { self.dcomp_device.Commit() }
    }
}

fn create_d3d11_device(
    driver_type: windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE,
) -> Result<ID3D11Device, WinError> {
    let levels = [D3D_FEATURE_LEVEL_11_0];
    let mut device: Option<ID3D11Device> = None;
    let _bool_unused = BOOL::from(false);

    // SAFETY: All out-pointers are valid stack references and `levels` lives across the call.
    unsafe {
        D3D11CreateDevice(
            None,
            driver_type,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            None,
        )?;
    }
    device.ok_or_else(WinError::from_win32)
}
