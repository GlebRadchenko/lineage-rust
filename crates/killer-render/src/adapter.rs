//! Criação da instância wgpu e escolha do adaptador, iguais em todos os pontos de entrada nativos.

/// Instância com backends e opções lidos do ambiente (`WGPU_BACKEND`, `WGPU_DX12_COMPILER`, ...).
/// `wgpu::Instance::default()` ignora essas variáveis.
pub fn instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}

/// Escolhe o adaptador. No Windows, sem `WGPU_BACKEND` definido, a ordem é:
/// 1. Vulkan com driver próprio do fabricante. No Snapdragon X (Adreno X1-85) a cena de 300 personagens roda a
///    ~60 fps no Vulkan da Qualcomm contra ~38 fps no DX12: o custo de CPU por draw no DX12 é quase o dobro.
/// 2. DX12, para quem não tem Vulkan próprio.
/// 3. A escolha padrão do wgpu.
///
/// O Vulkan do "OpenCL, OpenGL & Vulkan Compatibility Pack" (Dozen) é uma camada sobre o D3D12 e fica de fora.
/// `WGPU_BACKEND=dx12` força o DX12.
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

/// Vulkan emulado sobre D3D12 (Dozen): o nome vem como "Microsoft Direct3D12 (...)" e o driver como "Dozen".
#[cfg(windows)]
fn layered(info: &wgpu::AdapterInfo) -> bool {
    info.backend == wgpu::Backend::Vulkan && (info.driver.contains("Dozen") || info.name.starts_with("Microsoft Direct3D12"))
}
