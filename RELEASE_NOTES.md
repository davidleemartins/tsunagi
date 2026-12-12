Recording, a settings screen, a clearer cursor, and tidier screens at 80 by 24.

Recording:

1. Every mix has a Record row under Listen on. `r` starts recording and `r` again asks
   before it stops. `⏎` on the row shows what you'll get first.
2. One file per pair, named after what's in it, so a podcast can have your mic, the caller,
   music and sound effects each in their own file.
3. A mono mic gets a mono file. You can turn that off.
4. You can also ask for one mixed file of everything.
5. Files are WAV, 24-bit unless you pick 16-bit or 32-bit float, and go in
   `~/Music/Tsunagi` unless you pick another folder. Each name starts with the date and time.
6. The record box shows how much room is left on the disk and about how many hours that is.
7. It warns you, but never stops you, when two sources share a pair, when a file would be
   silent because nothing is playing, when nobody can hear the mix, and when the folder
   isn't there yet.
8. While recording, the top line shows ● REC and the time, and the Record row shows the time
   and how many files.
9. If something hits the top, the pair says "too loud" and the bottom line tells you which
   source and when. It says so at most every 10 seconds.
10. Stopping asks first, with Keep going picked, and lists the files and how big they are.
    Closing Tsunagi while recording says it will stop and keep the files.
11. Anything that would remake the mix waits until you stop: adding or removing a pair,
    separate tracks, switching to a mic, turning the mix off, deleting it and reset.
12. A mic mix warns you when the app using it as a mic (a call, say) is also a source in
    it, because the caller would hear themselves. To record a caller, use an output mix.
13. If Tsunagi gets killed in the middle, the files are still good up to the last couple of
    seconds. Very long recordings start a new part before 4 GB.
14. Recording stays light. The sound is handed off without locks or waiting, and the
    converting and writing happen on their own thread with big buffers. On the test setup it
    added about 0.3% of one core and 3 MB of memory.

Settings and the cursor:

15. `?` is now "Keys & settings", with the settings at the top: the highlight, the record
    folder and the record format.
16. The highlight can be Outline (a line round what you're on), Marks (a yellow mark at each
    end), Both, or None. Both is the default: an outline where there's room and marks where
    lines are close together.
17. When you move from a source's name onto its channels, only the channels are highlighted
    now, so it's clear where you are.

Tidier screens:

18. The bottom line is shorter: no more "1-9 channel" or "↑↓ move" on every row, "? keys &
    settings" (or "? help" at 80 columns), and "⏎ what's in it" on a pair.
19. At 80 columns a few words are shorter, like "remove last" and "-+ vol". Shift is still
    spelled out.
20. An output that hears every pair says "hears all" instead of a long list.
21. The New mix box fits in 24 rows.
22. The bottom line's second half only shows when it fits, instead of getting cut off.
23. A few lines that ran into each other or got cut off in the keys screen and the switch
    box are fixed.

For testing, `tsunagi --headless --record FOLDER` records the first mix that's on.

It's still built small, with link-time optimization and without symbol names.

To run it, download the `linux-x86_64.tar.gz` file below, unpack it and run `./tsunagi`.
You need PipeWire running. It's built on Ubuntu 24.04, so it may not run on anything older.
Real sound hardware hasn't been tried with this version yet.
