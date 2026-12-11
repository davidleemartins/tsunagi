# Patch bay TUI: research notes (Dec 11, 2026)

Nothing has been built. These are notes from reading, for when David decides to start.

## qpwgraph's saved patchbay files

Read from the qpwgraph source (github.com/rncbc/qpwgraph, commit ea9607e, release 1.1.0 from Dec 10, 2026), mainly `src/qpwgraph_patchbay.cpp`.

- License is "GPL version 2 or later", so its code can go into a GPL-3 app.
- Files end in `.qpwgraph` and are plain XML:
  `<patchbay name=".." version=".."><items><item node-type="pipewire" port-type="pipewire-audio"><output node=".." port=".."/><input node=".." port=".."/></item>...</items></patchbay>`
- That's all they hold: a list of output-port to input-port pairs. No virtual devices, no volumes, no layout.
- Nodes are matched by display name, not by PipeWire's stable `node.name`. The name is the node's description (or nick, or node.name as a fallback), with the app name in front when it differs ("Firefox/..."), plus "-2", "-3" for duplicates. Ports use the port alias, or the port name. So a renamed device or a different language can break a match.
- node-type is "pipewire" or "alsa"; port-type is pipewire-audio, pipewire-midi, pipewire-video, pipewire-other or alsa-midi.
- "Activated" mode makes the saved links whenever the ports show up; "Exclusive" also removes links that aren't in the file. Both only work while qpwgraph is running (it sits in the tray for this).
- qpwgraph makes links with `pw_core_create_object(core, "link-factory", ...)` and sets `object.linger = true`, so its links stay after it quits.
- qpwgraph never creates nodes or virtual devices.

Worth it? Reading the format is maybe 50 lines, so a one-time import is cheap and helps people coming from qpwgraph. It shouldn't be the app's own format, because it can't describe virtual devices or volumes.

## wiremix

Source: github.com/tsowell/wiremix, version 0.11.0 (commit 1319307).

- License is "MIT OR Apache-2.0". Both can be used inside a GPL-3 app as long as the license notices are kept.
- Rust, ratatui 0.30 and pipewire crate 0.10. A mixer in the style of pavucontrol / ncpamixer.
- Routing is per stream, not per port: pressing c sets `target.node` / `target.object` for the app in PipeWire's "default" metadata, and the session manager moves the whole stream. It never creates links itself.
- It doesn't track Port objects at all (it watches clients, nodes, devices, links and metadata), and it can't create devices.
- Most reusable part: `src/wirehose/` (about 3,600 lines), described in the code as an "event-based wrapper around pipewire-rs". It runs PipeWire's main loop on its own thread, takes commands over a pipewire channel and sends state events back to the UI. Also its peak meters (capture streams), help screen, dropdowns, themes and TOML config. You'd add ports, link create/remove and node create.

## Loopback's layout

From Rogue Amoeba's manual (rogueamoeba.com/support/manuals/loopback/):

