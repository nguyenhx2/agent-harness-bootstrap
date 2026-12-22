"""Rebuild the last English line from the recording itself. No API call.

The recorded line ends on a spoken "harness dash boot..." that trails off, and the approval covered no
second take. So its ending is replaced by the same words from line 4 of the same recording, "Harness
Bootstrap", where the voice says them whole. The raw recording stays as it came.

    py -3.13 scripts/assemble-line.py

Writes audio/narration.en.start.flac and the note about it in audio/ASSETS.json, which
build-timing.mjs reads. A new recording rewrites that entry, and the assembled line goes with it.
"""
import json
import pathlib
import subprocess

import numpy as np

AUDIO = pathlib.Path(__file__).resolve().parent.parent / "audio"
SR = 44100
SRC = AUDIO / "narration.en.mp3"
OUT = AUDIO / "narration.en.start.flac"
FADE = 0.012
LEAD = 0.04  # room tone before the first word
TAIL = 0.12  # and after the last
PAUSE = 0.12  # between "run" and the name: a name set apart, not a stop

raw = subprocess.run(["ffmpeg", "-v", "error", "-i", str(SRC), "-ac", "1", "-ar", str(SR), "-f", "f32le", "-"],
                     capture_output=True, check=True).stdout
x = np.frombuffer(raw, np.float32).astype(np.float64)
align = json.loads((AUDIO / "narration.en.alignment.json").read_text(encoding="utf-8"))["alignment"]
said, starts = "".join(align["characters"]), align["character_start_times_seconds"]


def db(s):
    return 20 * np.log10(np.sqrt((s * s).mean()) + 1e-9)


def level(t):
    return db(x[int((t - 0.006) * SR):int((t + 0.006) * SR)])


def quietest(a, b):
    return float(min(np.arange(a, b, 0.002), key=level))


def edge(t, step, floor=-42.0):
    """From a quiet point, the first moment in the given direction that is speech."""
    while level(t) < floor:
        t += step
    return t


def speech(s):
    """Loudness of the voiced part: the 20 ms windows within 12 dB of the loudest."""
    n = int(0.02 * SR)
    w = [db(s[i:i + n]) for i in range(0, len(s) - n, n)]
    return float(np.mean([v for v in w if v > max(w) - 12]))


# "Install the plugin, open your repository, and run": from the pause before it to the pause after it.
line = starts[said.index("Install the plugin")]
head = edge(quietest(line - 0.12, line + 0.05), 0.002) - LEAD
name = starts[said.rindex("harness-bootstrap")]
# The dip between "run" and the recorded name. The longer pause just before it comes before "and".
stop = quietest(name - 0.02, name + 0.12)

good = starts[said.index("Harness Bootstrap")]
a = quietest(good - 0.05, good + 0.08)
b_at = starts[said.index(" builds")]
b = quietest(b_at - 0.02, b_at + 0.12)
part = x[int(a * SR):int(b * SR)].copy()
gain = speech(x[int(name * SR):int((name + 0.75) * SR)]) - speech(part)
part *= 10 ** (gain / 20)

# The quietest 60 ms between two lines is the room; mirrored, it loops without a seam.
n = int(0.06 * SR)
between = starts[said.index("Don't just tell")]
at = min(range(int((between - 0.5) * SR), int((between + 0.1) * SR), 64), key=lambda i: db(x[i:i + n]))
room = np.concatenate([x[at:at + n], x[at:at + n][::-1]])

first = x[int(head * SR):int(stop * SR)].copy()
f = int(FADE * SR)
up = np.sin(np.linspace(0, np.pi / 2, f)) ** 2
tail_a = stop - edge(stop, -0.002)
head_b = edge(a, 0.002) - a
quiet = max(0.0, PAUSE - tail_a - head_b)
total = len(first) + int(quiet * SR) + len(part) + int(TAIL * SR)
voice, on = np.zeros(total), np.zeros(total)
for piece, pos in ((first, 0), (part, len(first) + int(quiet * SR))):
    env = np.ones(len(piece))
    env[:f], env[-f:] = up, up[::-1]
    voice[pos:pos + len(piece)] += piece * env
    on[pos:pos + len(piece)] += env
bed = np.tile(room, total // len(room) + 1)[:total]
y = voice + bed * (1 - np.clip(on, 0, 1))
y[:f] *= up
y[-f:] *= up[::-1]

subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ar", str(SR), "-ac", "1", "-i", "-",
                "-map_metadata", "-1", "-fflags", "+bitexact", "-flags:a", "+bitexact", "-sample_fmt", "s16", str(OUT)],
               input=y.astype(np.float32).tobytes(), check=True)
path = AUDIO / "ASSETS.json"
assets = json.loads(path.read_text(encoding="utf-8"))
assets["narration"]["en"]["assembled"] = {
    "line": 13,
    "file": OUT.name,
    "why": "the recorded ending says \"harness dash boot...\" and trails off; no second take was made",
    "how": "scripts/assemble-line.py: the line up to \"and run\", then \"Harness Bootstrap\" from line 4 of the same "
           "recording, matched in level, over the recording's own room tone",
    "from_seconds": [[round(head, 3), round(stop, 3)], [round(a, 3), round(b, 3)]],
    "gain_db": round(gain, 2),
    "margins": {"lead": LEAD, "tail": TAIL},
}
path.write_text(json.dumps(assets, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
print(f"  assembled  {OUT.name}: {total / SR:.2f}s, pause before the name {PAUSE:.2f}s, name {gain:+.2f} dB, "
      f"room {db(room):.0f} dB, join {len(first) / SR:.3f}s and {len(first) / SR + quiet:.3f}s")
