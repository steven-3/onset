"""Clean clips made hard: a noisy room, a soft voice far from the microphone, and somebody else
talking. Every mix comes from a fixed seed, so two runs hear the same thing."""

import wave
import zlib

import numpy as np

RATE = 16_000
KINDS = ("noise", "soft", "voice")
# How much louder the speaker is than what disturbs him, in dB: a cafe, and a colleague beside him.
NOISE_DB = 8
VOICE_DB = 9
# A voice this far below full scale is what a laptop hears from across a desk.
SOFT_DBFS = -45
HISS_DBFS = -66


def read(path):
    with wave.open(str(path)) as file:
        if file.getframerate() != RATE or file.getnchannels() != 1 or file.getsampwidth() != 2:
            raise SystemExit(f"{path}: 16 kHz, one channel, 16 bits, please")
        return np.frombuffer(file.readframes(file.getnframes()), dtype="<i2").astype(np.float32) / 32768


def write(path, sound):
    peak = np.abs(sound).max()
    sound = sound / peak * 0.98 if peak > 0.98 else sound
    with wave.open(str(path), "wb") as file:
        file.setnchannels(1)
        file.setsampwidth(2)
        file.setframerate(RATE)
        file.writeframes((sound * 32767).astype("<i2").tobytes())


def level(sound):
    """How loud the talking is, in dB, with the pauses left out."""
    frames = sound[: len(sound) // 320 * 320].reshape(-1, 320)
    power = (frames**2).mean(axis=1)
    return 10 * np.log10(power[power > power.max() / 1000].mean() + 1e-12)


def at(sound, db):
    return sound * 10 ** ((db - level(sound)) / 20)


def pink(rng, n):
    """Noise that gets softer upwards, as fans, traffic and rooms do."""
    spectrum = np.fft.rfft(rng.standard_normal(n))
    return np.fft.irfft(spectrum / np.sqrt(np.maximum(np.arange(len(spectrum)), 20)), n).astype(np.float32)


def fill(rng, sounds, n):
    """A stretch of `n` samples out of a clip, from a random place in it, over and over."""
    sound = sounds[rng.integers(len(sounds))]
    return np.resize(np.roll(sound, rng.integers(len(sound))), n)


def make(source, out, every):
    clips = sorted(p for p in source.glob("*.wav") if not p.name.startswith("."))
    if not clips:
        raise SystemExit(f"no wav files in {source}")
    # Other people's words come from clips that are not among those made hard.
    chosen = clips[::every]
    others = [read(p) for p in clips if p not in set(chosen)][:60] or [read(p) for p in clips]
    for kind in KINDS:
        folder = out / f"wav-{kind}"
        folder.mkdir(parents=True, exist_ok=True)
        for path in chosen:
            rng = np.random.default_rng(zlib.crc32(f"{kind} {path.stem}".encode()))
            clean = read(path)
            n = len(clean)
            if kind == "noise":
                babble = sum(at(fill(rng, others, n), -30) for _ in range(6))
                room = at(pink(rng, n), 0) + at(babble, -2)
                mixed = clean + at(room, level(clean) - NOISE_DB)
            elif kind == "soft":
                mixed = at(clean, SOFT_DBFS) + at(pink(rng, n), HISS_DBFS)
            else:
                mixed = clean + at(fill(rng, others, n), level(clean) - VOICE_DB)
            write(folder / path.name, mixed)
        print(f"{len(chosen)} clips in {folder}")
