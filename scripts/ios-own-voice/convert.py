#!/usr/bin/env python3
"""Makes apps/ios/Model/SpeakerVoice.mlpackage from ReDimNet2-B0. README.md says what to install.

    convert.py <clone of PalabraAI/redimnet2> <b0-vox2-lm.pt> <out.mlpackage>

It takes 2 s of sound at 16 kHz and gives 192 numbers of length 1.
"""

import hashlib
import sys

import coremltools as ct
import numpy as np
import torch

WEIGHTS = "4b5a8c00f813ab0d92fc81ea7c504475d8201bed608fb2c6aaba65be723e9c61"


class Voice(torch.nn.Module):
    def __init__(self, network):
        super().__init__()
        self.network = network

    def forward(self, sound):
        voice = self.network(sound)
        return voice / voice.norm(dim=1, keepdim=True)


def main(source, weights, out):
    with open(weights, "rb") as file:
        found = hashlib.sha256(file.read()).hexdigest()
    if found != WEIGHTS:
        sys.exit(f"{weights} is not the file this was made from: {found}")
    sys.path.insert(0, source)
    from redimnet2.redimnet2 import ReDimNet2Wrap

    saved = torch.load(weights, weights_only=True, map_location="cpu")
    network = ReDimNet2Wrap(**saved["model_config"])
    network.load_state_dict(saved["state_dict"])
    voice = Voice(network.eval()).eval()
    sound = torch.randn(1, 32_000) * 0.05
    traced = torch.jit.trace(voice, sound)

    # The spectrum at the front overflows in 16 bits. The network behind it, from its first
    # convolution over a picture, does not.
    in_network = False

    def is_half(operation):
        nonlocal in_network
        in_network = in_network or (operation.op_type == "conv" and operation.x.rank == 4)
        return in_network

    model = ct.convert(
        traced,
        inputs=[ct.TensorType(name="sound", shape=sound.shape, dtype=np.float32)],
        outputs=[ct.TensorType(name="voice", dtype=np.float32)],
        minimum_deployment_target=ct.target.iOS18,
        compute_units=ct.ComputeUnit.CPU_ONLY,
        compute_precision=ct.transform.FP16ComputePrecision(op_selector=is_half),
    )
    model.license = "MIT, Copyright (c) 2026 Palabra.ai"
    model.save(out)
    with torch.no_grad():
        wanted = voice(sound)[0].numpy()
    print("likeness to the original:", float(model.predict({"sound": sound.numpy()})["voice"][0] @ wanted))


if __name__ == "__main__":
    main(*sys.argv[1:4])
