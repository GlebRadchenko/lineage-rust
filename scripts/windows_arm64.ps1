# Builds the native client for Windows on ARM (Snapdragon X) and collects the DLLs it loads at run time.
#
#   powershell -File scripts/windows_arm64.ps1 [-OpenAL C:\path\OpenAL32.dll]
#
# - profile dist (fat LTO) with target-cpu=oryon-1 (.cargo/config.toml);
# - dxcompiler.dll and dxil.dll of the Windows SDK next to the exe: wgpu then uses DXC in place of FXC on DX12,
#   which gives faster shaders on the GPU;
# - OpenAL32.dll ARM64 (OpenAL Soft) for spatial audio; without it only 3D audio is off.
#   To build it: cmake -G Ninja -DCMAKE_BUILD_TYPE=Release -DALSOFT_EXAMPLES=OFF -DALSOFT_UTILS=OFF in a "vcvarsall arm64" prompt.
param(
    [string]$OpenAL = $env:KILLER_OPENAL_DLL
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

if ($env:PROCESSOR_ARCHITECTURE -ne 'ARM64') { Write-Warning 'This script is for Windows on ARM; on x64 the binary would be built for another CPU.' }
if (-not (Get-Command clang -ErrorAction SilentlyContinue) -and (Test-Path "$env:ProgramFiles\LLVM\bin\clang.exe")) {
    # ring (TLS of the client download) needs clang on aarch64-pc-windows-msvc
    $env:Path += ";$env:ProgramFiles\LLVM\bin"
}

cargo build --profile dist -p killer --bin killer
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$out = Join-Path $root 'target\dist'

$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\arm64\dxcompiler.dll" -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if ($sdk) {
    Copy-Item $sdk.FullName, (Join-Path $sdk.DirectoryName 'dxil.dll') $out -Force
    Write-Host "DXC: $($sdk.VersionInfo.FileVersion) from $($sdk.DirectoryName)"
} else {
    Write-Warning 'dxcompiler.dll ARM64 not found in the Windows SDK; DX12 will use FXC.'
}

if ($OpenAL -and (Test-Path $OpenAL)) {
    Copy-Item $OpenAL $out -Force
    Write-Host "OpenAL: $OpenAL"
} elseif (-not (Test-Path (Join-Path $out 'OpenAL32.dll'))) {
    Write-Warning 'No OpenAL32.dll ARM64: spatial audio is off (the rest of the audio works).'
}
Write-Host "Done: $out\killer.exe"
