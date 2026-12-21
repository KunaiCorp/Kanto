set -e
cd /c/dev/Whisper_soft/spike
curl -sSL -o bin/whisper-bin-x64.zip https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip
H=https://huggingface.co/ggerganov/whisper.cpp/resolve/main
for M in tiny base small small-q5_1 medium-q5_0 large-v3-turbo-q5_0 large-v3-turbo-q8_0; do
  [ -s models/ggml-$M.bin ] || curl -sSL -o models/ggml-$M.bin $H/ggml-$M.bin
  echo "ok $M $(stat -c %s models/ggml-$M.bin)"
done
curl -sSL -o models/ggml-silero-v5.1.2.bin https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin
echo "ok vad $(stat -c %s models/ggml-silero-v5.1.2.bin)"
echo DONE
