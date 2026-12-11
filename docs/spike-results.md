# Tsunagi patchbay: spike results

December 11. These are the open questions from the mockup, tested on a real PipeWire graph with a small throwaway Rust program (`spike/`, pipewire crate 0.10.1). It is not the app. It makes mixes, wires apps into them by name, keeps re-wiring new streams, reads levels and quits.

**Where it ran:** a cloud machine with no sound card. Ubuntu 24.04, PipeWire 1.0.5, WirePlumber 0.4.17, pipewire-pulse. Fake headphones, speakers and a mic were made as null nodes, so "sound" below means test tones recorded back and measured (440 Hz for the mic, 880 Hz for "Firefox"), not anything heard. "Firefox" is `pw-play` with `application.name=Firefox`, not the real browser.

Each answer is marked:

- **Tested**: seen on this machine.
- **Docs**: from documentation or source code, not run.
- **Guess**: neither. Treat it as unknown until it's checked on David's machine.

## Short version

| # | Question | Answer |
|---|----------|--------|
| 1 | Mixes and links go away on quit and on kill -9 | Yes, both. Tested |
| 2 | Firefox keeps its normal route when Tsunagi adds a link | Yes, in both orders, and it follows a default change. Tested |
| 3 | A mix can be a mic, and records mic + Firefox | Yes, through both the PipeWire and PulseAudio APIs. Tested |
| 4 | Per-source volume through a small loopback | Works, adds 0 samples of delay, costs very little. Tested |
| 5 | New streams with the same app name get re-linked | All 16 within 1 ms; all picked up again after a restart. Tested |
| 6 | Meter cost | About 0.5% of one core for 8 mixes. Tested |
| 7 | Reset leaves nothing else changed | The audio graph, yes. WirePlumber's own memory files, no (see 7). Tested |

Two things came up that the mockup didn't plan for. Both are about WirePlumber remembering Tsunagi's mixes by name after they're gone (see 7). Neither breaks anything, but "nothing changed after quit" is only true for the audio graph, not for WirePlumber's files on disk.

## 1. Making a mix, and cleanup on quit

The spike makes each mix with the `adapter` factory and `support.null-audio-sink`, named `tsunagi.NAME`, without `object.linger`.

- **Normal quit (Ctrl+C / SIGTERM):** both mixes were gone, and a normalized `pw-dump` before and after had no differences. Tested.
- **kill -9:** the mixes were gone within half a second, every link Tsunagi made went with them (26 link lines while running, 0 after), and `pw-dump` matched the before state exactly, with Firefox still playing to the headphones. Tested.
- Side note: `pw-cli create-node` without linger behaves the same way. The node disappears the moment `pw-cli` exits. Tested.

So the app needs no cleanup code for the graph. PipeWire does it when the app's connection closes, however it closes. This matches the "no background process" rule: when Tsunagi isn't running, none of its mixes exist.

## 2. Sending one app to two places

"Firefox" played a tone. WirePlumber routed it to the default output (fake headphones). Tsunagi then linked the same output ports into a mix.

