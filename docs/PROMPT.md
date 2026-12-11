# Build Tsunagi patchbay

You're building Tsunagi patchbay for David: an audio patch bay for the terminal on Linux. It uses PipeWire for routing and copies the rigid column layout of Rogue Amoeba's Loopback instead of qpwgraph's freeform graph. Linux only. License GPL-3.0-or-later.

The repo is github.com/davidleemartins/tsunagi (empty to start). The work happens in two places:

- **The cloud machine** (Ubuntu 24.04, PipeWire 1.0.5, WirePlumber 0.4.17, no sound card) builds and tests everything it can against a headless PipeWire, then hands off.
- **David's laptop** (Kubuntu 26.04) picks it up with Claude Code: `git pull`, then carry on from `CLAUDE.md`. WirePlumber 0.5.13 (checked by David, Dec 11).

Read `CLAUDE.md` first if it exists. It says where the work stands.

## Reference files

These are in `docs/` in the repo. In the cloud, copy them in from `/mnt/project-files/patchbay-tui/` (mockup.html, spike-results.md, research-notes.md, and this file as PROMPT.md) as the first commit, and copy the spike program into `spike/` for reference:

- `docs/mockup.html`: the HTML mockup of every screen. Open it and match it. It's the spec for layout, wording and keys.
- `docs/spike-results.md`: results from a throwaway test program run on Ubuntu 24.04, PipeWire 1.0.5, WirePlumber 0.4.17 with no sound card. Read it before writing any PipeWire code. Each finding is marked Tested, Docs or Guess.
- `docs/research-notes.md`: notes on qpwgraph, wiremix, Loopback's layout and PipeWire virtual devices, with sources.

## The rules (David's decisions, don't change them without asking)

