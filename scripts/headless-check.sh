#!/bin/bash
# Checks Tsunagi against a throwaway PipeWire, with no screen and no sound
# card. Used by CI, and handy on any Linux machine with PipeWire installed:
#
#   scripts/headless-check.sh [path/to/tsunagi]
#
# It never touches your real PipeWire (see scripts/pw-headless.sh).
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
bin=${1:-$repo/target/release/tsunagi}
work=$(mktemp -d)
fail=0

cleanup() {
    pkill -f "pw-play.*$work" 2>/dev/null || true
    "$repo/scripts/pw-headless.sh" stop "$work/pw" || true
    rm -rf "$work"
}
trap cleanup EXIT

ok() { echo "ok: $1"; }
bad() { echo "FAILED: $1"; fail=1; }

"$repo/scripts/pw-headless.sh" start "$work/pw"
eval "$("$repo/scripts/pw-headless.sh" env "$work/pw")"
python3 "$repo/scripts/demo-sounds.py" "$work" 40 > /dev/null
cp "$repo/docs/demo/setup.toml" "$work/setup.toml"
pw-play --properties='{ application.name = "Firefox" media.name = "A video" }' "$work/video.wav" &
sleep 1

count_nodes() {
    pw-dump | grep -c '"node.name": "tsunagi\.' || true
}

# 1. Run the saved setup and look at what it made.
"$bin" --headless --config "$work/setup.toml" --for 6 > "$work/run.log" 2>&1 &
run=$!
sleep 3
"$bin" --dump > "$work/dump.txt"
grep -q 'tsunagi.stream_mix (Audio/Sink, 4 inputs)' "$work/dump.txt" && ok "output mix made" || bad "output mix made"
grep -q 'tsunagi.call_mic (Audio/Source/Virtual' "$work/dump.txt" && ok "mic mix made" || bad "mic mix made"
grep -q 'pw-play:output_FL -> tsunagi.stream_mix.src1.in:input_FL' "$work/dump.txt" && ok "Firefox wired in" || bad "Firefox wired in"
grep -q 'tsunagi.stream_mix.src2.out:output_FL -> tsunagi.stream_mix:playback_AUX2' "$work/dump.txt" && ok "USB Mic on 3 4" || bad "USB Mic on 3 4"
grep -q 'tsunagi.stream_mix.listen1.out:output_FL -> headphones:playback_FL' "$work/dump.txt" && ok "heard on Headphones" || bad "heard on Headphones"
grep -q 'speakers' "$work/dump.txt" && bad "Speakers is off but wired" || ok "Speakers off, not wired"
grep -q 'late_night' "$work/dump.txt" && bad "Late Night is off but made" || ok "Late Night off, not made"
wait $run || bad "headless run exited with an error"
level=$(awk '/^loudest/ { f = 1 } f && $1 == "tsunagi.stream_mix.meter" { print $2 }' "$work/run.log")
awk -v l="${level:-0}" 'BEGIN { exit !(l > 0.01) }' && ok "meter moves ($level)" || bad "meter moves (${level:-none})"
sleep 1
[[ $(count_nodes) == 0 ]] && ok "nothing left after it stops" || bad "nodes left after it stops"

# 2. Killed outright, PipeWire should still clean up after it.
"$bin" --headless --config "$work/setup.toml" > /dev/null 2>&1 &
run=$!
sleep 3
[[ $(count_nodes) -gt 0 ]] || bad "second run made nothing"
kill -9 $run
wait $run 2> /dev/null || true
sleep 1
[[ $(count_nodes) == 0 ]] && ok "nothing left after kill -9" || bad "nodes left after kill -9"

# 3. Taking a source off leaves the others where they are. The demo file
# has no ids, like a file from before ids, so this also checks that loading
# gives them the same ones each time.
"$bin" --headless --config "$work/setup.toml" > /dev/null 2>&1 &
run=$!
sleep 3
node_id() {
    pw-dump | python3 -c 'import json, sys
for o in json.load(sys.stdin):
    if o["type"].endswith("Node") and o["info"]["props"].get("node.name") == sys.argv[1]:
        print(o["id"])' "$1"
}
before=$(node_id tsunagi.stream_mix.src2.out)
python3 - "$work/setup.toml" <<'PY'
import sys
p = sys.argv[1]
t = open(p).read()
firefox = '[[mix.source]]\nname = "Firefox"\nid = 1\nmatch = "Firefox"\nleft = [1]\nright = [2]\n\n'
assert firefox in t
open(p, "w").write(t.replace(firefox, "", 1))
PY
sleep 3
after=$(node_id tsunagi.stream_mix.src2.out)
gone=$(node_id tsunagi.stream_mix.src1.out)
[[ -n $before && $before == "$after" && -z $gone ]] \
    && ok "taking Firefox off leaves the USB Mic alone" \
    || bad "taking Firefox off moved the USB Mic (before $before, after $after, src1 $gone)"
kill $run
wait $run 2> /dev/null || true
cp "$repo/docs/demo/setup.toml" "$work/setup.toml"

# 4. The default output is left alone.
def=$(pw-metadata 0 default.audio.sink 2>/dev/null | grep -o '"name":"[^"]*"' | head -1)
[[ $def == '"name":"headphones"' ]] && ok "default output untouched" || bad "default output is now $def"

# 5. Recording: one file per pair and a mixed one, with sound in the right
# places, and nothing left behind after.
mkdir -p "$work/rec"
pw-play --target usb_mic_feed "$work/talk.wav" &
sleep 1
"$bin" --headless --config "$work/setup.toml" --for 5 --record "$work/rec" > "$work/rec.log" 2>&1 \
    && ok "recording ran" || bad "recording ran"
python3 - "$work/rec" <<'PY' && ok "recorded files look right" || bad "recorded files look right"
import glob, math, sys, wave
files = sorted(glob.glob(sys.argv[1] + "/*.wav"))
assert len(files) == 3, files
def rms(path):
    w = wave.open(path)
    assert w.getnchannels() == 2 and w.getsampwidth() == 3, path
    assert w.getnframes() > w.getframerate() * 3, path
    d = w.readframes(w.getnframes())
    s = [int.from_bytes(d[i:i + 3], "little", signed=True) / 8388608 for i in range(0, len(d), 3)]
    return math.sqrt(sum(v * v for v in s) / len(s))
levels = {f.rsplit("/", 1)[1]: rms(f) for f in files}
print(levels)
assert all(v > 0.01 for v in levels.values()), levels
PY
grep -q " 0 dropped" "$work/rec.log" && ok "no sound dropped" || bad "sound dropped while recording"
sleep 1
[[ $(count_nodes) == 0 ]] && ok "nothing left after recording" || bad "nodes left after recording"

if [[ $fail != 0 ]]; then
    echo "--- run log"; cat "$work/run.log"
    echo "--- dump"; cat "$work/dump.txt"
    echo "--- recording log"; cat "$work/rec.log" 2> /dev/null || true
    exit 1
fi
echo "all good"
