"""Turns a finger's path into the evenly spaced frames the swipe model reads.

SwipeFrames.swift does the same on the phone, and a test compares the two.
Positions are in keys: x 0 is the middle of q and 9 of p, y 0 is the top row and 2 the bottom one.
"""
import numpy as np

STEP = 0.25        # keys between frames
KEYS_PER_MS = 1 / 400  # a resting finger also makes frames, one key's worth each 0.4 s
MOST = 128


def resample(x, y, t):
    """x, y and how much of each step was movement (1: moving fast, 0: resting)."""
    ds = np.hypot(np.diff(x), np.diff(y))
    dt = np.clip(np.diff(t.astype(np.float32)), 0, 400) * KEYS_PER_MS
    m = np.concatenate([[0], np.cumsum(ds + dt)])
    s = np.concatenate([[0], np.cumsum(ds)])
    n = int(min(MOST, max(4, np.ceil(m[-1] / STEP) + 1)))
    at = np.linspace(0, m[-1], n)
    if m[-1] <= 0: return np.repeat(x[:1], n), np.repeat(y[:1], n), np.zeros(n)
    fx, fy, fs = np.interp(at, m, x), np.interp(at, m, y), np.interp(at, m, s)
    return fx, fy, np.diff(fs, prepend=0) / max(at[1], 1e-6)


def key_centres():
    rows = [("qwertyuiop", 0, 0), ("asdfghjkl", 0.5, 1), ("zxcvbnm", 1.5, 2)]
    out = np.zeros((26, 2), np.float32)
    for letters, x0, y in rows:
        for i, c in enumerate(letters): out[ord(c) - 97] = (x0 + i, y)
    return out
