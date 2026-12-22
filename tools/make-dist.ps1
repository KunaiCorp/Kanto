# Construit la version portable (D24) : dist\Kanto\ + dist\Kanto-<version>.zip
# Dossier autonome : exe, DLL whisper.cpp (backends à la demande), runtimes Visual C++ et OpenMP embarqués.
# Réglages et modèles restent dans %APPDATA% / %LOCALAPPDATA% (choix 1b) ; les modèles se téléchargent
# depuis les réglages au premier lancement. Compatible Windows PowerShell 5.1 et PowerShell 7.
# Prérequis : tools\build-whisper-dist.cmd exécuté une fois (.tools\build-dl).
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
    throw "whisper.cpp de distribution absent : lancer d'abord tools\build-whisper-dist.cmd"
}

# Version lue dans tauri.conf.json
$Conf = Get-Content (Join-Path $Root 'app\src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json
$Version = $Conf.version

if (-not $SkipBuild) {
    Push-Location (Join-Path $Root 'app')
    try {
        $env:KANTO_WHISPER_BUILD = $WhisperBuild
        $env:CARGO_TARGET_DIR = $TargetDir
        & npx tauri build --no-bundle
        if ($LASTEXITCODE -ne 0) { throw "échec de la compilation ($LASTEXITCODE)" }
    }
    finally {
        Remove-Item Env:\KANTO_WHISPER_BUILD, Env:\CARGO_TARGET_DIR -ErrorAction SilentlyContinue
        Pop-Location
    }
}

# Runtimes Visual C++ (déploiement local à l'application, autorisé par Microsoft)
$Vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$Redist = Get-ChildItem (Join-Path $Vs 'VC\Redist\MSVC') -Directory |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+$' } | Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
$Crt = Get-ChildItem (Join-Path $Redist.FullName 'x64') -Directory | Where-Object { $_.Name -match '^Microsoft\.VC\d+\.(CRT|OpenMP)$' }

# vider plutôt que supprimer : le dossier peut être le répertoire courant d'un shell ou d'un explorateur
if (Test-Path $Dist) { Get-ChildItem $Dist -Force | Remove-Item -Recurse -Force }
else { New-Item -ItemType Directory -Path $Dist | Out-Null }
$Release = Join-Path $TargetDir 'release'
Copy-Item (Join-Path $Release 'kanto.exe') $Dist
# DLL whisper.cpp prises dans le build de distribution (pas celles éventuellement laissées par un autre build)
# parakeet.dll : autre moteur livré par whisper.cpp, inutilisé
Get-ChildItem (Join-Path $WhisperBuild 'bin\Release') -Filter '*.dll' | Where-Object { $_.Name -ne 'parakeet.dll' } | Copy-Item -Destination $Dist
foreach ($Dir in $Crt) {
    Get-ChildItem $Dir.FullName -Filter '*.dll' |
        Where-Object { $_.Name -match '^(msvcp140|vcruntime140|vcruntime140_1|vcomp140)\.dll$' } |
        Copy-Item -Destination $Dist
}

@"
Kanto $Version : dictée vocale locale pour Windows (whisper.cpp)

Lancer kanto.exe. Au premier lancement, les réglages s'ouvrent pour télécharger un modèle
(Small recommandé, 488 Mo). Ensuite : double Ctrl ou Ctrl+Alt+Espace pour dicter dans n'importe quelle fenêtre.

Prérequis : Windows 10 ou 11 64 bits, runtime WebView2 (inclus dans Windows 11).
Carte graphique : utilisée si son pilote Vulkan est présent, sinon tout tourne sur le processeur.
Données : réglages dans %APPDATA%\Kanto, modèles dans %LOCALAPPDATA%\Kanto\models.
"@ | Set-Content -Path (Join-Path $Dist 'LISEZMOI.txt') -Encoding UTF8

# licence et mentions des composants tiers, à distribuer avec les binaires
Copy-Item (Join-Path $Root 'LICENSE'), (Join-Path $Root 'THIRD-PARTY-NOTICES.md') $Dist

$Zip = Join-Path $Root "dist\Kanto-$Version.zip"
if (Test-Path $Zip) { Remove-Item $Zip -Force }
Compress-Archive -Path $Dist -DestinationPath $Zip
Get-ChildItem $Dist | Select-Object Name, @{ n = 'Ko'; e = { [math]::Round($_.Length / 1KB) } } | Format-Table -AutoSize
"Archive : $Zip ({0:N1} Mo)" -f ((Get-Item $Zip).Length / 1MB)
