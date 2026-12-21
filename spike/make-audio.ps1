# Génère les échantillons audio du spike (voix SAPI française, WAV 16 kHz mono 16 bits)
# Compatible PowerShell 5.1 et 7
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$Root = Join-Path $PSScriptRoot 'audio'
New-Item -ItemType Directory -Force -Path $Root | Out-Null

$Phrases = @(
  'Bonjour à tous, je vous confirme la réunion de demain à dix heures dans la salle du troisième étage.',
  'Il faudra redémarrer le serveur de fichiers après la mise à jour de sécurité de mardi.',
  'Pensez à vérifier que le script PowerShell tourne bien avec les droits administrateur.',
  'Le déploiement de Windows 11 sur les quarante postes du service comptable est prévu pour janvier.',
  "Merci de m'envoyer le compte rendu avant vendredi midi."
)
$Format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
$Synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$Synth.SelectVoice('Microsoft Hortense Desktop')
$Synth.Rate = 0

$Ref = @()
for ($I = 0; $I -lt $Phrases.Count; $I++) {
  $File = Join-Path $Root ('phrase{0}.wav' -f ($I + 1))
  $Synth.SetOutputToWaveFile($File, $Format)
  $Synth.Speak($Phrases[$I])
  $Ref += [pscustomobject]@{ File = Split-Path $File -Leaf; Text = $Phrases[$I] }
}
# Enchaînement des 5 phrases avec 1,2 s de silence (test VAD)
$Prompt = New-Object System.Speech.Synthesis.PromptBuilder
foreach ($P in $Phrases) { $Prompt.AppendText($P); $Prompt.AppendBreak([TimeSpan]::FromMilliseconds(1200)) }
$Synth.SetOutputToWaveFile((Join-Path $Root 'enchaine.wav'), $Format)
$Synth.Speak($Prompt)

# Scénario commandes vocales (D11) + pause courte intra-phrase (400 ms, ne doit pas couper le segment)
$Cmd = New-Object System.Speech.Synthesis.PromptBuilder
$Steps = @(
  @('Bonjour Marc,', 400), @('je te confirme la livraison des postes pour lundi.', 1200),
  @('À la ligne.', 1200),
  @('Le technicien passera vers quatorze heures.', 1200),
  @('Annule la phrase.', 1200),
  @('Le technicien passera vers quinze heures.', 1200),
  @('Nouveau paragraphe.', 1200),
  @('Merci et bonne journée.', 1200),
  @('Fin de dictée.', 1200),
  @('Ce texte ne doit pas être transcrit.', 1200)
)
foreach ($S in $Steps) { $Cmd.AppendText($S[0]); $Cmd.AppendBreak([TimeSpan]::FromMilliseconds($S[1])) }
$Synth.SetOutputToWaveFile((Join-Path $Root 'commandes.wav'), $Format)
$Synth.Speak($Cmd)
$Synth.SetOutputToNull()
$Synth.Dispose()
$Ref += [pscustomobject]@{ File = 'enchaine.wav'; Text = ($Phrases -join ' ') }
$Ref | ConvertTo-Json | Set-Content -Path (Join-Path $Root 'reference.json') -Encoding UTF8
Write-Output ('{0} fichiers générés dans {1}' -f $Ref.Count, $Root)