- Left: list of virtual devices, with + and - at the bottom.
- Right: the selected device with three columns: Sources, Output Channels, Monitors.
- Sources: each has an on/off switch, volume, mute, and for apps a "Mute when capturing" box. A new device starts with only the Pass-Thru source.
- Output Channels: start at 2, added in pairs up to 64. Wires go from source sockets to channel rows.
- Monitors: off by default; real outputs wired from the channels so you can hear the device.
- Channel pairs (manual's Output Channels page): devices "start as 2 channel stereo devices"; the + button adds channel pairs up to 64; the manual calls them "channels 1 & 2" and "channels 3 and 4"; a pair is selected and deleted as one. The manual and product page don't show what a pair looks like on screen, so the boxed "1 2" / "3 4" look in the mockup is my own design.

## PipeWire virtual devices

- A virtual sink is a `support.null-audio-sink` node made through the `adapter` factory, with `media.class = "Audio/Sink"`, `audio.position` and `node.name`. In code, it's the same create_object call qpwgraph uses for links, with the "adapter" factory.
- `libpipewire-module-loopback` joins a capture stream to a playback stream and can also make virtual sinks or sources. It's the likely tool for a per-source volume, since links have no volume. That part is my plan, not tested.
- A device that apps see as a mic (input only) needs a virtual source instead of a sink. I haven't confirmed the exact settings.
- Code to read but not copy: eqtui's `src/pw/null_sink.rs` makes a null sink from Rust, but it's GPL-2.0-only, which can't be combined into GPL-3 code.

## Restore on launch, clean up on quit (decided Dec 11)

David wants the app to feel safe: open it and it puts the setup back, quit it and nothing is left behind. No background process, tray, systemd service, drop-in config or linger.

- The app's own save file (`~/.config/patchbay/setup.toml` in the mockup) holds the devices, sources, wires and volumes, and it autosaves.
- On launch: create the devices, then make the wires as their ports show up.
- On quit: remove the wires and devices, and give back anything it muted.
- Confirmed in PipeWire's docs: objects are made without `object.linger` unless asked. The link-factory man page says `object.linger` "Keep[s] the link around even when the client that created it is gone", so without it the link goes when the client goes. pw-link's man page says `-L` "Will create a link that exists after pw-link is destroyed", so a plain pw-link link doesn't. pipewire-props lists `object.linger` as false by default ("If the object should outlive its creator"). eqtui's code comment says the same for its null sink: no linger, so dropping the proxy removes the node.
- Not tested by me: that a crash (the app killed, not a clean quit) cleans up the same way. I expect it does, because PipeWire sees the client gone either way, but that's inference.
- Guess, not checked: after a crash, apps the user muted in their speakers probably get put back by the session manager, since the mute is a link change and not a saved setting.
- The app should never set a system default device, because WirePlumber remembers defaults and that would outlive the app.
- gitlab.freedesktop.org (PipeWire's source) was blocked from my session, so these come from the man pages, not the source.

## Sources

- https://github.com/rncbc/qpwgraph
- https://github.com/tsowell/wiremix
- https://rogueamoeba.com/support/manuals/loopback/
- https://rogueamoeba.com/support/manuals/loopback?page=outputchannels
- https://man.archlinux.org/man/extra/libpipewire/libpipewire-module-loopback.7.en
- https://man.archlinux.org/man/pipewire-props.7.en
- https://man.archlinux.org/man/extra/pipewire/libpipewire-module-link-factory.7.en
- https://man.archlinux.org/man/pw-link.1
- https://docs.rs/crate/eqtui/0.1.0/source/src/pw/null_sink.rs

## Simpler main screen (decided Dec 11)

David asked how to make it less technical without losing power, and picked these for the mockup:

- Whole apps, not ports: a new source goes to channels 1 2 by itself, and a number key moves the whole app to a pair. Opening an app's row (Enter) shows its left and right sides for wiring one side alone.
- Plain words: "mixes" for virtual devices, "listen on" for monitors, "apps sent here" for Pass-Thru. No PipeWire names, sample rates or "apps see it as" on the main screen.
- New mix offers ready setups ("Apps for a stream", "Mic plus music for calls", "Empty"), all editable after. What each one fills in is my own first pass.
- One details key (i) shows ports, the wires as lines and PipeWire names, and hides them again. It replaces the separate lines view.
- Plain close screen: "Closing removes your 3 mixes and their wires. They'll be back next time you open this."
- Nothing underneath changes: sending an app to a pair is still two port links, and pairs are only how the app groups ports.

## Reset and two pairs (Dec 11)

- Reset everything: R (capital) in the app opens a confirm screen with Cancel picked by default; only y goes ahead. It removes every mix and link the app made and deletes its setup file, so the next start is empty. `patchbay --reset` does the same from a terminal if the app won't open (I picked both because a broken setup file could stop the app from opening, which would make an in-app key useless).
- What it leaves alone is true by design, not by testing: the app only ever makes its own nodes and links (no linger) and its own setup file. It never writes PipeWire or WirePlumber config, never sets a default device, and never sets an app's output target.
- Guess, not checked: if you pick a mix as the output in an app's own sound settings, WirePlumber probably remembers that and sends the app back to the mix when it exists again. That memory is WirePlumber's, so a reset doesn't clear it.
- Two pairs: number keys now turn a pair on or off for the app under the cursor (instead of moving it). Spotify on 1 2, press 3, and it shows "→ 1 2 · 3 4". Pressing 1 next takes it off 1 2, which is how you move an app. Underneath it's two more links; one PipeWire output port can feed several inputs.

## Wire colours, Google Meet example (Dec 11)

- Wire colours were wrong in the details view, not missing. Wires were coloured by source, but sources sending to the same channel share one vertical lane, so the lane took the colour of whichever source was drawn last (mostly Spotify's pink), and joins did the same. Found by reading the rendered HTML classes in node. A browser check wasn't possible: no browser in this session.
- Fix: each wire now takes its channel's colour (same as the channel numbers on the main screen), and a cell where different colours join is drawn grey.
- Mix as a mic, confirmed from the libpipewire-module-loopback man page: its virtual source example sets `media.class = Audio/Source` on the playback side. Plan: mix (null sink) + loopback from the mix's monitor to an Audio/Source. Not tested; I expect Meet to list it since browsers list sources, but that's unchecked.
- Browser streams, from bug reports (not tested): Firefox makes a stream per media element with the same generic metadata (Mozilla bug 1617412, open). Chromium makes one entry per tab, each named "Chromium" (KDE bug 509993; Chromium side "not planned"). So per-tab picking isn't reliable.
- Echo risk: if Meet and the music share a browser, adding that browser to the mix also adds the call's sound, and people hear themselves. Advice: play the music from another app or another browser.
- Sources: https://bugzilla.mozilla.org/show_bug.cgi?id=1617412, https://bugs.kde.org/show_bug.cgi?id=509993, https://man.archlinux.org/man/extra/libpipewire/libpipewire-module-loopback.7.en

## Mix on or off, mix meters (Dec 11)

David asked how you can tell a mix is active, and what several active mixes look like. The ▸ was never a play icon; it only marked the mix shown on the right, and the mockup showed nothing about whether a mix was live. He chose to add on/off per mix with meters.

- Each mix in the left column (and each tab in the narrow layout) shows ● on or ○ off. Off means the app removes that mix's node, links and loopbacks from PipeWire; the setup file keeps its sources and pairs with an `on = false` flag, so it stays off at next launch.
- Each live mix has a small level meter. My plan is a read-only capture stream on each live mix's output side while the app is open. Not checked how wiremix or pavucontrol do their meters, or the cost with several mixes on.
- Space toggles the mix under the cursor, only in the mix list. On a source, `o` stays the on/off key. In the add dialog, space still ticks items, which is a modal dialog, so there's no clash.
- New view "Mix on or off" (key =): Stream Mix and Podcast Mic on with meters, Zoom Out just turned off.

## Hearing Firefox but not your own mic in the Meet setup (Dec 11)

David asked how, in the Meet Mic setup, he'd hear Firefox but not his own mic. Answer: Firefox keeps its normal route to the headphones (not muted in speakers) and patchbay adds a second link from each Firefox port into Meet Mic. The mic only goes into Meet Mic, and nothing listens to Meet Mic.

- Confirmed: one output port linked to two input ports is a supported case. PipeWire's latency docs have an example titled "Link a port to two port with different latencies" and say "If a port has links with multiple other ports, the Latency objects are merged". https://docs.pipewire.org/page_latency.html
- Not found in docs: whether WirePlumber leaves its own link from Firefox to the headphones alone when another program adds a link. Its linking policy page only covers where it sends a stream (default device, target.object, node.dont-reconnect) and says nothing about links other clients make. https://pipewire.pages.freedesktop.org/wireplumber/policies/linking.html. So "WirePlumber keeps Firefox's normal route" is a guess.
- Supporting report, not a test: a blog post routes one source to two sinks at once with qpwgraph. https://denilson.sa.nom.br/blog/2023-11-10/pipewire-multiple-ports
- pw-link's man page says nothing either way about several links per port. https://docs.pipewire.org/page_man_pw-link_1.html
- Firefox makes a stream per media element, so the extra link has to be added again each time a new Firefox stream appears.
- Mockup: the Meet view now has YOU HEAR / MEET HEARS lines and notes under the mic and Firefox rows. A new "Meet Mic details" view shows each Firefox side with two wires (coloured into Meet Mic, white to the headphones).

## Spike results (Dec 11)

Full write-up in spike-results.md. Design points that came out of it:
- Mixes made without object.linger vanish on quit and on kill -9, links too (tested, PipeWire 1.0.5).
- WirePlumber 0.4.17 keeps volume lines for tsunagi.* nodes in ~/.local/state/wireplumber/restore-stream and restores them next launch; state.restore-props=false is ignored on 0.4 (string vs boolean in restore-stream.lua). 0.5 docs say it's honoured for streams: https://pipewire.pages.freedesktop.org/wireplumber/daemon/configuration/stream.html
- If a mix is picked as default output, WirePlumber makes it default again on the next launch. Reset should set default.configured.audio.sink back to a real device.
- Tsunagi should set its own volumes right after creating nodes.
