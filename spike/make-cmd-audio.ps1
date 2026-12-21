# Génère des variantes de commandes vocales isolées (une par fichier) pour tester leur reconnaissance
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$Root = Join-Path $PSScriptRoot 'audio\cmd'
New-Item -ItemType Directory -Force -Path $Root | Out-Null
$Format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
$Synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$Synth.SelectVoice('Microsoft Hortense Desktop')
$List = @('Efface ça', 'Efface la phrase', 'Efface la dernière phrase', 'Annule ça', 'Annule la phrase', 'Supprime la phrase', 'Supprime ça',
  'À la ligne', 'Retour à la ligne', 'Nouveau paragraphe', "Arrête l'écoute", 'Fin de dictée', 'Stop dictée')
$I = 0
foreach ($T in $List) {
  $I++
  $P = New-Object System.Speech.Synthesis.PromptBuilder
  $P.AppendBreak([TimeSpan]::FromMilliseconds(300)); $P.AppendText($T); $P.AppendBreak([TimeSpan]::FromMilliseconds(300))
  $Synth.SetOutputToWaveFile((Join-Path $Root ('{0:D2}.wav' -f $I)), $Format)
  $Synth.Speak($P)
}
$Synth.SetOutputToNull(); $Synth.Dispose()
$List | ConvertTo-Json | Set-Content -Path (Join-Path $Root 'list.json') -Encoding UTF8
