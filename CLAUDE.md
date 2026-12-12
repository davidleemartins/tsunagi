# Tsunagi patchbay: notes for Claude

A PipeWire audio patch bay for the terminal (Rust, ratatui, `pipewire` crate 0.10). The full
brief is `docs/PROMPT.md`. Read it before changing anything big. The look is
`docs/mockup.html`; the test program and what it found are in `spike/` and
`docs/spike-results.md`.

The repo owner is David. Refer to him only as "David". Keep personal details out of the repo
(no full name, email, hostname, username, home paths or hardware). Repo text (README,
release notes, descriptions) is written in his voice: plain, short, human.

## The rules (David's decisions, don't change them without asking)

- Restore on launch from Tsunagi's own save file.
- Nothing in the audio setup changes after quit: no `object.linger`, mixes and wires go away
  when the app closes (and on `kill -9`, because PipeWire drops a dead client's objects).
- No background process, daemon, tray, systemd unit or autostart.
- No PipeWire or WirePlumber config files or drop-ins.
- Never set the default device or an app's output target. The one exception: reset moves a
  default that points at a `tsunagi.*` node back to a real device.
- The only settings file is `~/.config/tsunagi/setup.toml`, saved half a second after the
  last change and on close, written atomically. Recordings are the user's own files, written
  only when they press record.
- Simple main screen; the details view (`i`) holds the rest.
- Channels in pairs (`1 2`, `3 4`).
- Full reset: `R` in the app (Cancel is the default, only `y` goes ahead) and
  `tsunagi --reset`.
- Plain words everywhere. Command `tsunagi`, PipeWire names `tsunagi.<mix>`.
- License GPL-3.0-or-later (David added `LICENSE`; keep it). Don't copy eqtui (GPL-2.0-only).
  wiremix (MIT/Apache) may be reused with its notices.

## WirePlumber memory, in short

- WirePlumber 0.4.17 saves each `tsunagi.*` mix's volume by name and puts it back, even with
  `state.restore-props=false`. Tsunagi sets every volume itself right after making a node,
  so its own values win (tested on 0.4.17). Not checked on 0.5.
- If the user picks a mix as their default output, WirePlumber remembers that. Reset checks
  `default.configured.audio.sink` / `.source` and moves a `tsunagi.*` one back.

## Where the work stands

All of this was built and tested in the cloud on Ubuntu 24.04, PipeWire 1.0.5 and
WirePlumber 0.4.17, with made-up devices. Nothing has run on real sound hardware yet.

- **Stage 1 (laptop checks):** not done. It can only run on David's laptop.
- **Stage 2 (engine):** done. `src/setup.rs` (save file, matching), `src/graph.rs` (what's
  in PipeWire, link planning), `src/changes.rs` (what to make, drop and
  set, worked out without PipeWire, with tests), `src/engine.rs` (PipeWire thread that
  carries those changes out, meters, reset).
- **Stage 3 (screen):** done. `src/ui/mod.rs` (state and keys), `src/ui/draw/` (layout,
  details view, dialogs), `src/ui/canvas.rs` (character grid, wire crossings).
- **Stage 4 (extras):** mic mixes, per-source volume and mute (loopbacks) and meters are done
  and tested headless. Google Meet and real mics are not tested.
- **Stage 5 (releases):** README, `RELEASE_NOTES.md`, `.github/workflows/ci.yml` and
  `release.yml` are in. v0.1.0 to v0.1.6 are out as pre-releases.
- **Separate tracks (David picked a switch per mix):** `separate_tracks` on a mix, off by
  default, `t` in the details view, saved only when on. Off: pairs past `1 2` are named
  `AUX2`, `AUX3`…, so stereo apps (calls) hear only `1 2`, and a recorder only gets 3 4 and up
  if it asks for AUX by name (`pw-record --channel-map AUX0,AUX1,AUX2,AUX3`). On: names follow
  quad / 5.1 / 7.1 (`FL FR RL RR FC LFE SL SR`, then AUX), so 4, 6 and 8 channel recorders
  get every pair, and stereo apps hear all pairs mixed down. Turning it on or off remakes
  the mix node (like adding a pair does). Tested on the test PipeWire: `arecord -D
  pipewire:NODE=tsunagi.<mix>` (ALSA, the way Audacity records on Linux) at 4, 6 and 8
  channels put each pair on its own tracks in order. `pw-record` without a map works too,
  but at 6 and 8 channels its file is in WAV order, so pairs 2 and 3 swap places.
  `ffmpeg -f pulse` and `parec` pick their own 4 channel layouts and don't get clean
  pairs either way.

- **Screen batch (David's 13 changes, Dec 12):** two-button dialogs (←→/tab, ⏎, y, esc),
  footer keys per row, `1-9 channel (3 = pair 3 4)`, "not heard" on a pair nobody hears
  (pairs past `1 2` with separate tracks off), `c` names its key, `⏎` on a pair opens a
  tick list (`Dialog::Pair`), names get the spare room, "Separate tracks: on/off",
  mic-to-speakers warning (`App::feedback_warning`, `Node::output_kind`), opened rows
  show a volume line (`Row::Level`) and a balance line (`Row::Balance`), shift `-` `+`
  is 1% (`_` and `+`; `-` and `=` stay 5%). Balance is `balance` on sources and listen
  rows (-100..100, saved only when not 0); the engine sets left and right channel
  volumes on the loopback's `.out` node (`graph::side_volumes`). Checked on the test
  PipeWire: USB Mic at 85% and -40 gave `[0.614, 0.368]`, Headphones at 70% and 100 gave
  `[0.0, 0.343]`.

- **Maintenance batch (Dec 12, David said "Do all 7"):** version in the title
  (`draw::TITLE`, from `CARGO_PKG_VERSION`). Sources and outputs have an `id` in the save
  file (`Mix::add_source` / `add_listen` give max+1; `fill_ids` fixes missing or duplicate
  ones; old files get ids saved when the screen opens), and loopback and meter names use
  it (`tsunagi.<mix>.src<id>`, `.listen<id>`), so taking one off leaves the rest alone.
  Volume, mute, on, balance and channels live in `setup::Strip`, flattened into Source and
  Listen, so the file looks the same. Saving waits 500 ms after the last change
  (`App::save_at`, `save_if_due`, `save_now` on close; reset drops a waiting save). The
  main loop draws only after a key, resize, PipeWire news, a save or meters that moved.

- **New mix, channel picking and volume slider (Dec 12, v0.1.5):** New mix asks output or
  mic and "your devices" or empty (`Dialog::NewMix`, `App::new_mix(name, mic, devices)`,
  `your_device`); no presets any more. One heading, GOES INTO IT; the title shows
  `· output` / `· mic`. `s` in the details switches kind (`Dialog::SwitchKind`, names apps
  using it via `mix_users`); the engine remakes the node because the kind is part of
  `MixShape`. `→` on a source name, or on an output's hears line, puts the cursor on its
  channels (`App::chan`, `on_chan`); `⏎` there opens `Dialog::Route` (pairs, add a pair,
  left and right on their own; esc puts the old channels back, an added pair stays). The
  opened row's volume line is a slider (`level_line`), lined up with balance; `←` `→` 5%,
  shift 1%. Tried in tmux against the test PipeWire: wiring and save file follow the list,
  esc restores, a mic mix with your devices gets the default mic, `s` turns
  `Audio/Source/Virtual` into `Audio/Sink`, 80×24 works, nothing left after quit.

- **Recording, settings, cursor and 80×24 fixes (Dec 12, v0.1.6):**
  - `src/record.rs`: a capture stream `tsunagi.<mix>.rec` (F32, one channel per mix channel,
    AUX positions, not passive so it runs a mic mix too) linked from the mix's monitor ports.
    The real-time callback only copies into a preallocated lock-free ring (`Ring`, single
    producer and consumer). A writer thread converts to 16/24-bit or float, one `Out` per
    file (pair, mono average, or `Take::Mixed`: odd channels left, even right) through 128 KB
    `BufWriter`s, rewrites the WAV header every 2 s (`write_all_at`), starts a new part
    before 4 GB, and sends `News` (progress every 500 ms, `TooLoud` at most every 10 s per
    pair, `Done`, `Failed`).
  - Engine: `Cmd::Record`/`Cmd::StopRecord`, `Event::Recording`/`Event::Rec`; quit waits for
    the writer. `changes::plan` links the recorder when `Have.recording` names the mix.
  - Screen: `Row::Record` under Listen on, `src/ui/rec.rs` (`view` builds the record box:
    files, warnings, free space), `Dialog::Record`, `Dialog::StopRec`, ● REC in the title,
    "too loud" on the pair box. `r` starts with the last choices, `⏎` on the row opens the
    box. While recording, anything that remakes the mix says "Stop recording first".
  - `Settings` in the save file (only when not default): `highlight` (Outline, Marks, Both
    by default, None), `record_folder` (`~/Music/Tsunagi`), `record_format` (24-bit). Shown
    at the top of `?` "Keys & settings".
  - Canvas: `sel()` records a spot; `highlight()` draws the ring and marks only on free
    cells after everything else, so they never cover text.
  - `--headless --record FOLDER` records the first mix that's on (used by the headless
    check).
  - Measured on the test PipeWire (2 pairs, 2 files): the app went from about 1.4% to 1.7%
    of one core and 18.5 MB to 21.7 MB while recording. 0 dropped. `kill -9` mid-recording
    left files readable up to the last header write.

### Tested in the cloud, and how

- `cargo test`: unit tests for the setup file, matching, link planning, the engine's
  changes (`src/changes.rs`), keys (`src/ui/tests.rs`), the screen drawing at wide,
  narrow and tiny sizes (`src/ui/draw/tests.rs`) and the recorder (`src/record.rs`). 80
  tests.
- `scripts/headless-check.sh` (also runs in CI): starts a throwaway PipeWire with
  `scripts/pw-headless.sh`, plays a fake Firefox, runs `tsunagi --headless` with
  `docs/demo/setup.toml`, and checks: both mixes made, Firefox and the USB Mic wired to the
  right channels, the listen output wired to Headphones, mixes and outputs that are off are
  left out, the meter moves, nothing is left after a normal stop or after `kill -9`, taking
  Firefox off the file leaves the USB Mic's loopback alone, the default output is
  untouched, and a 5 second recording gives three files with sound in each, nothing
  dropped and nothing left after.
- By hand, the real app in tmux against the test PipeWire: number keys and per-side
  routing (saved and wired), volume, mute, on/off, details view, new mix from each ready
  setup, add source dialog, delete, rename, mix on/off, close dialog (0 nodes left), the mic
  mix warning when an app also records, reset (`R` and `--reset`, file deleted, a default
  pointing at a mix moved back), the 80×24 layout, and closing the terminal window (the app
  exits and cleans up). After the Dec 12 batch: version in the title, an id-less file gets
  ids on open, a volume change reaches the loopback and is saved about half a second later,
  and `q` `y` right after a change still saves it.
- Earlier engine checks: exact meter levels, volumes, a mic mix recorded with `pw-record`,
  SIGINT cleanup, the save file reloaded while running, WirePlumber volume memory,
  `--wait-for-route`.

### Not tested (check these on the laptop)

1. Stage 1 in `docs/PROMPT.md`, on David's WirePlumber 0.5.13. Write the answers to
   `docs/laptop-checks.md`, marked Tested or Guess:
   - Tsunagi open first, then Firefox starts: does Firefox still get its normal route, and
     does it also land in the mix? If its normal route breaks, try `tsunagi
     --wait-for-route`.
   - Mixes and wires gone on quit and on `kill -9` (`pw-dump | grep tsunagi` before and
     after).
   - Does `state.restore-props=false` stop volume restore for a mix on 0.5?
   - Does a mic mix show up in `pactl list sources`, and in Firefox's and Chrome's mic lists?
2. `node.autoconnect=false` on the loopback nodes under WirePlumber 0.5 (guess: works, as on
   0.4).
3. Real sound: does audio actually come out of the headphones through a mix, with no
   crackle? Is the CPU use reasonable with several mixes and meters?
4. Google Meet with a mic mix: is the mix listed as a mic, does it hear the mic and Firefox,
   and does its noise suppression cut the music?
5. Whether the helper streams (meters, loopbacks) show up in Plasma's sound settings app list
   and look confusing. Guess: they do. If so, consider hiding them.
6. What Firefox's streams are called on Kubuntu (matching uses `application.name`, then
   `node.name`/`media.name`).
