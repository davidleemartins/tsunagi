# tsunagi-spike

A throwaway test program for Tsunagi patchbay. It isn't the app. It answers the open questions from the mockup; the results are in `../spike-results.md`.

Build (needs `libpipewire-0.3-dev`, `libspa-0.2-dev`, `clang`, `pkg-config`):

    cargo build --release

Run it against a running PipeWire:

    # a mix called Chat, Firefox sent to it, levels printed every second
    tsunagi-spike --mix chat --route Firefox:chat --meters

    # a mic called Meet with your mic and Firefox in it, for 60 seconds
    tsunagi-spike --mic meet --route alsa_input.your_mic:meet --route Firefox:meet --for 60

Options:

- `--mix NAME`: make `tsunagi.NAME` as an output that apps can play into
- `--mic NAME`: make `tsunagi.NAME` as a microphone that apps can record from
- `--route APP:MIX`: link every audio stream whose app name or node name is APP into MIX (repeatable)
- `--wait-for-route`: only link a stream after WirePlumber has given it its normal route
- `--meters`: print each mix's peak level once a second
- `--no-restore`: set `state.restore-props=false` on the mixes (WirePlumber 0.5 should honour it; 0.4 ignores it)
- `--for SECS`: quit after SECS seconds instead of waiting for Ctrl+C

Everything it makes disappears when it quits, including on kill -9.
