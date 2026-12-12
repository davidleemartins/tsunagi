A smaller download. Nothing else changed.

The program is now 1.54 MB instead of 2.30 MB, and the download is about 720 KB instead of
about 870 KB. It's built with link-time optimization and without symbol names. I timed it
against 0.1.3 and it runs at the same speed. The only catch is that if it ever crashes, the
error message has less detail in it.

To run it, download the `linux-x86_64.tar.gz` file below, unpack it and run `./tsunagi`.
You need PipeWire running. It's built on Ubuntu 24.04, so it may not run on anything older.
