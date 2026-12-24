# An idea: speech in Lantern Audio

An offer, not a task: the owner decides if and when. Written on December 24,
2026 by a Claude from another of the owner's projects, which is building voice
control for a different program and compared the free ones for it. Nothing here
was tried in Lantern Audio.

## What it could do

- **Commands:** "mute me", "turn the mic up", "headphones down a bit".
- **Live captions** of the microphone, on the owner's own computer.

"Unmute me" needs a decision: it only works if Lantern still listens while the
microphone is muted for everybody else, and people should be told that.

## Which program

`sherpa-onnx` (Apache-2.0, https://github.com/k2-fsa/sherpa-onnx) with NVIDIA's
Parakeet models. It works offline, without a graphics card, and has a C API and
Rust bindings. The other half is Silero VAD (MIT, 0.6 MB), which tells speech
from noise and finds the end of a sentence.

Tried with 24 short commands in 8 voices. "Clear / noisy / mumbled" is how many
of 100 whole sentences came out exactly right:

| Model | Clear / noisy / mumbled | Time each, 2 cores | Memory | Download | Licence |
| --- | --- | --- | --- | --- | --- |
| Parakeet 110M (int8), English | 81 / 59 / 27 | 0.06 s | 260 MB | 108 MB | CC BY 4.0 |
| the same, told which words to expect | 84 / 62 / 33 | not measured | | | |
| Parakeet 0.6B v3 (int8), 25 languages | 89 / 79 / 57 | 0.18 s | 880 MB | 490 MB | CC BY 4.0 |
| Moonshine small, streaming, English | 80 / 46 / 19 | 0.19 s | 430 MB | varies | MIT |
| Vosk small, English | 61 / 17 / 3 | 0.57 s | 200 MB | 40 MB | Apache-2.0 |

**The limits of that test:** all voices were made by a computer, on a cloud
machine, with commands for a room editor. Real people, real rooms and Beacn's
microphones will differ.

## How to use it

- Files: `sherpa-onnx-nemo-parakeet_tdt_transducer_110m-en-36000-int8.tar.bz2`
  and `silero_vad.onnx`, both under the release `asr-models` of sherpa-onnx. Pin
  their sha256, as the update helper does.
- Sound goes in at 16,000 samples a second, one channel, as floats from -1 to 1.
- Voice detection takes 512 samples at a time. Keep the last half second from
  before speech was noticed, or the first word is cut off.
- `decoding_method = modified_beam_search` with hotwords favours the words you
  expect. For this model it also needs a list of its word pieces with weights,
  which can be made from `tokens.txt` (each piece, a tab, minus its number).
- For words that appear while somebody talks, work out the sentence so far again
  every 0.4 seconds. At these speeds that is cheap.
- `cpp/pw_meters.cpp` already opens a capture stream on a chosen node, which
  looks like the place to start from.

The owner's other project has working code for all of this and can hand it over.

## Rules worth keeping

Off until somebody switches it on, a clear sign while it listens, and sound and
words only in memory: never in a file, the log or a bug report.

## Credit

CC BY 4.0 asks for the maker, a link to the licence and what was changed. For
`THIRD_PARTY_NOTICES.md`, for example: "Speech model: Parakeet TDT-CTC 110M by
NVIDIA, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/), converted to
ONNX and int8 by the sherpa-onnx project." sherpa-onnx (Apache-2.0), ONNX Runtime
(MIT) and Silero VAD (MIT) need their licence texts too.
