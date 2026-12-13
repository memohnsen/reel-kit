#!/usr/bin/env bash
# Mux royalty-free track onto the silent T3 cut. Usage: mux.sh <silent.mp4> <out.mp4>
set -euo pipefail
IN="$1"; OUT="$2"
TRACK=/workspace/fframes-reels/_audio/royalty-free/mixkit-158-happy-times.mp3
DUR=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$IN")
FO=$(python3 -c "print(max(0.0, $DUR-0.8))")
GAIN=0
af() { echo "volume=${GAIN}dB,alimiter=limit=-1.5dB:level=false,afade=t=in:d=0.08,afade=t=out:st=${FO}:d=0.8:curve=cub"; }
for i in 1 2 3; do
  ffmpeg -v error -y -t "$DUR" -i "$TRACK" -af "$(af)" -ar 48000 -ac 2 /tmp/awr.wav
  L=$(ffmpeg -v info -i /tmp/awr.wav -af loudnorm=print_format=json -f null - 2>&1 | grep '"input_i"' | sed 's/[^-0-9.]//g')
  GAIN=$(python3 -c "print(round($GAIN + (-14.0 - ($L)), 2))")
  echo "pass $i: measured $L LUFS -> gain $GAIN dB"
done
ffmpeg -v error -y -t "$DUR" -i "$TRACK" -af "$(af)" -ar 48000 -ac 2 /tmp/awr.wav
ffmpeg -v error -y -i "$IN" -i /tmp/awr.wav -map 0:v:0 -map 1:a:0 -c:v copy -c:a aac -b:a 192k -ar 48000 -shortest -movflags +faststart "$OUT"
ffmpeg -v info -i "$OUT" -af ebur128=peak=true -f null - 2>&1 | grep -E "I:|Peak:" | tail -2
