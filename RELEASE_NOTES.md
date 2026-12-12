A batch of fixes and small additions from using it on a real laptop. Still early: the new
parts are tested on a test PipeWire with made-up devices, not with real speakers or a real
mic yet.

1. The close, delete and reset boxes have real buttons now. `←` `→` or `tab` move between
   them and `⏎` presses the one that's lit. `y` and `esc` still work. Delete and reset
   start on the safe button.
2. `x remove` shows at the bottom when you're on a source or an output.
3. The bottom line says what the number keys do: `1-9 channel (3 = pair 3 4)`.
4. A pair that has something going into it but that nothing hears says "not heard", and
   sending a source there tells you why (calls only get `1 2` unless separate tracks is on).
5. Adding a pair with `c` tells you which key sends to it, like `5` for `5 6`.
6. `⏎` on a pair opens a list of what goes into it and which outputs hear it. Tick or
   untick with `space`.
7. Source and output names use the room they have, and only get cut short in narrow
   windows.
8. Details say "Separate tracks: on" or "off".
9. A warning when a mic goes into a pair your speakers play, since that can feed back.
   If the output's name says it's headphones, there's no warning. If it can't tell (most
   built-in sound and Bluetooth), it says it may feed back.
10. The bottom line shows the keys for the row you're on.
11. `⏎` on a source or output shows a volume line with a bar, mute and on or off.
12. Shift with `-` or `+` changes the volume by 1%. Without shift it's still 5%.
13. A balance line for each source and output. `←` `→` move it (shift for 1%), `b` puts it
    back in the middle. It's saved in your setup file, and older setup files load the same
    as before.

To run it, download the `linux-x86_64.tar.gz` file below, unpack it and run `./tsunagi`.
You need PipeWire running. It's built on Ubuntu 24.04, so it may not run on anything older.