- **Restore on launch.** Opening the app reads its own save file and makes the mixes and links again.
- **Nothing changes after quit.** Closing removes everything it made. Nothing is created with `object.linger`, so PipeWire also cleans up after a crash or `kill -9`.
- **No background process.** No daemon, tray, systemd unit or autostart.
- **No PipeWire or WirePlumber config.** No drop-in files, no linger, no edits to anything under `~/.config/pipewire` or `~/.config/wireplumber`.
- **Never set a default device, and never set an app's output target.** The one exception: Reset moves a default that points at a `tsunagi.*` mix back to a real device (see below).
- **Its only file** is `~/.config/tsunagi/setup.toml`, saved as you go.
- **Simple on top, full power underneath.** The main screen shows whole apps sent to stereo channel pairs. The details key shows every port, the wires and PipeWire's names.
- **Channels come in pairs** like Loopback, shown as `1 2`, then `3 4`, added and removed two at a time.
- **A full reset.** Capital R in the app, with Cancel picked by default and only `y` going ahead, plus `tsunagi --reset` from a terminal in case the app won't open.
- **Plain words** on screen: "Mixes", "Apps sent here" (Loopback's Pass-Thru), "Listen on" (monitors). No PipeWire names on the main screen.
- **Text in the repo** (README, release notes, help text) should sound like David wrote it: plain, human, no marketing tone.

## Tech choices

- Rust, ratatui and the `pipewire` crate (0.10).
- Run PipeWire's main loop on its own thread and talk to the UI over channels. wiremix's `src/wirehose/` (github.com/tsowell/wiremix, MIT OR Apache-2.0) does exactly this and can be reused if its license notices are kept. It doesn't track ports or make links or nodes, so you'll add those.
- Don't copy eqtui's code. It's GPL-2.0-only, which can't go into GPL-3 code.
- qpwgraph is GPL-2.0-or-later, so its code can be used if needed, but the app doesn't need its file format beyond an optional one-time import later.
- Command name: `tsunagi`. PipeWire node names start with `tsunagi.` (for example `tsunagi.stream_mix`).

## How things map to PipeWire

- **Mix:** a `support.null-audio-sink` node made through the `adapter` factory, `media.class = Audio/Sink`, named `tsunagi.NAME`, no `object.linger`.
- **Mix that apps see as a mic:** made the same way with `media.class = Audio/Source/Virtual`. The test program confirmed it records mic plus Firefox through both the PipeWire and PulseAudio APIs on 0.4.17.
- **Sending an app to a pair:** two links, left port to the pair's first channel and right to the second. Match channels by name (FL to FL). Send mono to both sides only when the port really is MONO. One output port can feed several inputs, so an app on `1 2` and `3 4` has four links.
- **Matching apps:** by `application.name` or `node.name`. Firefox makes a new stream for each thing it plays, all named "Firefox", so watch for new ports and link each new stream as it appears. Show the name you matched on, so a wrong match is easy to spot.
- **Per-source volume:** a small loopback between the source and the mix, created inside Tsunagi's own process. It added no delay in testing.
- **Level meters:** one passive capture stream per mix that's on, reading peak level, only while the app is open.
- **Mix on or off:** off removes the mix's node, links and loopbacks. The save file keeps its sources and pairs with `on = false`, so it stays off next launch.
- **Listen on:** links from the mix's channels to a real output.
- **Apps sent here:** apps the user pointed at the mix in their own sound settings. Tsunagi makes no links for these.
- **Mute in my speakers** (optional per source): removes WirePlumber's link from that app to the speakers. It's the one change to something Tsunagi didn't make, so put it back on quit. What happens to it after a crash is untested.

## WirePlumber memory (from the test program)

The audio graph cleans itself up, but WirePlumber keeps some memory by node name:

1. **Volumes.** WirePlumber saves each `tsunagi.*` mix's volume in `~/.local/state/wireplumber/restore-stream` and puts it back next time. `state.restore-props=false` didn't stop that on 0.4.17. The 0.5 docs say it works for streams, but whether it covers a mix is untested. Either way, Tsunagi must set every mix and loopback volume itself, from its save file, right after creating them. In testing, Tsunagi's value stuck 3 out of 3 times.
2. **Default output.** If the user picks a Tsunagi mix as their default output, WirePlumber makes it the default again the next time Tsunagi starts. Reset must check `default.configured.audio.sink` and `default.configured.audio.source` in the "default" metadata, and if either names a `tsunagi.*` node, set it back to a real device.

Don't edit WirePlumber's state files.

## Stages

### Where each stage runs

- **Cloud:** stages 2, 3 and 5 in full, and the parts of stage 4 that a headless PipeWire can test (mic-type mix, loopback volume, meters). Test with fake devices (null sinks and sources) and `pw-play`/`pw-record`, the way `docs/spike-results.md` did.
- **David's laptop:** stage 1, real sound, a real mic, Google Meet, and anything the cloud couldn't test.

### Stage 1 (laptop): check this machine's WirePlumber

Run `dpkg -s wireplumber | grep Version` (`wpctl --version` doesn't exist). Then check with the app (or the spike program in `spike/`):

1. Tsunagi starts first, then Firefox starts playing. Does Firefox still get its normal route to the headphones? If it doesn't, link only after WirePlumber has linked the stream (the spike's `--wait-for-route`).
2. A mix and its links disappear on quit and on `kill -9` (compare `pw-dump` before and after).
3. Does `state.restore-props=false` stop volume restore for a mix on this version?
4. Does a mic-type mix show up in `pactl list sources`, and in Firefox's and Chrome's mic pickers?

Write the answers to `docs/laptop-checks.md`, marked Tested or Guess. Stop and report to David if anything breaks a rule above.

### Stage 2: the engine, no screen

- PipeWire thread: track nodes, ports, links and the "default" metadata.
- Create and remove mixes (output and mic types), links and loopbacks.
- Load and save `setup.toml` (mixes, on/off, channel pairs, sources and which pairs they go to, volumes, mute, listen on). Save as you go. Write the file atomically.
- On launch, make the mixes that are on, set their volumes, then link sources as their ports appear.
- `tsunagi --reset` and the same reset code for R.
- A small debug CLI is fine for testing this stage (for example `tsunagi --dump`).
- Tests: unit tests for the setup file and the matching rules. Real-graph tests on this machine for create, link, quit, kill -9 and reset.

### Stage 3: the main screen

Build it to match `docs/mockup.html`:

- Left: the mix list, with `●` on, `○` off, a level meter, and `▸` for the mix shown on the right.
- Right: three columns for the selected mix: sources (apps and devices), channel pairs, and Listen on.
- Each source shows where it goes, for example `Firefox → 1 2 · 3 4`.
- Keys from the mockup's help screen: arrows to move, tab for the next column, 1-9 turn a pair on or off for the source under the cursor, x take it off, Enter open or close an app's row (left and right sides), a add a source, c add a channel pair, n new mix, d delete a mix, o source on or off, space mix on or off (only in the mix list), m mute, - + volume, i details, ? all keys, q close, R reset.
- New mix offers the ready setups "Apps for a stream", "Mic plus music for calls" and "Empty".
- Close screen: say in plain words what goes away, for example "Closing removes your 3 mixes and their wires. They'll be back next time you open this."
- Below about 110 columns, the mix list folds into tabs across the top.
- Details (i): every port, the wires drawn as lines, PipeWire names. Each wire takes the colour of the channel it goes to, and joints where colours meet are grey.

### Stage 4: the extras

- Mic for calls: the "Mic plus music for calls" setup, the Meet example from the mockup (mic and Firefox into a mic-type mix, Firefox turned down, nothing set to Listen on).
- Per-source volume and mute through loopbacks.
- Level meters.
- Test with Google Meet in a real browser: does Meet list the mix as a mic, does it hear both the mic and Firefox, and does its noise suppression cut the browser audio? Write down what you find.

### Stage 5: releases

- README in David's voice: what it does, install, uninstall, the "nothing changes after quit" promise worded as "nothing in your audio setup changes", plus the note about WirePlumber's volume memory.
- Install: `cargo install --git <repo URL>` (needs Rust, PipeWire dev files and clang), or a prebuilt binary from GitHub Releases. Uninstall: `cargo uninstall tsunagi` or delete the binary, then `rm -r ~/.config/tsunagi`. No AUR package.
- A GitHub Actions workflow that builds a Linux x86_64 binary when a version tag is pushed and attaches it to the release, with release notes in David's voice.

## How to work

- Commit as you go with clear messages and push to `main`. On the laptop, ask David before anything that touches his system outside this repo, other than running the app itself.
- Pushing tags may be refused from the cloud. If so, leave releases to David on github.com and write the steps in `CLAUDE.md`.
- Before saying something works, run it and check. Say plainly what you tested and what you didn't.
- Never state a guess as fact. If something is unconfirmed, say so in the same sentence.
- When a stage is done, give David a short summary: what works, what you tested and how, what's still unknown, and what he should try by hand.

## Handoff (`CLAUDE.md`)

Keep `CLAUDE.md` at the repo root up to date, and update it before the cloud session stops. Claude Code reads it automatically on the laptop. It should say:

- Where the work stands, stage by stage.
- What was tested, where (cloud or laptop) and how, and what wasn't.
- What to check first on the laptop, starting with stage 1.
- How to build, run and test (packages needed on Kubuntu: PipeWire dev files, clang, pkg-config).
- These rules and the WirePlumber memory notes in short, with a pointer to this prompt in `docs/PROMPT.md`.

