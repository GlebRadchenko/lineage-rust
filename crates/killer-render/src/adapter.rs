//! Criação da instância wgpu e escolha do adaptador, iguais em todos os pontos de entrada nativos.

/// Instância com backends e opções lidos do ambiente (`WGPU_BACKEND`, `WGPU_DX12_COMPILER`, ...).
/// `wgpu::Instance::default()` ignora essas variáveis.
pub fn instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}

/// Escolhe o adaptador. No Windows, sem `WGPU_BACKEND` definido, a ordem é:
/// 1. DX12, o driver principal das GPUs no Windows.
/// 2. Vulkan com driver próprio do fabricante, para quem não tem DX12 utilizável.
/// 3. A escolha padrão do wgpu.
///
/// No Snapdragon X (Adreno X1-85, driver 31.0.137.0) o Vulkan da Qualcomm é mais rápido (~60 fps contra ~40 fps
/// na cena de 300 personagens, por custo de CPU por draw), mas pisca em branco; quem quiser testar usa
/// `WGPU_BACKEND=vulkan`. O Vulkan do "Compatibility Pack" (Dozen) é uma camada sobre o D3D12 e fica de fora.
pub async fn request(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<wgpu::Adapter, wgpu::RequestAdapterError> {
    #[cfg(windows)]
    if wgpu::Backends::from_env().is_none() {
        for backend in [wgpu::Backends::DX12, wgpu::Backends::VULKAN] {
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
