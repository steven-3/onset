#!/usr/bin/env python3
"""Trains the model that reads which letters a swipe touches. Needs a Mac with Apple silicon.

    uv run --with mlx --with numpy scripts/ios-words/train.py <folder from swipes.py>

About 70 minutes on an M4. After it, `train.py <folder> --more` goes on for half an hour from what
that wrote, with the later rounds of the site too. Both write apps/ios/Keyboard/Keys/swipes.bin and
apps/ios/Tests/Keys/swipe-model-check.json, which a test uses to hold SwipeFrames.swift and
SwipeModel.swift to what this file computes. `train.py <folder> --export` only writes those two
from the weights already there.
"""
import functools, json, math, pathlib, struct, sys, time

import mlx.core as mx
import mlx.nn as nn
import mlx.optimizers as optim
import mlx.utils
import numpy as np

from frames import key_centres, resample

ROOT = pathlib.Path(__file__).resolve().parents[2]
WIDTH, GAPS, REACH = 128, (1, 2, 4, 8, 1, 2, 4, 8), 7
EPOCHS, BATCH, RATE = 8, 256, 3e-3
MORE_STEPS, MORE_RATE = 6000, 6e-4
MODEL = ROOT / "apps/ios/Keyboard/Keys/swipes.bin"
BLANK = 26
KEYS = mx.array(key_centres())


