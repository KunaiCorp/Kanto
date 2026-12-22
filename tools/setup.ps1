# Prépare un clone pour la compilation : sources de whisper.cpp, libclang, puis build de distribution
# dans .tools\build-dl (D24 : backends chargés à la demande, toutes les variantes CPU, Vulkan).
# Utilisé sur un poste de dev et par GitHub Actions. Compatible Windows PowerShell 5.1 et PowerShell 7.
# Prérequis : git, Visual Studio 2022 Build Tools (C++), SDK Vulkan (sauf -NoVulkan).
[CmdletBinding()]
param(
    [switch]$NoVulkan,
    # recompile whisper.cpp même si un build existe déjà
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
    if ($LASTEXITCODE -ne 0) { throw "$Exe a échoué ($LASTEXITCODE)" }
}

# Sources de whisper.cpp
if (-not (Test-Path (Join-Path $Source 'CMakeLists.txt'))) {
    Invoke-Native 'git' @('clone', '--depth', '1', '--branch', $WhisperVersion, 'https://github.com/ggml-org/whisper.cpp.git', $Source)
}

# libclang (bindgen) : LIBCLANG_PATH, LLVM installé, sinon paquet pip dans .tools\libclang
$LibClang = Join-Path $Tools 'libclang'
if (-not $env:LIBCLANG_PATH -and
    -not (Test-Path (Join-Path $LibClang 'clang\native\libclang.dll')) -and
    -not (Test-Path (Join-Path $env:ProgramFiles 'LLVM\bin\libclang.dll'))) {
    Invoke-Native 'python' @('-m', 'pip', 'install', '--target', $LibClang, 'libclang==18.1.1')
}

$HasBuild = (Test-Path (Join-Path $Build 'bin\Release\whisper.dll')) -and
    ($NoVulkan -or (Test-Path (Join-Path $Build 'bin\Release\ggml-vulkan.dll')))
if ($HasBuild -and -not $Force) {
    "whisper.cpp déjà compilé : $Build (-Force pour recompiler)"
    return
}

# CMake : PATH, copie portable dans .tools, sinon celui de Visual Studio
$CMake = (Get-Command cmake -ErrorAction SilentlyContinue | Select-Object -First 1).Source
if (-not $CMake) {
    $CMake = Get-ChildItem (Join-Path $Tools 'cmake-*\bin\cmake.exe') -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty FullName
}
if (-not $CMake) {
    $VsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $CMake = & $VsWhere -latest -products * -find 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe'
}
if (-not $CMake) { throw 'CMake introuvable' }

$Options = @(
    '-S', $Source, '-B', $Build, '-A', 'x64',
    '-DGGML_BACKEND_DL=ON', '-DGGML_CPU_ALL_VARIANTS=ON', '-DGGML_NATIVE=OFF', '-DBUILD_SHARED_LIBS=ON',
    '-DWHISPER_BUILD_TESTS=OFF', '-DWHISPER_BUILD_EXAMPLES=OFF', '-DWHISPER_SDL2=OFF'
)

# Vulkan : SDK officiel (VULKAN_SDK), sinon montage sans administrateur dans .tools\vk (glslc, en-têtes et vulkan-1.lib)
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
    throw 'SDK Vulkan introuvable : l''installer (https://vulkan.lunarg.com/sdk/home) ou relancer avec -NoVulkan'
}

Invoke-Native $CMake $Options
Invoke-Native $CMake @('--build', $Build, '--config', 'Release', '--parallel')
"whisper.cpp $WhisperVersion compilé : $Build"