- **Firefox playing first, Tsunagi starts:** Firefox kept its headphone links and gained the two links to the mix. Tested.
- **Tsunagi running first, Firefox starts (3 tries):** WirePlumber still gave Firefox its normal headphone route every time, even though Tsunagi's link came in within 1 ms of the port appearing. Tested on 0.4.17.
- **The spike's `--wait-for-route` mode** (link only after WirePlumber has linked the stream) gave the same result, so the order doesn't matter here. Tested.
- **Changing the default output while linked:** WirePlumber moved Firefox from headphones to speakers and back, and left Tsunagi's links alone the whole time. Tested.
- **Tsunagi killed:** its links went away, and the headphone route stayed. Tested.
- One output port feeding two inputs is a normal PipeWire feature. The [latency docs](https://docs.pipewire.org/page_latency.html) use it as an example. Docs.

**WirePlumber 0.5 (the laptop runs 0.5.13):** guess. The [0.5 linking policy docs](https://pipewire.pages.freedesktop.org/wireplumber/policies/linking.html) only describe the default target, `target.object` and `node.dont-reconnect`, and say nothing about leaving other clients' links alone. The 0.5 linking code was rewritten, so the "Tsunagi links first" order is the one most worth re-checking on David's machine. If it ever skips the normal route there, `--wait-for-route` is the fallback, and it costs nothing noticeable.

A bug I found in my own spike while doing this: it matched channels too early and once linked Firefox's left channel into both sides of the mix. That's fixed. Lesson for the app: match channels by name (FL to FL), and send mono to both sides only when the port really says MONO.

## 3. A mix that apps see as a microphone

The Meet mix was made with `media.class = Audio/Source/Virtual`. Tsunagi linked the fake mic (440 Hz) and Firefox (880 Hz) into it.

- `pactl list sources` lists `tsunagi.meet` as a normal source (description "meet", "Monitor of Sink: n/a"), so browsers using the PulseAudio API should offer it as a mic. Tested for the listing, guess for what Chrome and Firefox actually show in their pickers.
- Recording from it with `pw-record`: 440 Hz at -11.6 dB and 880 Hz at -10.5 dB, so both are there. Tested.
- Recording from it with `parecord` (the PulseAudio API, which browsers use): the same, 440 Hz at -11.3 dB and 880 Hz at -10.7 dB. Tested.
- At the same moment, the fake headphones had Firefox (880 Hz) and no mic (440 Hz was at the noise floor). This is the "hear Firefox but not your own mic" setup from mockup view 11, and it works. Tested.
- Side note: WirePlumber 0.4.17 would not route a normal playback stream with `--target` pointed at a virtual source. It sent it to the default output instead. Tsunagi makes its own links, so this doesn't matter for Tsunagi, but other tools (pavucontrol and similar) can't play into the Meet mic on their own. Tested on 0.4.17. On 0.5 it's a guess.

**Still needs David's machine:** a real mic, Google Meet in a real browser, and whether Meet's own echo cancelling or noise suppression mangles the Firefox audio. None of that can be tested here.

## 4. Per-source volume through a small loopback

A loopback was put between a click track and the mix: the same clicks went straight into the mix's left side and through the loopback into the right side.

- **Delay:** 0 samples between the two sides, over 7 clicks. The loopback runs in the same audio cycle, so it adds no latency. Tested.
- **Volume:** setting the loopback's `channelVolumes` to 0.5 dropped it by exactly 6 dB, and mute silenced it. This is what the app would do itself through the API. Tested.
- `wpctl set-volume 0.5` gave -18 dB instead, because wpctl's scale is cubic. Worth knowing for the slider: if the slider shows wpctl-style numbers, use the cubic curve. Tested.
- **CPU, 8 loopbacks at the default quantum (1024):** about 0.1% of one core per loopback process, and PipeWire's own load didn't move (0.2%). Tested.
- **Same with the quantum forced to 128** (the kind of low latency a call app can ask for): about 0.7% per loopback, PipeWire 1.4%. Each loopback took 2–5 µs per cycle in `pw-top`. Tested.
- In the app, the loopbacks would run inside Tsunagi's own process, not as 8 separate `pw-loopback` programs. I'd expect that to be cheaper, but that's a guess.

## 5. Re-linking new streams by app name

Tsunagi was told "send Firefox to Chat". Then 5 Firefox streams started 0.3 s apart, 2 stopped, and 3 more started at once.

- All 16 links (8 streams, 2 sides each) were made within 1 ms of the stream's port appearing. Tested.
- At the end, all 6 running streams were in the mix and also still went to the headphones. Tested.
- After Tsunagi quit, its links were gone. When it started again with the same rule, all 6 already-running streams were linked within 2 ms. So matching by app name works across restarts, and nothing has to stay running in between. Tested.
- Firefox makes one stream per media element and names them all "Firefox" ([Mozilla bug 1617412](https://bugzilla.mozilla.org/show_bug.cgi?id=1617412)). Chromium-based browsers use one name for all tabs. Docs. Whether every browser and Electron app on David's machine sets `application.name` consistently is a guess. The app should show the name it matched on, so a wrong match is easy to spot.

## 6. Level meters

One small capture stream per mix reads the peak level and the spike prints it once a second. With an 880 Hz tone at 0.3 amplitude, every meter read -10.5 dB, which is right.

| Mixes with meters | Tsunagi | PipeWire |
|---|---|---|
| 1 | 0.2% | 0.3% |
| 4 | 0.4% | 0.4% |
| 8 | 0.5% | 0.6% |
| 8, meters off | 0% | 0.4% |

All tested (release build, % of one core over 10 seconds, on a 2.3 GHz Xeon cloud core). The meter streams are marked passive, so they don't keep a mix busy on their own. Drawing the meters in the terminal isn't in these numbers.

## 7. Reset, and what WirePlumber remembers

**The audio graph:** I ran Tsunagi with two mixes, a mic mix, three routes and meters, then killed it with kill -9. `pw-dump` after matched before exactly, with Firefox still playing, and again after Firefox stopped. Tested. Since nothing lingers, a Reset doesn't need to hunt for leftovers in the graph.

**WirePlumber's files** (`~/.local/state/wireplumber/`) are different:

1. **Volume memory.** The first time a mix appears, WirePlumber 0.4.17 writes four lines for it (volume, mute, channel map, channel volumes) to `restore-stream`, keyed by the node name, for example `Audio/Sink:node.name:tsunagi.chat:volume=1.0`. The lines stay after Tsunagi quits. The next time a mix with that name appears, WirePlumber puts the old volume back. I set a mix to 0.5 with wpctl, quit, started again, and it came back at 0.5. Tested.
   - Setting `state.restore-props=false` on the mix did **not** stop this on 0.4.17. Tested. Reading the 0.4.17 script shows why: it compares the property to a Lua boolean, but node properties arrive as strings, so "false" never matches. Docs (source).
   - When Tsunagi set its own volume right after the mix appeared, Tsunagi's value stuck (3 out of 3), and WirePlumber then saved Tsunagi's value. Tested, at pw-cli speed.
   - On WirePlumber 0.5, the [stream configuration docs](https://pipewire.pages.freedesktop.org/wireplumber/daemon/configuration/stream.html) say `state.restore-props=false` stops volume restore for a stream. Docs. Whether that also covers a null-sink mix (which isn't a stream) is a guess.
   - There's no tool here to delete those lines. WirePlumber rewrites the file from memory, so editing it while WirePlumber runs would probably be undone. That's a guess I didn't test.
2. **Default output memory.** If someone picks a Tsunagi mix as the default output in their sound settings, WirePlumber remembers it. After Tsunagi quits, the default falls back to the headphones, but the next time Tsunagi starts, the mix becomes the default again. Tested. Setting the `default.configured.audio.sink` key in the "default" metadata back to the real device fixes it, and WirePlumber saves that. Tested.

**What this means for the design (my suggestions, not yet in the mockup):**

- Tsunagi should set every mix and loopback volume itself right after creating them, from its own save file, so WirePlumber's memory never decides a level.
- Reset should check whether the default output or input is set to a `tsunagi.*` name and set it back to a real device.
- The "nothing changed" promise should be worded as "nothing in your audio setup changes". WirePlumber keeps a few lines of volume memory under Tsunagi's names, which only matter if Tsunagi runs again. If David wants those gone too, Reset could offer to remove them while WirePlumber is stopped. That's untested and harder to do safely.

## Still unknown, needs David's machine

- Real sound through real headphones, and whether anything clicks or drops out when Tsunagi links or unlinks during playback.
- A real mic into the Meet mix, and the real Google Meet in a real browser: does Meet list "meet", does it get both mic and browser audio, and does its noise suppression cut the browser audio?
- Everything on WirePlumber 0.5 (the laptop runs 0.5.13). The parts most likely to differ: the "Tsunagi links first" order in test 2, volume memory for mixes in test 7, and playing into a virtual source.
- Real browser stream names (Firefox, Chrome, an Electron app) for test 5.
- Bluetooth headphones, which I turned off here because this box has no Bluetooth.

## How to run it again

See `spike/README.md`. Everything ran as plain commands against a headless PipeWire. Nothing was installed on David's machine, and nothing was pushed anywhere.
