A small update. Still early, and still only tested on a test PipeWire with made-up devices,
not with real speakers, a real mic or WirePlumber 0.5 yet.

- New: separate tracks. Turn it on for a mix (`i`, then `t`) and an app that records 4, 6
  or 8 channels gets each pair on its own tracks: `1 2` on tracks 1 and 2, `3 4` on 3 and
  4, and so on. A 5th pair doesn't come through this way.
- It's off by default. With it on, anything that only takes stereo, like a call, hears all
  the pairs mixed together. With it off, calls only hear `1 2`, same as before.

To run it, download `tsunagi-v0.1.1-linux-x86_64.tar.gz`, unpack it and run `./tsunagi`.
You need PipeWire running. It's built on Ubuntu 24.04, so it may not run on anything older.
