#!/usr/bin/env bash
# Образцы русских голосов Piper для выбора голоса DJ Пульс. Голоса — rhasspy/piper-voices.
set -uo pipefail
cd "$(dirname "$0")"
pip install -q piper-tts
HF=https://huggingface.co/rhasspy/piper-voices/resolve/main/ru/ru_RU
mkdir -p out
for v in irina denis dmitri ruslan; do
  b=ru_RU-$v-medium
  curl -sSfL -o $b.onnx "$HF/$v/medium/$b.onnx" || { echo "нет $v"; continue; }
  curl -sSfL -o $b.onnx.json "$HF/$v/medium/$b.onnx.json"
  curl -sSfL -o out/$v-MODEL_CARD.txt "$HF/$v/medium/MODEL_CARD" || true
  stat -c %s $b.onnx > out/$v-size.txt
  for s in 1.0 0.88; do
    n=$v; [ "$s" = 0.88 ] && n=$v-bystree
    python3 synth.py $b.onnx $s out/$n.wav || echo "сбой $n"
  done
done
ls -la out
ls out/*.wav >/dev/null
