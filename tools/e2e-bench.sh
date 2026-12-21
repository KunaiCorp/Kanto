#!/bin/bash
# Mini-bench automatique (D18) dans l'app réelle : lance l'app isolée (APPDATA, WebView2, 2e instance autorisée),
# puis tools/e2e-bench.mjs pilote les réglages par CDP. L'app passe par `timeout` : lancée directement en arrière-plan
# (ou par node), le processus de mesure ne progressait plus (non expliqué, voir le README). Usage : SCRATCH=<dossier> [WS_EXE=<exe>] bash tools/e2e-bench.sh
set -u
ROOT=C:/dev/Whisper_soft
EXE=${WS_EXE:-$ROOT/target/release/whisper-soft.exe}
OUT=$SCRATCH/ws-settings
mkdir -p "$OUT"
rm -rf "$SCRATCH/appdata-bench"
APPDATA="$SCRATCH/appdata-bench" WHISPER_SOFT_MODELS=$ROOT/spike/models WHISPER_SOFT_SETTINGS=1 WHISPER_SOFT_MULTI_INSTANCE=1 \
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9223 WEBVIEW2_USER_DATA_FOLDER="$SCRATCH/webview2-test-$$" \
  timeout 170 "$EXE" > "$OUT/app.log" 2>&1 &
APP=$!
WINPID=$(cat /proc/$APP/winpid 2>/dev/null)
node.exe "$ROOT/tools/e2e-bench.mjs"
# arrêt de l'app de test seulement (enfants du « timeout » lancé ici), jamais l'instance de l'utilisateur
powershell.exe -NoProfile -Command "Get-CimInstance Win32_Process -Filter \"ParentProcessId=$WINPID\" | % { Stop-Process -Id \$_.ProcessId -Force }" > /dev/null 2>&1
kill $APP 2>/dev/null
wait $APP 2>/dev/null
exit 0