7. Two mixes that include each other make a feedback loop. Nothing stops that yet.
8. "Mute it in my speakers" (the tick box in the mockup's add source dialog, see
   `docs/PROMPT.md`) isn't built. It removes a link Tsunagi didn't make, and if Tsunagi
   crashes that link may not come back, which would break "nothing changes after quit".
   Ask David before building it.
9. Separate tracks in Audacity itself (only arecord through pipewire-alsa was tried), and
   what a call does with the 3rd pair when it's on (5.1 names it center and LFE; my guess is
   some apps quiet or drop LFE).
10. Headphones or speakers: `Node::output_kind` only reads the node's name and
    description, because the registry doesn't pass `device.form-factor` or the active
    port. Built-in sound and most Bluetooth names say neither, so those get "may feed
    back". Reading the device's Route param would tell headphones from speakers on a
    laptop; not built.
11. Recording on real hardware: long recordings, a busy disk (watch for "dropped" in the
    Done message), and the files in Audacity or a podcast editor. Free space is worked out
    at a guessed 48 kHz until the recording starts.
12. Shift with `-` `+` on Konsole: Konsole sends `_` and `+` (guess, not checked). A
    keypad `+` also sends `+`, so it steps 1%. On keyboards where `+` has its own key it
    steps 1% too.

