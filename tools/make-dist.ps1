# Builds the portable version (D24): dist\Kanto\ + dist\Kanto-<version>.zip
# and the installer dist\Kanto-<version>-setup.msi
# Self-contained folder: exe, whisper.cpp DLLs (on-demand backends), bundled Visual C++ and OpenMP runtimes.
# Settings and models stay in %APPDATA% / %LOCALAPPDATA% (choice 1b); models are downloaded
# from the settings on first launch. Compatible with Windows PowerShell 5.1 and PowerShell 7.
# Prerequisite: tools\setup.ps1 run once (.tools\build-dl).
[CmdletBinding()]
param(
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$WhisperBuild = Join-Path $Root '.tools\build-dl'
$TargetDir = Join-Path $Root 'target-dist'
$Dist = Join-Path $Root 'dist\Kanto'

if (-not (Test-Path (Join-Path $WhisperBuild 'bin\Release\whisper.dll'))) {
    throw "distribution build of whisper.cpp missing: run tools\setup.ps1 first"
}

# Version read from tauri.conf.json
$Conf = Get-Content (Join-Path $Root 'app\src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json
$Version = $Conf.version

if (-not $SkipBuild) {
    Push-Location (Join-Path $Root 'app')
    try {
        $env:KANTO_WHISPER_BUILD = $WhisperBuild
        $env:CARGO_TARGET_DIR = $TargetDir
        & npx tauri build --no-bundle
        if ($LASTEXITCODE -ne 0) { throw "build failed ($LASTEXITCODE)" }
    }
    finally {
        Remove-Item Env:\KANTO_WHISPER_BUILD, Env:\CARGO_TARGET_DIR -ErrorAction SilentlyContinue
        Pop-Location
    }
}

# Visual C++ runtimes (app-local deployment, allowed by Microsoft)
$Vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$Redist = Get-ChildItem (Join-Path $Vs 'VC\Redist\MSVC') -Directory |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+$' } | Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
$Crt = Get-ChildItem (Join-Path $Redist.FullName 'x64') -Directory | Where-Object { $_.Name -match '^Microsoft\.VC\d+\.(CRT|OpenMP)$' }

# empty rather than delete: the folder may be the current directory of a shell or Explorer window
# the antivirus scans freshly copied files and locks them for a few seconds: retry
function Retry([scriptblock]$Action) {
    for ($I = 1; ; $I++) {
        try { & $Action; return }
        catch { if ($I -ge 6) { throw }; Write-Host "file locked, retrying ($I/5)…"; Start-Sleep -Seconds 3 }
    }
}
if (Test-Path $Dist) { Retry { Get-ChildItem $Dist -Force | Remove-Item -Recurse -Force -ErrorAction Stop } }
else { New-Item -ItemType Directory -Path $Dist | Out-Null }
$Release = Join-Path $TargetDir 'release'
Copy-Item (Join-Path $Release 'kanto.exe') $Dist
# whisper.cpp DLLs taken from the distribution build (not ones possibly left by another build)
Get-ChildItem (Join-Path $WhisperBuild 'bin\Release') -Filter '*.dll' | Copy-Item -Destination $Dist
foreach ($Dir in $Crt) {
    Get-ChildItem $Dir.FullName -Filter '*.dll' |
        Where-Object { $_.Name -match '^(msvcp140|vcruntime140|vcruntime140_1|vcomp140)\.dll$' } |
        Copy-Item -Destination $Dist
}

@"
Kanto $Version : dictée vocale locale pour Windows (whisper.cpp)

Lancer kanto.exe. Au premier lancement, les réglages s'ouvrent pour télécharger un modèle
(Parakeet v3 recommandé, 669 Mo). Ensuite : double Ctrl ou Ctrl+Alt+Espace pour dicter dans n'importe quelle fenêtre.

Prérequis : Windows 10 ou 11 64 bits, runtime WebView2 (inclus dans Windows 11).
Carte graphique : utilisée si son pilote Vulkan est présent, sinon tout tourne sur le processeur.
Données : réglages dans %APPDATA%\Kanto, modèles dans %LOCALAPPDATA%\Kanto\models.

Licence : GNU AGPL v3.0 (fichier LICENSE), sans garantie.
Code source de cette version : https://github.com/KunaiCorp/Kanto/tree/v$Version
"@ | Set-Content -Path (Join-Path $Dist 'LISEZMOI.txt') -Encoding UTF8

@"
Kanto ${Version}: local voice dictation for Windows (whisper.cpp)

Run kanto.exe. On first launch, the settings open so you can download a model
(Parakeet v3 recommended, 669 MB). Then double-tap Ctrl, or press Ctrl+Alt+Space, to dictate into any window.

Requirements: 64-bit Windows 10 or 11, WebView2 runtime (included in Windows 11).
Graphics card: used if its Vulkan driver is present, otherwise everything runs on the processor.
Data: settings in %APPDATA%\Kanto, models in %LOCALAPPDATA%\Kanto\models.

License: GNU AGPL v3.0 (LICENSE file), no warranty.
Source code for this version: https://github.com/KunaiCorp/Kanto/tree/v$Version
"@ | Set-Content -Path (Join-Path $Dist 'README.txt') -Encoding UTF8

# license and third-party notices, to be distributed with the binaries
Copy-Item (Join-Path $Root 'LICENSE'), (Join-Path $Root 'THIRD-PARTY-NOTICES.md') $Dist
& node (Join-Path $Root 'tools\make-licenses.mjs') (Join-Path $Dist 'THIRD-PARTY-LICENSES.txt')
if ($LASTEXITCODE -ne 0) { throw "license collection failed ($LASTEXITCODE)" }

$Zip = Join-Path $Root "dist\Kanto-$Version.zip"
if (Test-Path $Zip) { Remove-Item $Zip -Force }
Retry { if (Test-Path $Zip) { Remove-Item $Zip -Force }; Compress-Archive -Path $Dist -DestinationPath $Zip -ErrorAction Stop }
# MSI installer (WiX, downloaded by Tauri on first use): same files as the portable version.
# The DLLs are added through a generated config, so as not to get in the way of `tauri dev`.
$Resources = @{}
Get-ChildItem $Dist -File | Where-Object { $_.Name -notin 'kanto.exe', 'LISEZMOI.txt', 'README.txt' } |
    ForEach-Object { $Resources[$_.FullName.Replace('\', '/')] = $_.Name }
$MsiConf = @{ bundle = @{
    publisher   = 'Kunai Technology'
    licenseFile = (Join-Path $Root 'LICENSE').Replace('\', '/')
    resources   = $Resources
    targets     = @('msi')
    # adapted template: per-user install, no administrator (D29)
    windows     = @{ wix = @{ language = @('en-US', 'fr-FR'); template = (Join-Path $Root 'app\src-tauri\wix\main.wxs').Replace('\', '/') } }
} }
$MsiConfPath = Join-Path $TargetDir 'msi.conf.json'
[IO.File]::WriteAllText($MsiConfPath, ($MsiConf | ConvertTo-Json -Depth 6))
$BundleDir = Join-Path $TargetDir 'release\bundle\msi'
if (Test-Path $BundleDir) { Remove-Item $BundleDir -Recurse -Force }
Push-Location (Join-Path $Root 'app')
try {
    $env:CARGO_TARGET_DIR = $TargetDir
    & npx tauri bundle --bundles msi --config $MsiConfPath
    if ($LASTEXITCODE -ne 0) { throw "MSI creation failed ($LASTEXITCODE)" }
}
finally {
    Remove-Item Env:\CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    Pop-Location
}
# one MSI per installer language (the application itself follows Windows)
$Msi = Join-Path $Root "dist\Kanto-$Version-setup.msi"
$MsiFr = Join-Path $Root "dist\Kanto-$Version-setup-fr.msi"
Copy-Item (Get-ChildItem $BundleDir -Filter '*_en-US.msi' | Select-Object -First 1).FullName $Msi -Force
Copy-Item (Get-ChildItem $BundleDir -Filter '*_fr-FR.msi' | Select-Object -First 1).FullName $MsiFr -Force

Get-ChildItem $Dist | Select-Object Name, @{ n = 'KB'; e = { [math]::Round($_.Length / 1KB) } } | Format-Table -AutoSize
"Archive: $Zip ({0:N1} MB)" -f ((Get-Item $Zip).Length / 1MB)
"Installers: $Msi, $MsiFr ({0:N1} MB)" -f ((Get-Item $Msi).Length / 1MB)