class Block(nn.Module):
    def __init__(self, gap):
        super().__init__()
        self.dw = nn.Conv1d(WIDTH, WIDTH, REACH, padding=gap * (REACH // 2), dilation=gap, groups=WIDTH)
        self.norm = nn.LayerNorm(WIDTH)
        self.up, self.down = nn.Linear(WIDTH, 2 * WIDTH), nn.Linear(2 * WIDTH, WIDTH)

    def __call__(self, x, mask):
        return x + self.down(nn.relu(self.up(self.norm(self.dw(x * mask)))))


class Net(nn.Module):
    def __init__(self):
        super().__init__()
        self.inp = nn.Linear(31, WIDTH)
        self.blocks = [Block(gap) for gap in GAPS]
        self.norm = nn.LayerNorm(WIDTH)
        self.out = nn.Linear(WIDTH, 27)

    def __call__(self, frames, mask):
        x = self.inp(describe(frames))
        for block in self.blocks: x = block(x, mask)
        return nn.log_softmax(self.out(self.norm(x)), -1)


def describe(frames):
    at = frames[..., :2]
    near = mx.exp(-2 * ((at[..., None, :] - KEYS) ** 2).sum(-1))
    step = mx.concatenate([mx.zeros_like(at[:, :1]), at[:, 1:] - at[:, :-1]], 1) * 4
    return mx.concatenate([near, at[..., :1] / 4.5 - 1, at[..., 1:] - 1, step, frames[..., 2:3]], -1)


def ctc(chances, lengths, letters, counts):
    """How unlikely the letters are, over every way to spread them on the frames. Double letters
    are merged before, so two equal ones never stand next to each other."""
    batch, frames, _ = chances.shape
    states = 2 * letters.shape[1] + 1
    path = mx.full((batch, states), BLANK)
    path[:, 1::2] = letters
    seen = mx.take_along_axis(chances, mx.broadcast_to(path[:, None], (batch, frames, states)), 2)
    never = -1e9
    at = mx.concatenate([seen[:, 0, :2], mx.full((batch, states - 2), never)], 1)
    is_letter, steps = mx.arange(states) % 2 == 1, [at]
    for t in range(1, frames):
        one = mx.concatenate([mx.full((batch, 1), never), at[:, :-1]], 1)
        two = mx.where(is_letter, mx.concatenate([mx.full((batch, 2), never), at[:, :-2]], 1), never)
        at = mx.logsumexp(mx.stack([at, one, two]), 0) + seen[:, t]
        steps.append(at)
    last = mx.take_along_axis(mx.stack(steps, 1), mx.broadcast_to((lengths - 1)[:, None, None], (batch, 1, states)), 1)[:, 0]
    return -mx.logsumexp(mx.take_along_axis(last, mx.stack([2 * counts, 2 * counts - 1], 1), 1), 1)


def load(*paths):
    files = [np.load(path) for path in paths]
    frames, words = (np.concatenate([f[k] for f in files]) for k in ("f", "key"))
    starts = np.concatenate([[0], *(np.diff(f["off"]) for f in files)]).cumsum()
    letters, counts = np.zeros((len(words), 24), np.int8), np.zeros(len(words), np.int32)
    for i, word in enumerate(words):
        merged = [ord(c) - 97 for j, c in enumerate(word) if j == 0 or word[j - 1] != c]
        counts[i] = len(merged)
        letters[i, :len(merged)] = merged
    lengths = np.diff(starts)
    return frames, starts[:-1], lengths, letters, counts, np.nonzero((lengths >= counts) & (lengths >= 4))[0]


def batches(data, rng=None):
    """Swipes of about the same length together. With `rng`: shuffled, and each hand a little off."""
    frames, starts, lengths, letters, counts, usable = data
    order = rng.permutation(usable) if rng is not None else usable
    made = []
    for i in range(0, len(order), BATCH * 50):
        chunk = order[i:i + BATCH * 50]
        chunk = chunk[np.argsort(lengths[chunk] + (rng.uniform(0, 4, len(chunk)) if rng is not None else 0))]
        made += [chunk[j:j + BATCH] for j in range(0, len(chunk), BATCH)]
    if rng is not None: made = [made[i] for i in rng.permutation(len(made)) if len(made[i]) == BATCH]
    for batch in made:
        f = np.zeros((len(batch), math.ceil(lengths[batch].max() / 16) * 16, 3), np.float32)
        for k, i in enumerate(batch): f[k, :lengths[i]] = frames[starts[i]:starts[i] + lengths[i]]
        if rng is not None:
            middle = np.array([4.5, 1.0])
            size, shift = rng.normal(1, 0.03, (len(batch), 1, 2)), rng.normal(0, [0.10, 0.06], (len(batch), 1, 2))
            f[..., :2] = (f[..., :2] - middle) * size + middle + shift + rng.normal(0, 0.02, f[..., :2].shape)
        most = math.ceil(counts[batch].max() / 4) * 4
        yield mx.array(f), mx.array(lengths[batch].astype(np.int32)), mx.array(letters[batch, :most].astype(np.int32)), mx.array(counts[batch])


def loss(net, frames, lengths, letters, counts):
    mask = (mx.arange(frames.shape[1])[None] < lengths[:, None])[..., None].astype(mx.float32)
    # Some swipes carry the wrong word. The cap keeps them from teaching anything.
    return mx.minimum(ctc(net(frames, mask), lengths, letters, counts), 40.0).mean()


def train(net, folder, more=False):
    data, dev = load(folder / "train.npz", *([folder / "more.npz"] if more else [])), load(folder / "dev.npz")
    steps, top, warm = (MORE_STEPS, MORE_RATE, 200) if more else (EPOCHS * len(data[5]) // BATCH, RATE, 500)
    rate = optim.join_schedules([optim.linear_schedule(0, top, warm), optim.cosine_decay(top, steps - warm, top * 0.01)], [warm])
    optimizer, rng = optim.AdamW(rate, weight_decay=0.01), np.random.default_rng(1)
    state, value = [net.state, optimizer.state], nn.value_and_grad(net, loss)

    @functools.partial(mx.compile, inputs=state, outputs=state)
    def step(*batch):
        now, slope = value(net, *batch)
        optimizer.update(net, optim.clip_grad_norm(slope, 1.0)[0])
        return now

    done, since = 0, time.time()
    while done < steps:
        for batch in batches(data, rng):
            now = step(*batch)
            mx.eval(state, now)
            done += 1
            if done % 1000 == 0: print(done, "of", steps, f"loss {float(now):.3f}, {time.time() - since:.0f} s", flush=True)
            if done >= steps: break
    print("dev loss", np.mean([float(loss(net, *b)) for b in batches(dev)]))
    net.save_weights(str(folder / "swipes.safetensors"))


def layers(net):
    """Every array of the net in the order of the file, and how it is turned to stand there."""
    same, turned = (lambda v: v), np.transpose
    def dense(layer): return [(layer, "weight", turned, turned), (layer, "bias", same, same)]
    def norm(layer): return [(layer, "weight", same, same), (layer, "bias", same, same)]
    yield from dense(net.inp)
    for block in net.blocks:
        yield block.dw, "weight", lambda v: v[:, :, 0].T, lambda v: v.T[:, :, None]
        yield block.dw, "bias", same, same
        yield from norm(block.norm) + dense(block.up) + dense(block.down)
    yield from norm(net.norm) + dense(net.out)


def read_back(net):
    numbers, at = np.frombuffer(MODEL.read_bytes(), np.float16, offset=16 + 4 * len(GAPS)).astype(np.float32), 0
    for layer, name, there, back in layers(net):
        shape = there(np.array(layer[name])).shape
        size = math.prod(shape)
        layer[name] = mx.array(np.ascontiguousarray(back(numbers[at:at + size].reshape(shape))))
        at += size
    assert at == len(numbers)


def export(net):
    parts = [there(np.array(layer[name])) for layer, name, there, _ in layers(net)]
    numbers = np.concatenate([p.ravel() for p in parts]).astype(np.float16)
    head = struct.pack(f"<4s{3 + len(GAPS)}I", b"OSWM", 1, WIDTH, len(GAPS), *GAPS)
    MODEL.write_bytes(head + numbers.tobytes())

    # A made-up path with a rest in it, and what comes out for it.
    turn = np.linspace(0, 3.0, 40)
    x, y = 4 + 3 * np.sin(turn), 1 - np.cos(2.2 * turn) * 0.8
    t = np.concatenate([np.arange(20) * 16, 320 + 260 + np.arange(20) * 16]).astype(np.float32)
    frames = np.stack(resample(x, y, t), 1).astype(np.float32)
    chances = np.exp(np.array(net(mx.array(frames)[None], mx.ones((1, len(frames), 1)))))[0]
    check = {"path": np.stack([x, y, t / 1000], 1).round(6).tolist(), "frames": frames.round(5).tolist(), "chances": chances.round(5).tolist()}
    (ROOT / "apps/ios/Tests/Keys/swipe-model-check.json").write_text(json.dumps(check, separators=(",", ":")))


if __name__ == "__main__":
    folder = pathlib.Path(sys.argv[1])
    mx.random.seed(1)
    net = Net()
    print(sum(v.size for _, v in mlx.utils.tree_flatten(net.parameters())), "numbers")
    if "--more" in sys.argv: read_back(net)
    if "--export" in sys.argv: net.load_weights(str(folder / "swipes.safetensors"))
    else: train(net, folder, more="--more" in sys.argv)
    export(net)
