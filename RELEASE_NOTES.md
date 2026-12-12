Mostly cleanup under the hood, so the next round of changes is easier and safer to make.
You should only notice the first two.

1. The version is in the title now: `Tsunagi patchbay (v0.1.3)`.
2. Each source and output has its own number in the setup file. Before, they were counted
   in order, so taking one source off moved the ones after it onto a different loopback
   and they cut out for a moment. Now the others aren't touched. Older setup files get the
   numbers the first time you open them.
3. Saving waits half a second after your last change instead of writing on every key, so
   holding `-` is one save, not sixty. Closing still saves anything that's waiting.
4. The screen is only drawn again when something changes. It used about 1.2% of one core
   sitting there in my test setup, now about 0.7%.
5. Sources and outputs share one piece of code for volume, mute, on or off, balance and
   channels, instead of two copies.
6. The part that decides what to make, remove and link in PipeWire is now separate from the
   part that does it, and has its own tests.
7. More tests for the keys: delete, rename, reset, taking things off, volume limits and
   opened rows.
8. The drawing code is split into a few smaller files.

To run it, download the `linux-x86_64.tar.gz` file below, unpack it and run `./tsunagi`.
You need PipeWire running. It's built on Ubuntu 24.04, so it may not run on anything older.
