The first build. It's early, so expect rough edges. So far it's only been tested on a test
PipeWire with made-up devices, not with real speakers, a real mic or WirePlumber 0.5 yet.

- Make mixes that show up as an output or a mic any app can pick.
- Add apps, mics, devices or other mixes as sources, each with its own volume, mute and
  on/off.
- Send sources to channel pairs (1 2, 3 4, …), or left and right on their own.
- Hear a mix on your headphones or speakers at its own volume.
- Meters on everything.
- Your mixes come back when you open it again, and go away when you close it.
- `R` in the app, or `tsunagi --reset`, starts over.

To run it, download `tsunagi-v0.1.0-linux-x86_64.tar.gz`, unpack it and run `./tsunagi`.
You need PipeWire running. It's built on Ubuntu 24.04, so it may not run on anything older.
