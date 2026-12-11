#!/bin/bash
# A throwaway PipeWire + WirePlumber with made-up devices, for testing
# Tsunagi without real sound hardware (in CI, a container, or a VM).
# It never touches your real PipeWire: everything lives in its own folder.
#
#   scripts/pw-headless.sh start DIR   start it, with its files in DIR
#   scripts/pw-headless.sh stop DIR    stop it
#   source <(scripts/pw-headless.sh env DIR)   point this shell at it
#
# Devices: "Headphones" (headphones) and "Speakers" (speakers), both
# outputs, and "USB Mic" (usb_mic), a mono mic. Whatever you play into
# usb_mic_feed comes out of the mic, to fake a voice:
#   pw-play --target usb_mic_feed talk.wav
set -euo pipefail

cmd=${1:-}
dir=${2:-}
if [[ -z $cmd || -z $dir ]]; then
    echo "usage: $0 start|stop|env DIR" >&2
    exit 2
fi
mkdir -p "$dir"
dir=$(cd "$dir" && pwd)

envs() {
    echo "export XDG_RUNTIME_DIR=$dir/run"
    echo "export XDG_CONFIG_HOME=$dir/config"
    echo "export XDG_STATE_HOME=$dir/state"
    echo "export DBUS_SESSION_BUS_ADDRESS=unix:path=$dir/run/bus"
    echo "export PIPEWIRE_RUNTIME_DIR=$dir/run"
}

case $cmd in
env)
    envs
    ;;
start)
    eval "$(envs)"
    mkdir -p "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME/pipewire/pipewire.conf.d" "$XDG_STATE_HOME"
    chmod 700 "$XDG_RUNTIME_DIR"
    cat > "$XDG_CONFIG_HOME/pipewire/pipewire.conf.d/devices.conf" <<'CONF'
context.objects = [
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = headphones node.description = "Headphones" media.class = Audio/Sink audio.position = [ FL FR ] priority.session = 2000 } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = speakers node.description = "Speakers" media.class = Audio/Sink audio.position = [ FL FR ] priority.session = 1000 } }
]
context.modules = [
  { name = libpipewire-module-loopback
    args = {
      node.description = "USB Mic"
      capture.props = { node.name = usb_mic_feed node.description = "USB Mic feed (test)" media.class = Audio/Sink audio.position = [ MONO ] priority.session = 100 }
      playback.props = { node.name = usb_mic node.description = "USB Mic" media.class = Audio/Source audio.position = [ MONO ] priority.session = 2000 }
    }
  }
]
CONF
    # WirePlumber 0.4 wants logind's folders to exist, even in a container.
    if [[ -w /run ]]; then
        mkdir -p /run/systemd/seats /run/systemd/sessions /run/systemd/users
    fi
    dbus-daemon --session --fork --address="unix:path=$XDG_RUNTIME_DIR/bus" --print-pid=1 > "$dir/dbus.pid"
    pipewire > "$dir/pipewire.log" 2>&1 &
    echo $! > "$dir/pipewire.pid"
    sleep 1
    wireplumber > "$dir/wireplumber.log" 2>&1 &
    echo $! > "$dir/wireplumber.pid"
    pipewire-pulse > "$dir/pipewire-pulse.log" 2>&1 &
    echo $! > "$dir/pipewire-pulse.pid"
    # Wait until WirePlumber has picked a default output.
    for _ in $(seq 50); do
        if pw-metadata 0 2>/dev/null | grep -q default.audio.sink; then
            exit 0
        fi
        sleep 0.2
    done
    echo "PipeWire started, but no default output showed up. See $dir/*.log" >&2
    exit 1
    ;;
stop)
    for p in pipewire-pulse wireplumber pipewire dbus; do
        if [[ -f $dir/$p.pid ]]; then
            kill "$(cat "$dir/$p.pid")" 2>/dev/null || true
            rm -f "$dir/$p.pid"
        fi
    done
    ;;
*)
    echo "usage: $0 start|stop|env DIR" >&2
    exit 2
    ;;
esac
