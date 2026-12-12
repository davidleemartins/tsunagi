# Tsunagi patchbay

**繋ぎ** (tsunagi): Japanese for "connection", something that joins one thing to another.

A small audio patch bay for the terminal, on Linux with PipeWire. You make mixes, pick
which apps and devices go into each one, and choose where you hear them. It's laid out in
columns, the way Loopback on the Mac does it: sources on the left, channels in the middle,
outputs on the right.

![The main screen](docs/images/main.png)

## Why I made it

I wanted something like Loopback on Linux that I could keep open in a terminal. qpwgraph can
already wire all of this up, but I wanted to work in mixes instead of ports: "Firefox and my
mic go into this mix, and I hear it on my headphones."

## What it does

- **Mixes:** each mix shows up as a normal output or as a mic, your pick, and any app can
  pick it. You can switch it later in the details (`i`, then `s`).
- **Sources:** add apps that are playing, mics, other devices or other mixes. Each one has
  its own volume, mute and on/off.
- **Channels in pairs:** send a source to `1 2`, `3 4` and so on. Press `→` on its name to
  get to its channels, then `⏎` to tick the pairs it goes to. You can also send left and
  right to different places.
- **Listen on:** hear a mix on your headphones or speakers, at its own volume.
- **Mic mixes:** build a mic for calls out of your real mic plus some music.
- **Recording:** record a mix to WAV files, one file per pair, from the Record row under
  Listen on.
- **Meters** on everything, so you can see what's actually playing.

Press `i` for details: the wires as a picture, and the PipeWire names for everything.

![Picking the channels for Firefox](docs/images/channels.png)

![Details, with the wires drawn out](docs/images/details.png)

![A mic mix for calls](docs/images/mic-mix.png)

![Adding a source](docs/images/add-source.png)

It also fits in a small terminal:

![The same screen at 80 by 24](docs/images/narrow.png)

These screenshots are from the real app, running on a test PipeWire with made-up devices.
`scripts/screenshots.sh` takes them again.

## Recording

Every mix has a Record row under Listen on. Press `r` to start, and `r` again to stop. Press
`⏎` on the row first if you want to see what you'll get.

![The record box](docs/images/record.png)

- **One file per pair:** put each voice or app on its own pair (your mic on `1 2`, the
  caller on `3 4`, music on `5 6`) and each one ends up in its own file, named after what's
  in it. Handy for a podcast.
- **Mono where it makes sense:** a mono mic gets a mono file. You can turn that off.
- **A mixed file too,** if you tick it.
- **WAV,** 24-bit unless you pick 16-bit or 32-bit float. Files go in `~/Music/Tsunagi`
  unless you pick another folder. Both are under `?`.
- It tells you if something hits the top and gets too loud, and if a file would come out
  silent, but it never stops you from recording.
- If Tsunagi gets killed in the middle, the files are still good up to the last couple of
  seconds.

While it records, anything that would remake the mix (adding a pair, separate tracks,
switching to a mic) waits until you stop.

## Separate tracks in a recording app

A mix with more than one pair can also go into a recording app as separate tracks. Open the
details (`i`) and press `t` to turn on separate tracks for that mix. An app that records 4, 6
or 8 channels then gets `1 2` on tracks 1 and 2, `3 4` on tracks 3 and 4, and so on. A 5th
pair doesn't come through this way.

It's off by default, because with it on, anything that only takes stereo (a call, say) hears
all the pairs mixed together. With it off, calls only hear `1 2`.

## Nothing sticks around

This was the main thing I wanted.

- Your mixes only exist while Tsunagi is open. Close it and they're gone, and your sound is
  back to how it was.
- Open it again and it puts your mixes back from its own save file.
- It doesn't run in the background, doesn't start with your computer and doesn't add any
  PipeWire or WirePlumber config.
- It never changes your default output or mic, or where an app plays to.
- The only settings file it writes is `~/.config/tsunagi/setup.toml`. It saves as you go.
  The only other files are recordings, and only when you ask for one.

One thing to know: WirePlumber may remember the volume of a mix by its name, so a mix can
come back at the volume you last left it at in your sound settings. Tsunagi sets its own
volumes when it starts, so its settings win.

## Starting over

Press `R` in the app, or run:

```
tsunagi --reset
```

That removes every mix and the save file. If your default output or mic was set to one of
the mixes, it gets moved back to a real device.

## Install

The easiest way is the ready-made Linux binary from the
[v0.1.6 release](https://github.com/davidleemartins/tsunagi/releases/tag/v0.1.6). It's an
early pre-release. Download `tsunagi-v0.1.6-linux-x86_64.tar.gz`, unpack it and run
`./tsunagi`. You need PipeWire running, and since it's built on Ubuntu 24.04 it may not run
on anything older.

Or build it yourself. On Kubuntu or Ubuntu:

```
sudo apt install libpipewire-0.3-dev libspa-0.2-dev clang pkg-config
cargo install --git https://github.com/davidleemartins/tsunagi
```

You'll need Rust from [rustup](https://rustup.rs). Then run `tsunagi`.

To build from a copy of the repo instead:

```
cargo build --release
./target/release/tsunagi
```

To remove it, close it, delete the `tsunagi` binary (or run `cargo uninstall tsunagi` if you
built it with cargo), then:

```
rm -r ~/.config/tsunagi
```

## Keys

| Key | What it does |
| --- | --- |
| `↑` `↓` | move |
| `tab` `←` `→` | change column |
| `→` then `⏎` | on a source or output's name: pick its channels from a list |
| `⏎` | open a source or output: volume, balance, and left and right on their own |
| `⏎` on a pair | list what goes into it and what hears it, and tick them |
| `1`–`9`, `0` | channels, as a shortcut: `3` sends to the pair `3 4` (or just channel 3 when a side is opened) |
| `-` `+` | volume, 5% at a time |
| shift `-` `+` | volume, 1% at a time |
| `←` `→` | move the volume or balance slider, on its line (shift for 1%) |
| `b` | balance back to the middle |
| `m` | mute |
| `o` | on or off |
| `space` | turn the whole mix on or off |
| `a` | add a source, or an output in the listen column |
| `c` | add a pair of channels |
| `x` | take it off |
| `n` `e` `d` | new mix, rename, delete |
| `s` | in the details, switch a mix between an output and a mic |
| `i` | details |
| `t` | separate tracks on or off, for recording each pair on its own |
| `r` | start recording the mix, or stop |
| `R` | reset everything |
| `?` | all the keys, and settings: the highlight, and where and how recordings are saved |
| `q` | quit |

The bottom line shows the keys for the row you're on. In the close, delete, reset and switch
boxes, `←` `→` or `tab` pick a button and `⏎` presses it; `y` and `esc` still work.

## Other options

```
tsunagi --help
```

`--dump` prints what Tsunagi has made right now, and `--headless` runs your saved mixes
without the screen.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
