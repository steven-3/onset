#!/usr/bin/env python3
"""Trains the network that tells words that sound the same apart. Needs a Mac with Apple silicon.

    uv run --with mlx --with numpy scripts/sound-alikes/train.py <folder from prepare.py> [minutes]

Goes on from the last run in the folder, if there is one. The shipped network had three runs of
under five minutes on an M4. Each run writes network.bin and words.rs beside sound_alikes.rs; the
layout and the arithmetic are in network.rs, and both must change together.
"""
import functools, json, math, pathlib, re, sys, time

import mlx.core as mx
import mlx.nn as nn
import mlx.optimizers as optim
import mlx.utils
import numpy as np

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "crates/inflect-text/src/smart/sound_alikes"
FOLDER = pathlib.Path(sys.argv[1])
MINUTES = float(sys.argv[2]) if len(sys.argv) > 2 else 4.7
NEAR, FAR, WIDTH, HIDDEN = 6, 16, 64, 256
PLACES, OTHERS, CHANCE = 2048, 512, 4096
MOST = 300_000  # places of one word that are used

vocab = json.load(open(FOLDER / "vocab.json"))
where = {word: at for at, word in enumerate(vocab)}
OPEN, DOT = where["<"], where["."]
group = {}
for line in open(pathlib.Path(__file__).parent / "groups.txt"):
    words = [w for w in line.split() if w in where] if line[0] != "#" else []
    for word in words: group.setdefault(word, set()).update(words)
names = sorted(word for word in group if len(group[word]) > 1)
row = {word: at for at, word in enumerate(names)}
# For each word: the rows of its group, itself first.
most = max(len(group[w]) for w in names)
rows, used = np.zeros((len(vocab), most), np.int32), np.zeros((len(vocab), most), bool)
for word in names:
    own = [row[word]] + sorted(row[w] for w in group[word] - {word})
    rows[where[word], :len(own)], used[where[word], :len(own)] = own, True
AWAY = mx.array([away for away in range(-FAR, FAR + 1) if away])


class Net(nn.Module):
    def __init__(self):
        super().__init__()
        self.vectors = nn.Embedding(len(vocab), WIDTH)
        self.vectors.weight = mx.array(np.load(FOLDER / "vectors.npy"))
        self.first = nn.Linear((2 * NEAR + 2) * WIDTH, HIDDEN)
        self.second = nn.Linear(HIDDEN, len(names))
        # Guessing any word, not only one of a group, teaches the vectors what words mean.
        self.guess, self.bias = nn.Linear(HIDDEN, WIDTH), mx.zeros((len(vocab),))
        self.drop = nn.Dropout(0.1)

    def __call__(self, around):
        v = self.vectors(around) * (around != 0)[..., None]
        near = v[:, FAR - NEAR:FAR + NEAR].reshape(len(around), -1)
        heaps = [0.3 * v[:, :FAR - NEAR].sum(1), 0.3 * v[:, FAR + NEAR:].sum(1)]
        return nn.relu(self.first(self.drop(mx.concatenate([near, *heaps], -1))))


def around(ids, places, cut=0.6):
    """The words around each place, nothing past the text's edges. Often the text is cut to the
    sentence, because a dictation is short."""
    words = ids[places[:, None] + AWAY].astype(mx.int32)
    edge = words == OPEN
    ends = edge | (words == DOT)
    side = lambda what, left: mx.where(what & (AWAY < 0), AWAY, -99).max(1) if left else mx.where(what & (AWAY > 0), AWAY, 98).min(1)
    chance = lambda: mx.random.uniform(shape=(len(places),)) < cut
    low, high = side(edge, True), side(edge, False)
    low = mx.where(chance(), mx.maximum(low, side(ends, True)), low)[:, None]
    high = mx.where(chance(), mx.minimum(high, side(ends, False) + 1), high)[:, None]
    words = mx.where((AWAY == low) | (AWAY == high), OPEN, words)
    return mx.where((AWAY < low) | (AWAY > high), 0, words)


