//! What only the Windows build needs for its window.

use std::sync::Arc;

use eframe::egui_wgpu::WgpuSetup;
use eframe::wgpu::Backends;

/// Direct3D 12 first: every Windows 10 has it, together with the software
/// renderer WARP, which wgpu takes when there is no usable graphics card (old
/// drivers, virtual machines). OpenGL is the last resort. Vulkan is left out:
/// it adds nothing here and brings driver and overlay problems. `WGPU_BACKEND`
/// still overrides the choice.
pub fn configure(options: &mut eframe::NativeOptions) {
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.instance_descriptor.backends =
            Backends::from_env().unwrap_or(Backends::DX12 | Backends::GL);
    }
    // The window and task bar icon; the file's own icon is set by build.rs.
    match eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon-window.png")) {
        Ok(icon) => options.viewport.icon = Some(Arc::new(icon)),
        Err(error) => debug_assert!(false, "window icon: {error}"),
    }
}

pub fn report(error: &eframe::Error) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("StickGo")
        .set_description(format!(
            "Не удалось открыть окно программы. Обновите драйвер видеокарты.\n\n{error}"
        ))
        .show();
}
