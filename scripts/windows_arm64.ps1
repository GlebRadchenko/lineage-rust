# Compila o cliente nativo para Windows on ARM (Snapdragon X) e junta as DLLs que ele carrega em tempo de execução.
#
#   powershell -File scripts/windows_arm64.ps1 [-OpenAL C:\caminho\OpenAL32.dll]
#
# - perfil dist (LTO fat) com target-cpu=oryon-1 (.cargo/config.toml);
# - dxcompiler.dll e dxil.dll do Windows SDK ao lado do exe: o wgpu passa a usar o DXC no lugar do FXC no DX12,
#   com shaders mais rápidos na GPU;
# - OpenAL32.dll ARM64 (OpenAL Soft) para o áudio espacial; sem ela só o áudio 3D fica desligado.
#   Para compilar: cmake -G Ninja -DCMAKE_BUILD_TYPE=Release -DALSOFT_EXAMPLES=OFF -DALSOFT_UTILS=OFF num prompt "vcvarsall arm64".
param(
    [string]$OpenAL = $env:KILLER_OPENAL_DLL
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

if ($env:PROCESSOR_ARCHITECTURE -ne 'ARM64') { Write-Warning 'Este script é para Windows on ARM; em x64 o binário sairia para outra CPU.' }
if (-not (Get-Command clang -ErrorAction SilentlyContinue) -and (Test-Path "$env:ProgramFiles\LLVM\bin\clang.exe")) {
    # o ring (TLS do download do cliente) precisa do clang no aarch64-pc-windows-msvc
    $env:Path += ";$env:ProgramFiles\LLVM\bin"
}

cargo build --profile dist -p killer --bin killer
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$out = Join-Path $root 'target\dist'

$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\arm64\dxcompiler.dll" -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if ($sdk) {
    Copy-Item $sdk.FullName, (Join-Path $sdk.DirectoryName 'dxil.dll') $out -Force
    Write-Host "DXC: $($sdk.VersionInfo.FileVersion) de $($sdk.DirectoryName)"
} else {
    Write-Warning 'dxcompiler.dll ARM64 não encontrado no Windows SDK; o DX12 usará o FXC.'
}

if ($OpenAL -and (Test-Path $OpenAL)) {
    Copy-Item $OpenAL $out -Force
    Write-Host "OpenAL: $OpenAL"
} elseif (-not (Test-Path (Join-Path $out 'OpenAL32.dll'))) {
    Write-Warning 'Sem OpenAL32.dll ARM64: o áudio espacial fica desligado (o resto do áudio funciona).'
}
Write-Host "Pronto: $out\killer.exe"