def main():
    text = np.load(FOLDER / "ids.npy")
    count = np.bincount(text, minlength=len(vocab)).astype(np.float64)
    random = np.random.default_rng(int(time.time()))
    part = np.where(used[:, 0], np.minimum(1, MOST / np.maximum(count, 1)), 0).astype(np.float32)
    step = 1 << 24
    places = np.concatenate([(np.nonzero(random.random(len(text[a:a + step]), np.float32) < part[text[a:a + step]])[0] + a).astype(np.uint32)
                             for a in range(0, len(text), step)])
    places = places[(places > FAR) & (places < len(text) - FAR - 1)]
    kept_back = (places // 20_000) % 50 == 7
    test, places = places[kept_back], places[~kept_back]
    # Rare words come up nearly as often as common ones. sound_alikes.rs puts the difference back.
    pick = np.cumsum(count[text[places]] ** -0.9 / part[text[places]])
    pick /= pick[-1]
    share = (count + 1) ** 0.75
    share = np.cumsum(share / share.sum())
    log_share = mx.array(np.log(np.diff(share, prepend=0) * CHANCE).astype(np.float32))
    ids, all_rows, all_used = mx.array(text), mx.array(rows), mx.array(used)

    net = Net()
    last = FOLDER / "network.npz"
    rate = 3e-3
    if last.exists():
        net.load_weights(str(last))
        rate = 2e-3
    optimizer = optim.AdamW(rate, weight_decay=0.01)

    def loss(net, words, right, chance):
        hidden = net(words)
        own = right[:PLACES]
        fits = mx.where(all_used[own], mx.take_along_axis(net.second(hidden[:PLACES]), all_rows[own], 1), -1e9)
        apart = (mx.logsumexp(fits, -1) - fits[:, 0]).mean()
        guess, own = net.guess(hidden[PLACES:]), right[PLACES:]
        wrong = guess @ net.vectors.weight[chance].T + net.bias[chance] - log_share[chance]
        wrong = mx.where(chance[None] == own[:, None], -1e9, wrong)
        fit = (guess * net.vectors.weight[own]).sum(-1) + net.bias[own] - log_share[own]
        return apart + 0.1 * (mx.logaddexp(mx.logsumexp(wrong, -1), fit) - fit).mean(), apart

    state = [net.state, optimizer.state, mx.random.state]
    grad = nn.value_and_grad(net, loss)

    @functools.partial(mx.compile, inputs=state, outputs=state)
    def learn(places, chance):
        (_, apart), change = grad(net, around(ids, places), ids[places].astype(mx.int32), chance)
        optimizer.update(net, optim.clip_grad_norm(change, 1.0)[0])
        return apart

    start, steps, total = time.time(), 0, 0
    while (done := (time.time() - start) / 60 / MINUTES) < 1:
        optimizer.learning_rate = mx.array(rate * min(1, (steps + 1) / 500) * (0.49 * (1 + math.cos(math.pi * done)) + 0.02))
        some = np.concatenate([places[np.searchsorted(pick, random.random(PLACES))], random.integers(FAR + 1, len(text) - FAR - 1, OTHERS)])
        apart = learn(mx.array(some.astype(np.int32)), mx.array(np.searchsorted(share, random.random(CHANCE)).clip(0, len(vocab) - 1).astype(np.int32)))
        mx.eval(state, apart)
        steps, total = steps + 1, total + float(apart)
        if steps % 2000 == 0:
            print(f"{steps} steps, {time.time() - start:.0f} s, loss {total / 2000:.4f}", flush=True)
            total = 0
    net.save_weights(str(last))

    net.eval()
    test = random.permutation(test)[:200_000]
    good = 0
    for a in range(0, len(test), 10_000):
        some = mx.array(test[a:a + 10_000].astype(np.int32))
        own = ids[some].astype(mx.int32)
        fits = mx.where(all_used[own], mx.take_along_axis(net.second(net(around(ids, some))), all_rows[own], 1), -1e9)
        good += int((fits.argmax(-1) == 0).sum())
    print(f"right word in unseen text: {good / len(test):.4f}")
    export(net, count)


def export(net, count):
    def hashed(word):
        value = 0x811C9DC5
        for byte in word.encode(): value = (value ^ byte) * 0x01000193 & 0xFFFFFFFF
        return value

    small = lambda x: np.clip(np.round(x), -127, 127).astype(np.int8).tobytes()
    floats = lambda x: np.asarray(x).astype("<f4").tobytes()
    keys = np.array([hashed(word) for word in vocab], np.uint32)
    assert len(set(keys.tolist())) == len(keys)
    order = np.argsort(keys)
    vectors = np.array(net.vectors.weight)
    vectors[0] = 0
    step = np.quantile(np.abs(vectors), 0.9999) / 127
    first, second = np.array(net.first.weight), np.array(net.second.weight)
    first[:, 2 * NEAR * WIDTH:] *= 0.3
    first_step, second_step = np.abs(first).max(1) / 127, np.abs(second).max(1) / 127
    data = keys[order].astype("<u4").tobytes() + small(vectors[order] / step)
    data += small(first / first_step[:, None]) + floats(first_step * step) + floats(net.first.bias)
    # Onset asks only about the words of swaps.rs, against all that sound like them.
    heard = {word for word, _ in re.findall(r'\("(.+?)", "(.+?)"\)', (OUT / "swaps.rs").read_text())}
    shipped = [word for word in names if any(word in group[other] for other in heard)]
    at = {word: k for k, word in enumerate(shipped)}
    ours = np.array([row[word] for word in shipped])
    data += small((second / second_step[:, None])[ours]) + floats(second_step[ours]) + floats(np.array(net.second.bias)[ours])
    (OUT / "network.bin").write_bytes(data)
    lines = "".join(
        f'    ("{word}", {int(count[where[word]]):_}, &[{", ".join(str(at[w]) for w in sorted(group[word] - {word}) if w in at)}]),\n' for word in shipped)
    (OUT / "words.rs").write_text(
        "//! The words of `swaps.rs` and all that sound like them: how often each stands in the text the network\n"
        "//! learned from, and where the others of its group stand in this list. Written by\n"
        "//! `scripts/sound-alikes/train.py`.\n\n"
        f"pub(super) const WORDS: &[(&str, u32, &[u16])] = &[\n{lines}];\n")
    print(f"network.bin: {len(data):,} bytes, {len(shipped)} words")


if __name__ == "__main__":
    main()
