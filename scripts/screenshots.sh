#!/bin/bash
# Takes the README screenshots from the real app: starts a throwaway
# PipeWire with made-up devices (scripts/pw-headless.sh), plays test sounds
# into it, runs tsunagi in tmux, presses keys, and turns each screen into a
# PNG with scripts/ansi2png.py.
#
#   scripts/screenshots.sh [OUT_DIR]     (default: docs/images)
#
# Needs: cargo, tmux, python3 with Pillow, the DejaVu Sans Mono font,
# pipewire, wireplumber, pipewire-pulse and pw-play.
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
out=$(realpath -m "${1:-$repo/docs/images}")
work=$(mktemp -d)
pw="$work/pw"
mkdir -p "$out"

cleanup() {
    tmux -L tsunagi-shots kill-server 2>/dev/null || true
    pkill -f "pw-play.*$work" 2>/dev/null || true
    "$repo/scripts/pw-headless.sh" stop "$pw" || true
    rm -rf "$work"
}
trap cleanup EXIT

cargo build --release --manifest-path "$repo/Cargo.toml"
python3 "$repo/scripts/demo-sounds.py" "$work" 120
"$repo/scripts/pw-headless.sh" start "$pw"
eval "$("$repo/scripts/pw-headless.sh" env "$pw")"

# Two apps playing, and someone talking into the USB mic.
pw-play --properties='{ application.name = "Firefox" media.name = "A video" }' "$work/video.wav" &
pw-play --properties='{ application.name = "mpv" media.name = "music.wav" }' "$work/music.wav" &
pw-play --target usb_mic_feed "$work/talk.wav" &
sleep 1

cp "$repo/docs/demo/setup.toml" "$work/setup.toml"
t() { tmux -L tsunagi-shots "$@"; }
keys() {
    for k in "$@"; do
        t send-keys -t shots "$k"
        sleep 0.3
    done
}
shot() {
    sleep 1.5
    t capture-pane -t shots -p -e > "$work/$1.ans"
    python3 "$repo/scripts/ansi2png.py" "$work/$1.ans" "$out/$1.png"
    if [[ -n ${KEEP_ANS:-} ]]; then cp "$work/$1.ans" "$KEEP_ANS/"; fi
    echo "saved $out/$1.png"
}

t -f /dev/null new-session -d -s shots -x 116 -y 29 \
    "$repo/target/release/tsunagi --config $work/setup.toml; sleep 30"
sleep 2
shot main
keys Tab Enter
shot opened
keys Escape Right Enter
shot channels
keys Escape Escape i
shot details
keys i Tab Tab Tab Down
shot mic-mix
# The fake voice is played by pw-play, which would show up in the list as
# an app, so stop it. And start one more app, so the list has one.
pkill -f "pw-play --target usb_mic_feed" || true
pw-play --properties='{ application.name = "VLC media player" media.name = "A video" }' "$work/video.wav" &
keys Up Tab a
shot add-source
keys Escape
t resize-window -t shots -x 80 -y 24
shot narrow
keys q Enter
sleep 1

# The record box, from a fresh start: Listen on, down to Record, ⏎.
t kill-session -t shots
t -f /dev/null new-session -d -s shots -x 116 -y 29 \
    "$repo/target/release/tsunagi --config $work/setup.toml; sleep 30"
sleep 2
keys Tab Tab Tab Down Down Enter
shot record
keys Escape q Enter