## Build, run and test

On Kubuntu 26.04 / Ubuntu:

```
sudo apt install libpipewire-0.3-dev libspa-0.2-dev clang pkg-config
cargo build --release
./target/release/tsunagi              # the screen
./target/release/tsunagi --help       # --reset, --dump, --headless, --config, --for
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Ask David before installing packages on his laptop. Use `--config /tmp/some.toml` while
testing so his real setup file is left alone.

Headless check (needs `pipewire pipewire-bin pipewire-pulse wireplumber dbus python3`; on
a desktop it runs its own PipeWire in a temp folder and doesn't touch the real one):

```
scripts/headless-check.sh
```

Screenshots for the README come from the real app: `scripts/screenshots.sh` (needs tmux and
DejaVu Sans Mono too). It writes PNGs to `/tmp/shots`; copy the ones you want to
`docs/images/`. `cargo test --lib look -- --nocapture --ignored` prints the screen as text.

## Releases

`.github/workflows/release.yml` makes releases. On every push to `main` it reads the version
in `Cargo.toml`. If that version has no release yet, it builds the Linux binary, makes the
tag (`v0.1.0` and so on) and a pre-release titled `Tsunagi patchbay v0.1.0` with
`RELEASE_NOTES.md` as its notes, and attaches `tsunagi-v0.1.0-linux-x86_64.tar.gz` (binary,
README, LICENSE) and a `.sha256`. If the version is already released, it stops.

So a new release is:

1. Bump the version in `Cargo.toml` (run `cargo build` so `Cargo.lock` follows).
2. Rewrite `RELEASE_NOTES.md` for that version, in David's voice.
3. Merge to `main`, with David's OK.

`[profile.release]` strips symbols and uses LTO with one codegen unit (David's pick, Dec 12):
2.30 MB to 1.54 MB, same speed (idle CPU and draw time measured), builds about 12 s slower.
opt-level s/z and panic = "abort" were left out on purpose (speed, and terminal cleanup on a
crash).

Pushing to `main` with a bumped version publishes a release, so don't bump it by accident.
"Run workflow" on the Actions page runs the same check by hand. A release published on
github.com, or a `v*` tag pushed from a computer, gets the binary attached too.
