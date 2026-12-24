//! The wgpu instance and the choice of the adapter, the same for all native entry points.

/// An instance with the backends and options of the environment (`WGPU_BACKEND`, `WGPU_DX12_COMPILER`, ...), which
/// `wgpu::Instance::default()` ignores.
pub fn instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}

/// Chooses the adapter. On Windows without `WGPU_BACKEND` the order is:
/// 1. Vulkan with the vendor's own driver. On a Snapdragon X (Adreno X1-85) a scene of 300 characters runs at ~60 fps
///    on Qualcomm's Vulkan and at ~38 fps on DX12, where a draw costs almost twice the CPU time.
/// 2. DX12, for machines without a Vulkan driver of their own.
/// 3. The default choice of wgpu.
///
/// The Vulkan of the "OpenCL, OpenGL & Vulkan Compatibility Pack" (Dozen) is a layer over D3D12 and is left out.
/// `WGPU_BACKEND=dx12` forces DX12.
pub async fn request(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<wgpu::Adapter, wgpu::RequestAdapterError> {
    #[cfg(windows)]
    if wgpu::Backends::from_env().is_none() {
        for backend in [wgpu::Backends::VULKAN, wgpu::Backends::DX12] {
            if let Some(adapter) = best(instance.enumerate_adapters(backend).await, surface) {
                return Ok(adapter);
            }
        }
    }
    instance.request_adapter(&wgpu::RequestAdapterOptions { compatible_surface: surface, ..Default::default() }).await
}

#[cfg(windows)]
fn best(adapters: Vec<wgpu::Adapter>, surface: Option<&wgpu::Surface<'_>>) -> Option<wgpu::Adapter> {
    let rank = |kind: wgpu::DeviceType| match kind {
        wgpu::DeviceType::DiscreteGpu => 3,
        wgpu::DeviceType::IntegratedGpu => 2,
        wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => 1,
        wgpu::DeviceType::Cpu => 0,
    };
    adapters
        .into_iter()
        .filter(|adapter| {
            let info = adapter.get_info();
            info.device_type != wgpu::DeviceType::Cpu && !layered(&info)
        })
        .filter(|adapter| surface.is_none_or(|surface| adapter.is_surface_supported(surface)))
        .max_by_key(|adapter| rank(adapter.get_info().device_type))
}

/// Vulkan emulated over D3D12 (Dozen): its name is "Microsoft Direct3D12 (...)" and its driver "Dozen".
#[cfg(windows)]
fn layered(info: &wgpu::AdapterInfo) -> bool {
    info.backend == wgpu::Backend::Vulkan && (info.driver.contains("Dozen") || info.name.starts_with("Microsoft Direct3D12"))
}
