# Construit la version portable (D24) : dist\Kanto\ + dist\Kanto-<version>.zip
# et l'installateur dist\Kanto-<version>-setup.msi
# Dossier autonome : exe, DLL whisper.cpp (backends à la demande), runtimes Visual C++ et OpenMP embarqués.
# Réglages et modèles restent dans %APPDATA% / %LOCALAPPDATA% (choix 1b) ; les modèles se téléchargent
# depuis les réglages au premier lancement. Compatible Windows PowerShell 5.1 et PowerShell 7.
# Prérequis : tools\setup.ps1 exécuté une fois (.tools\build-dl).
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
    throw "whisper.cpp de distribution absent : lancer d'abord tools\setup.ps1"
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
# l'antivirus analyse les fichiers juste copiés et les verrouille quelques secondes : nouvelle tentative
function Retry([scriptblock]$Action) {
    for ($I = 1; ; $I++) {
        try { & $Action; return }
        catch { if ($I -ge 6) { throw }; Write-Host "fichier verrouillé, nouvelle tentative ($I/5)…"; Start-Sleep -Seconds 3 }
    }
}
if (Test-Path $Dist) { Retry { Get-ChildItem $Dist -Force | Remove-Item -Recurse -Force -ErrorAction Stop } }
else { New-Item -ItemType Directory -Path $Dist | Out-Null }
$Release = Join-Path $TargetDir 'release'
Copy-Item (Join-Path $Release 'kanto.exe') $Dist
# DLL whisper.cpp prises dans le build de distribution (pas celles éventuellement laissées par un autre build)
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

# licence et mentions des composants tiers, à distribuer avec les binaires
Copy-Item (Join-Path $Root 'LICENSE'), (Join-Path $Root 'THIRD-PARTY-NOTICES.md') $Dist
& node (Join-Path $Root 'tools\make-licenses.mjs') (Join-Path $Dist 'THIRD-PARTY-LICENSES.txt')
if ($LASTEXITCODE -ne 0) { throw "échec de la collecte des licences ($LASTEXITCODE)" }

$Zip = Join-Path $Root "dist\Kanto-$Version.zip"
if (Test-Path $Zip) { Remove-Item $Zip -Force }
Retry { if (Test-Path $Zip) { Remove-Item $Zip -Force }; Compress-Archive -Path $Dist -DestinationPath $Zip -ErrorAction Stop }
# Installateur MSI (WiX, téléchargé par Tauri au premier usage) : mêmes fichiers que la version portable.
# Les DLL sont ajoutées par une configuration générée, pour ne pas gêner `tauri dev`.
$Resources = @{}
Get-ChildItem $Dist -File | Where-Object { $_.Name -notin 'kanto.exe', 'LISEZMOI.txt' } |
    ForEach-Object { $Resources[$_.FullName.Replace('\', '/')] = $_.Name }
$MsiConf = @{ bundle = @{
    publisher   = 'Kunai Technology'
    licenseFile = (Join-Path $Root 'LICENSE').Replace('\', '/')
    resources   = $Resources
    targets     = @('msi')
    # modèle adapté : installation par utilisateur, sans administrateur (D29)
    windows     = @{ wix = @{ language = 'fr-FR'; template = (Join-Path $Root 'app\src-tauri\wix\main.wxs').Replace('\', '/') } }
} }
$MsiConfPath = Join-Path $TargetDir 'msi.conf.json'
[IO.File]::WriteAllText($MsiConfPath, ($MsiConf | ConvertTo-Json -Depth 6))
$BundleDir = Join-Path $TargetDir 'release\bundle\msi'
if (Test-Path $BundleDir) { Remove-Item $BundleDir -Recurse -Force }
Push-Location (Join-Path $Root 'app')
try {
    $env:CARGO_TARGET_DIR = $TargetDir
    & npx tauri bundle --bundles msi --config $MsiConfPath
    if ($LASTEXITCODE -ne 0) { throw "échec de la création du MSI ($LASTEXITCODE)" }
}
finally {
    Remove-Item Env:\CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    Pop-Location
}
$Msi = Join-Path $Root "dist\Kanto-$Version-setup.msi"
Copy-Item (Get-ChildItem $BundleDir -Filter '*.msi' | Select-Object -First 1).FullName $Msi -Force

Get-ChildItem $Dist | Select-Object Name, @{ n = 'Ko'; e = { [math]::Round($_.Length / 1KB) } } | Format-Table -AutoSize
"Archive : $Zip ({0:N1} Mo)" -f ((Get-Item $Zip).Length / 1MB)
"Installateur : $Msi ({0:N1} Mo)" -f ((Get-Item $Msi).Length / 1MB)
