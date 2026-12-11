#!/usr/bin/env python3
"""Makes three test sounds that move the level meters around like real
sound would: music.wav (stereo chords on a beat), talk.wav (mono bursts
like speech) and video.wav (stereo, softer and steadier).

    python3 scripts/demo-sounds.py OUT_DIR [SECONDS]
"""
import math
import random
import struct
import sys
import wave

RATE = 48000


def write(path, channels, frames):
    with wave.open(path, "wb") as w:
        w.setnchannels(channels)
        w.setsampwidth(2)
        w.setframerate(RATE)
        data = bytearray()
        for f in frames:
            for v in f:
                data += struct.pack("<h", int(max(-1.0, min(1.0, v)) * 32000))
        w.writeframes(bytes(data))


def music(secs):
    chords = [(220.0, 277.2, 329.6), (196.0, 246.9, 293.7), (174.6, 220.0, 261.6), (196.0, 246.9, 329.6)]
    for i in range(int(secs * RATE)):
        t = i / RATE
        notes = chords[int(t / 2) % len(chords)]
        beat = math.exp(-((t * 2) % 1.0) * 3.0)
        v = sum(math.sin(2 * math.pi * n * t) for n in notes) / 3
        swell = 0.55 + 0.45 * math.sin(2 * math.pi * t / 7)
        yield (v * 0.6 * beat * swell, v * 0.6 * beat * (1.0 - 0.3 * swell))


def talk(secs):
    rnd = random.Random(1)
    i = 0
    total = int(secs * RATE)
    while i < total:
        n = int(rnd.uniform(0.15, 0.45) * RATE)
        gap = int(rnd.uniform(0.05, 0.5) * RATE)
        loud = rnd.uniform(0.2, 0.7)
        pitch = rnd.uniform(110, 180)
        for j in range(min(n, total - i)):
            t = (i + j) / RATE
            env = math.sin(math.pi * j / n)
            v = math.sin(2 * math.pi * pitch * t) * 0.6 + rnd.uniform(-0.4, 0.4)
            yield (v * env * loud,)
        i += n
        for _ in range(min(gap, total - i)):
            yield (0.0,)
        i += gap


def video(secs):
    rnd = random.Random(2)
    for i in range(int(secs * RATE)):
        t = i / RATE
        v = math.sin(2 * math.pi * 330 * t) * 0.3 + rnd.uniform(-0.1, 0.1)
        level = 0.35 + 0.25 * math.sin(2 * math.pi * t / 3.1) + 0.1 * math.sin(2 * math.pi * t / 0.7)
        yield (v * level, v * level * 0.9)


if __name__ == "__main__":
    out = sys.argv[1]
    secs = float(sys.argv[2]) if len(sys.argv) > 2 else 60
    write(f"{out}/music.wav", 2, music(secs))
    write(f"{out}/talk.wav", 1, talk(secs))
    write(f"{out}/video.wav", 2, video(secs))
