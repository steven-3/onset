# "Write only my voice" on the iPhone: the model and its measurements

`apps/ios/Shared/Speech/OwnVoice` leaves out the words of other people. This folder makes its model and measures it.

## The model

`apps/ios/Model/SpeakerVoice.mlpackage` is [ReDimNet2-B0](https://github.com/PalabraAI/redimnet2) as a Core ML model, 3.6 MB. MIT, see [THIRD_PARTY.md](../../apps/ios/THIRD_PARTY.md). It is in git and in the app, so nothing is downloaded.

```sh
uv venv -p 3.12 .venv
uv pip install -p .venv/bin/python torch==2.7.0 torchaudio==2.7.0 coremltools==9.0 'numpy<2.4' scipy soundfile
git clone https://github.com/PalabraAI/redimnet2 && git -C redimnet2 checkout c5bbe0b76e37df698c403f8844e41304ceab6307
curl -LO https://github.com/PalabraAI/redimnet2/releases/download/v1.0.0/b0-vox2-lm.pt
.venv/bin/python convert.py redimnet2 b0-vox2-lm.pt ../../apps/ios/Model/SpeakerVoice.mlpackage
```

`convert.py` refuses weights with another checksum. The larger models B1 and B2 told people apart no better here.

## Measure

The recordings are mixed from [LibriSpeech dev-clean](https://www.openslr.org/12) (CC BY 4.0), 0.3 GB. They go through the real recognizer of this Mac, faster than speech, and through the code of the app.

```sh
.venv/bin/python clips.py LibriSpeech/dev-clean /tmp/own-voice 16
OWN_VOICE_CLIPS=/tmp/own-voice/clips.json OWN_VOICE_RESULTS=/tmp/own-voice/results.jsonl \
    swift test --package-path ../../apps/ios --filter OwnVoiceBench
python3 score.py /tmp/own-voice/clips.json /tmp/own-voice/results.jsonl
```

The words of the user that are missing or wrong must not become more. That counts before anything else.
