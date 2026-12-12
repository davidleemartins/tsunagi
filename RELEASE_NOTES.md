A simpler new mix box, an easier way to pick channels, and a volume slider.

New mix:

1. The New mix box asks two things instead of offering three presets: do apps see the mix as
   an output or as a mic, and does it start with your devices or empty.
2. Both kinds of mix use the same column heading, GOES INTO IT.
3. The top line shows "· output" or "· mic" after the mix name.
4. In the details (`i`), `s` switches a mix between an output and a mic. It asks first, with
   Cancel picked, and tells you if an app is using the mix right now.

Channels:

5. On a source, `→` moves from its name onto its channels. `⏎` there opens a list of pairs
   to tick. It shows what else is on each pair, lets you add a pair, and has "left and right
   on their own". `esc` puts things back the way they were. The next `→` goes on to the
   Channels column, and `tab` still jumps straight across.
6. Outputs work the same way, on their "hears" line.
7. The bottom line shows "→ channels" on a name and "⏎ pick channels" on the channels. The
   number keys still work as a shortcut.

Volume:

8. When you open a source or output, its volume line is now a slider like the balance one.
   `←` `→` move it 5% at a time and shift `←` `→` 1% at a time. `-` and `+` still work there
   and on the closed row.

It's still built small, with link-time optimization and without symbol names, like 0.1.4.

To run it, download the `linux-x86_64.tar.gz` file below, unpack it and run `./tsunagi`.
You need PipeWire running. It's built on Ubuntu 24.04, so it may not run on anything older.
