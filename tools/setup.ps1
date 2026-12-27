# Prepares a clone for building: whisper.cpp sources, libclang, then the distribution build
# in .tools\build-dl (D24: backends loaded on demand, all CPU variants, Vulkan).
# Used on a dev machine and by GitHub Actions. Compatible with Windows PowerShell 5.1 and PowerShell 7.
# Prerequisites: git, Visual Studio 2022 Build Tools (C++), Vulkan SDK (unless -NoVulkan).
[CmdletBinding()]
param(
    [switch]$NoVulkan,
    # rebuild whisper.cpp even if a build already exists
    [switch]$Force
)
$ErrorActionPreference = 'Stop'
$WhisperVersion = 'v1.9.6'
$Root = Split-Path -Parent $PSScriptRoot
$Tools = Join-Path $Root '.tools'
$Source = Join-Path $Tools 'whisper.cpp'
$Build = Join-Path $Tools 'build-dl'
New-Item -ItemType Directory -Path $Tools -Force | Out-Null

function Invoke-Native([string]$Exe, [string[]]$Arguments) {
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Exe failed ($LASTEXITCODE)" }
}

# whisper.cpp sources
if (-not (Test-Path (Join-Path $Source 'CMakeLists.txt'))) {
    Invoke-Native 'git' @('clone', '--depth', '1', '--branch', $WhisperVersion, 'https://github.com/ggml-org/whisper.cpp.git', $Source)
}

# libclang (bindgen): LIBCLANG_PATH, installed LLVM, otherwise pip package in .tools\libclang
$LibClang = Join-Path $Tools 'libclang'
if (-not $env:LIBCLANG_PATH -and
    -not (Test-Path (Join-Path $LibClang 'clang\native\libclang.dll')) -and
    -not (Test-Path (Join-Path $env:ProgramFiles 'LLVM\bin\libclang.dll'))) {
    Invoke-Native 'python' @('-m', 'pip', 'install', '--target', $LibClang, 'libclang==18.1.1')
}

$HasBuild = (Test-Path (Join-Path $Build 'bin\Release\whisper.dll')) -and
    ($NoVulkan -or (Test-Path (Join-Path $Build 'bin\Release\ggml-vulkan.dll')))
if ($HasBuild -and -not $Force) {
    "whisper.cpp already built: $Build (-Force to rebuild)"
    return
}

# CMake: PATH, portable copy in .tools, otherwise the Visual Studio one
$CMake = (Get-Command cmake -ErrorAction SilentlyContinue | Select-Object -First 1).Source
if (-not $CMake) {
    $CMake = Get-ChildItem (Join-Path $Tools 'cmake-*\bin\cmake.exe') -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty FullName
}
if (-not $CMake) {
    $VsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $CMake = & $VsWhere -latest -products * -find 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe'
}
if (-not $CMake) { throw 'CMake not found' }

$Options = @(
    '-S', $Source, '-B', $Build, '-A', 'x64',
    '-DGGML_BACKEND_DL=ON', '-DGGML_CPU_ALL_VARIANTS=ON', '-DGGML_NATIVE=OFF', '-DBUILD_SHARED_LIBS=ON',
    '-DWHISPER_BUILD_TESTS=OFF', '-DWHISPER_BUILD_EXAMPLES=OFF', '-DWHISPER_SDL2=OFF'
)

# Vulkan: official SDK (VULKAN_SDK), otherwise the no-admin setup in .tools\vk (glslc, headers and vulkan-1.lib)
$LocalVk = Join-Path $Tools 'vk'
if ($NoVulkan) {
    $Options += '-DGGML_VULKAN=OFF'
}
elseif ($env:VULKAN_SDK) {
    $Options += '-DGGML_VULKAN=ON'
}
elseif (Test-Path (Join-Path $LocalVk 'Library\bin\glslc.exe')) {
    $env:PATH = (Join-Path $LocalVk 'Library\bin') + ';' + $env:PATH
    $Options += @(
        '-DGGML_VULKAN=ON',
        "-DVulkan_INCLUDE_DIR=$LocalVk\headers\include",
        "-DVulkan_LIBRARY=$LocalVk\Library\lib\vulkan-1.lib",
        "-DVulkan_GLSLC_EXECUTABLE=$LocalVk\Library\bin\glslc.exe",
        "-DSPIRV-Headers_DIR=$LocalVk\spirv\share\cmake\SPIRV-Headers"
    )
}
else {
    throw 'Vulkan SDK not found: install it (https://vulkan.lunarg.com/sdk/home) or rerun with -NoVulkan'
}

Invoke-Native $CMake $Options
Invoke-Native $CMake @('--build', $Build, '--config', 'Release', '--parallel')
"whisper.cpp $WhisperVersion built: $Build"
