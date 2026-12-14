#!/usr/bin/env bash
# Образцы русских голосов Piper (MIT) для выбора голоса DJ Пульс. Голоса — rhasspy/piper-voices.
set -euo pipefail
cd "$(dirname "$0")"
curl -sSL -o piper.tgz https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_linux_x86_64.tar.gz
tar xzf piper.tgz
HF=https://huggingface.co/rhasspy/piper-voices/resolve/main/ru/ru_RU
mkdir -p out
for v in irina denis dmitri ruslan; do
  b=ru_RU-$v-medium
  curl -sSL -o $b.onnx "$HF/$v/medium/$b.onnx"
  curl -sSL -o $b.onnx.json "$HF/$v/medium/$b.onnx.json"
  curl -sSL -o out/$v-MODEL_CARD.txt "$HF/$v/medium/MODEL_CARD" || true
  for s in 1.0 0.9; do
    ./piper/piper --model $b.onnx --length_scale $s --sentence_silence 0.35 --output_file $v-$s.wav < text.txt
    n=$v; [ "$s" = 0.9 ] && n=$v-bystree
    ffmpeg -loglevel error -y -i $v-$s.wav -codec:a libmp3lame -q:a 3 out/$n.mp3
  done
  ls -la $b.onnx | awk '{print $5}' > out/$v-size.txt
done
ls -la out
