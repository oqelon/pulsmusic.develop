# Образцы голосов: каждая строка text.txt отдельно, между строками пауза.
import sys, wave
from piper import PiperVoice, SynthesisConfig
model, scale, out = sys.argv[1], float(sys.argv[2]), sys.argv[3]
voice = PiperVoice.load(model)
rate = voice.config.sample_rate
pcm = b''
for line in open('text.txt', encoding='utf-8'):
    line = line.strip()
    if not line:
        continue
    for ch in voice.synthesize(line, syn_config=SynthesisConfig(length_scale=scale)):
        pcm += ch.audio_int16_bytes
    pcm += b'\0\0' * int(rate * 0.45)
with wave.open(out, 'wb') as w:
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(rate); w.writeframes(pcm)
print(out, rate, len(pcm) / 2 / rate, 's')
