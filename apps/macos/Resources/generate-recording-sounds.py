"""Regenerate Onset's recording cues with Python 3 and its standard library."""

import math
from pathlib import Path
import struct
import wave

RATE = 44_100


def note(t, duration, frequency):
    if not 0 < t < duration:
        return 0.0
    # Round off both ends. The upper partial fades faster than the fundamental.
    attack = math.sin(math.pi / 2 * min(t / 0.007, 1)) ** 2
    tail = math.cos(math.pi / 2 * t / duration) ** 2
    phase = math.tau * frequency * t
    return attack * tail * (math.sin(phase) + 0.24 * tail * math.sin(2 * phase))


def pluck(t, frequency):
    # The short attack carries the note. A quiet tail lets it ring below the speech gate.
    return note(t, 0.024, frequency) + 0.048 * note(t, 0.066, frequency)


def start(t):
    return 0.8 * pluck(t, 880) + pluck(t - 0.064, 1174.66)  # A5, D6


def stop(t):
    return 0.8 * note(t, 0.085, 880) + note(t - 0.061, 0.107, 587.33)  # A5, D5


def render(name, duration, sound):
    frames = [sound(i / RATE) for i in range(round(RATE * duration))]
    scale = 32767 * 10 ** (-11 / 20) / max(map(abs, frames))
    samples = [round(x * scale) for x in frames]
    with wave.open(str(Path(__file__).with_name(name)), "wb") as output:
        output.setparams((1, 2, RATE, len(samples), "NONE", "not compressed"))
        output.writeframes(struct.pack(f"<{len(samples)}h", *samples))


if __name__ == "__main__":
    render("RecordingStart.wav", 0.130, start)
    render("RecordingStop.wav", 0.168, stop)
