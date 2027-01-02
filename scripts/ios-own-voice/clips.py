#!/usr/bin/env python3
"""Mixes dictations by one person, alone and with others around, from read books.

    clips.py <LibriSpeech/dev-clean> <folder> [<dictations of each kind>]

The user trails off, speaks softly and leans back. Somebody else talks in a pause, from across the
room, or a television runs. Each user has four recordings more, from which their voice is learned.
"""

import json
import pathlib
import random
import sys

import numpy as np
import soundfile as sf
from scipy.signal import butter, fftconvolve, sosfilt

RATE = 16_000
RANDOM = random.Random(6)
NOISE = np.random.default_rng(6)


def level(sound):
    """How loud somebody is while they talk."""
    parts = np.sqrt((sound[: len(sound) // 320 * 320].reshape(-1, 320) ** 2).mean(1))
    return np.sqrt((parts[parts > parts.max() * 0.05] ** 2).mean())


def at(sound, decibels):
    return sound * (10 ** (decibels / 20) / level(sound))


def across_the_room(sound):
    lasts, echo = NOISE.uniform(0.25, 0.7), 10 ** (-NOISE.uniform(-6, 4) / 20)
    time = np.arange(int(lasts * RATE)) / RATE
    tail = NOISE.standard_normal(len(time)) * 10 ** (-3 * time / lasts)
    tail[:64] = 0
    tail = sosfilt(butter(1, 3500, fs=RATE, output="sos"), tail)
    room = tail * echo / np.sqrt((tail**2).sum())
    room[0] += 1
    return fftconvolve(sound, room)[: len(sound)]


def silence(seconds):
    return np.zeros(int(seconds * RATE))


def main(source, folder, count):
    folder = pathlib.Path(folder).resolve()
    folder.mkdir(parents=True, exist_ok=True)
    said = {}
    for text in sorted(pathlib.Path(source).glob("*/*/*.trans.txt")):
        for line in text.read_text().splitlines():
            name, words = line.split(" ", 1)
            said.setdefault(text.parts[-3], []).append((text.parent / f"{name}.flac", words))
    people, clips = sorted(said), []

    def write(name, sound, noise=-65):
        sound = sound + NOISE.standard_normal(len(sound)) * 10 ** (noise / 20)
        sf.write(folder / name, sound * min(1, 0.98 / np.abs(sound).max()), RATE, subtype="PCM_16")
        return str(folder / name)

    for number in range(count):
        user = people[number % len(people)]
        left = RANDOM.sample(said[user], len(said[user]))

        def pick(person, least, most):
            own = left if person == user else RANDOM.sample(said[person], len(said[person]))
            for place, (file, words) in enumerate(own):
                sound = sf.read(file)[0]
                if least <= len(sound) / RATE <= most:
                    own.pop(place)
                    return sound, words
            sys.exit(f"{person} has too few recordings")

        loud = -26 + NOISE.uniform(-8, 4)
        (one, first), (two, second) = pick(user, 3, 9), pick(user, 3, 9)
        one, two = at(one, loud), at(two, loud + NOISE.uniform(-3, 3))
        enroll = [
            write(f"alone-before-{number:02}-{k}.wav", at(pick(user, 5, 14)[0], -26 + NOISE.uniform(-6, 4)))
            for k in range(4)
        ]
        stranger, more = RANDOM.sample([p for p in people if p != user], 2)
        guest, theirs = pick(stranger, 2.5, 7)

        def add(kind, parts, other="", user_words=f"{first} {second}", noise=-65):
            name = write(f"{kind}-{number:02}.wav", np.concatenate(parts), noise)
            clips.append(dict(wav=name, kind=kind, user=user_words, other=other, enroll=enroll))

        def between(guest):
            return [silence(0.4), one, silence(0.5), guest, silence(0.5), two, silence(0.4)]

        fading = two * 10 ** (-np.linspace(0, 25, len(two)) / 20)
        add("alone", [silence(0.4), one, silence(0.7), two, silence(0.4)])
        add("alone, trails off", [silence(0.4), one, silence(0.5), fading, silence(0.4)])
        add("alone, 15 dB softer", [silence(0.4), one, silence(0.7), at(two, loud - 15), silence(0.4)])
        add("alone, leans back", [silence(0.4), one, silence(0.7), at(across_the_room(two), loud - 12), silence(0.4)])
        add("alone, noisy room", [silence(0.4), one, silence(0.7), at(two, loud - 10), silence(0.4)], noise=loud - 28)
        for softer in (10, 15, 20):
            add(f"other, {softer} dB softer", between(at(across_the_room(guest), loud - softer)), theirs)
        add("other, as loud", between(at(guest, loud + NOISE.uniform(-3, 3))), user_words=f"{first} {theirs} {second}")
        pauses = np.concatenate([silence(1.5), one, silence(2.5), two, silence(2)])
        show, lines = [], []
        while sum(map(len, show)) < len(pauses):
            sound, words = pick((stranger, more)[len(show) % 2], 2, 6)
            show.append(at(sound, -26))
            lines.append(words)
        box = butter(2, [180, 6000], btype="band", fs=RATE, output="sos")
        show = across_the_room(sosfilt(box, np.concatenate(show)[: len(pauses)]))
        for softer in (12, 20):
            add(f"television, {softer} dB softer", [pauses + at(show, loud - softer)], " ".join(lines))
    (folder / "clips.json").write_text(json.dumps(clips))
    print(len(clips), "clips")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], int((sys.argv[3:] or ["16"])[0]))
