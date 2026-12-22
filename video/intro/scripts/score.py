"""Render the instrumental bed and picture cues from the narration timing."""

import argparse
import json
from pathlib import Path
import wave

import numpy as np


ROOT = Path(__file__).resolve().parents[1]
RATE = 48000
BEAT = 60 / 120
BAR = 4 * BEAT
TAU = 2 * np.pi


def samples(seconds):
    return round(seconds * RATE)


def timebase(duration):
    # Keep oscillator phase in double precision even on the long swells.
    return np.arange(samples(duration)) / RATE


def ease(x):
    x = np.clip(x, 0, 1)
    return x * x * (3 - 2 * x)


def envelope(t, attack, release):
    return ease(t / attack) * ease((t[-1] - t) / release)


def place(bus, at, sound, gain=1, pan=0):
    # A pre-roll may cross zero and a release may cross the picture cut.
    start = samples(at)
    lo, hi = max(0, start), min(len(bus), start + len(sound))
    if hi > lo:
        part = sound[lo - start:hi - start]
        bus[lo:hi, 0] += part * (gain * np.sqrt(1 - pan))
        bus[lo:hi, 1] += part * (gain * np.sqrt(1 + pan))


# Keep the upper voices close together so the bass can change underneath
# sustained common tones. The opening withholds the third.
OPEN = (38, (50, 57, 64, 69))
DM = (38, (53, 57, 62, 64))
BB = (34, (53, 57, 60, 62))
F = (41, (53, 57, 60, 67))
C = (36, (52, 55, 60, 62))
GM = (31, (50, 53, 58, 65))
ASUS = (33, (52, 55, 57, 62))

# Per scene: harmony, pulse positions in eighths, kick positions in quarters, level. One low note
# with the horse; a light pulse while the spec is written; the question left open; a working rhythm
# from the measuring on; the full theme only once the plan is approved.
PARTS = {
    "horse": ((OPEN, BB), (), (), .8),
    "spec": ((DM, BB, F, C), (0, 5), (), .8),
    "gap": ((GM, ASUS), (0,), (), .6),
    "measure": ((DM, BB, F, C), (0, 3, 6), (0,), .9),
    "fit": ((BB, C, DM, F), (0, 3, 5, 6), (0,), .95),
    "parts": ((DM, BB, F, C), (0, 3, 6), (0, 2), .95),
    "plan": ((GM, ASUS), (0, 5), (), .7),
    "inside": ((DM, F, BB, C), (0, 2, 3, 5, 6), (0, 2), 1),
    "guard": ((DM, F, BB, C), (0, 2, 3, 5, 6), (0, 2), 1),
    "review": ((BB, C, DM, F), (0, 3, 5, 6), (0, 2), 1),
    "run": ((BB, F, C, DM), (0, 2, 3, 5, 7), (0, 2), 1.1),
    "end": ((BB, C, DM), (0, 3), (0,), .9),
}

# Attack, release, exponential decay rate, nominal low-pass corner.
VOICES = {
    "pad": (.39, .54, .14, 540),
    "bass": (.025, .19, .48, 155),
    "pulse": (.008, .09, 8, 720),
    "bell": (.006, .17, 4.6, 960),
    "warm": (.038, .32, 2.6, 690),
    "ring": (.025, .7, 1.45, 860),
}


def tone(note, voice, duration, cents=0):
    attack, release, decay, cutoff = VOICES[voice]
    t = timebase(duration)
    hz = 440 * 2 ** ((note - 69 + cents / 100) / 12)
    phase = TAU * hz * t
    if voice == "pad":
        phase += .23 * np.sin(TAU * .37 * t + note)
    out = np.zeros_like(t)
    # Filter the partials directly. Faster overtone decay closes the filter
    # after the attack without putting a resonant edge under the voice.
    for h, weight in enumerate((1, .32, .17, .09, .055), 1):
        level = weight / np.sqrt(1 + (h * hz / cutoff) ** 4)
        if level > .002:
            out += level * np.sin(h * phase) * np.exp(-decay * (h - 1) * t)
    return (out * envelope(t, attack, release) * np.exp(-decay * t)).astype("f4")


def drop(duration, high, low, speed, decay):
    t = timebase(duration)
    # Integrate the pitch curve so the transient lands at the intended pitch.
    cycles = low * t - (high - low) * np.expm1(-speed * t) / speed
    return np.sin(TAU * cycles) * envelope(t, .002, .06) * np.exp(-decay * t)


def arrange(bus, timing, play):
    end = timing["beats"]["end"]
    sections = {int(s["start"] / BAR + .5): s["id"] for s in timing["scenes"]}
    kick = drop(.36, 96, 49, 35, 12)
    section, first = "horse", 0
    for bar in range(int(np.ceil(end / BAR))):
        if bar in sections:
            section, first = sections[bar], bar
        chords, steps, kicks, level = PARTS[section]
        index = bar - first
        root, notes = chords[index % len(chords)]
        at = bar * BAR
        for i, note in enumerate(notes):
            play(at, note, "pad", 2.58, .043 * level, (i - 1.5) * .25)
        play(at, root, "bass", 1.97, .103 * level)
        for beat in kicks:
            place(bus, at + beat * BEAT, kick, .13 if beat == 0 else .09)
        for j, step in enumerate(steps):
            degree = ((1, 3, 2, 0, 2) if index % 2 else (0, 2, 1, 3, 1))[j]
            play(at + step * BEAT / 2, notes[degree], "pulse", .42,
                 level * (.072 if j == 0 else .052), (-1) ** j * .26)

    # Clear the rhythm before the unmetered final downbeat.
    stop = min(len(bus), samples(end))
    lo = max(0, stop - samples(.48))
    bus[lo:stop] *= ease(np.linspace(1, 0, stop - lo))[:, None]
    bus[stop:] = 0
    tail = max(1., timing["total"] - end)
    play(end, 38, "bass", tail, .14)
    for i, note in enumerate((50, 57, 62, 65, 69, 76)):
        play(end, note, "pad", tail, .052, (i - 2.5) * .19)
    play(end, 74, "ring", tail, .102)


def air(rng, t, low, high):
    # Keep the noise above the speech band and roll off the brittle top.
    noise = rng.standard_normal(len(t))
    bins = np.fft.rfftfreq(len(t), 1 / RATE)
    band = ease((bins - low) / 450) / np.sqrt(1 + (bins / high) ** 8)
    y = np.fft.irfft(np.fft.rfft(noise) * band, n=len(t))
    return y / np.std(y)


def effects(bus, dry, b, play, rng):
    def swell(at, duration, low, high, gain):
        t = timebase(duration)
        rise = t / duration
        for side in (-1, 1):
            sweep = (1 - rise) * air(rng, t, low, low * 1.3) + rise * air(rng, t, high, high * 1.4)
            place(bus, at, sweep * rise ** 1.6 * envelope(t, .1, .12), gain, side * .8)

    def click(at, hz, gain, pan=0):
        place(dry, at, drop(.055, hz * 1.7, hz, 155, 86), gain, pan)

    def motif(at, notes, spacing, gain, voice="bell", length=.72):
        for i, note in enumerate(notes):
            pan = (i / max(1, len(notes) - 1) - .5) * .48
            play(at + i * spacing, note, voice, length, gain, pan)

    def touch(at, gain, pan=0):
        # The harness: soft metal, the only sound it has wherever a part of it closes.
        t = timebase(.9)
        ring = sum(np.sin(TAU * f * t) * np.exp(-d * t) / n
                   for n, (f, d) in enumerate(((587.3, 5), (1318.5, 7), (2217, 11), (3520, 16)), 1))
        place(bus, at, ring * envelope(t, .003, .3), gain, pan)

    # A low note, then the light on the rein.
    play(.05, 26, "bass", 3.2, .2)
    swell(b["rein"], b["frame"] - b["rein"], 3600, 6200, .012)
    touch(b["rein"], .045, .3)
    touch(b["frame"], .06, -.3)
    motif(b["frame"], (62, 69, 74), .22, .085, "ring", 1.8)
    swell(b["sources"] - .5, 1.3, 2800, 4800, .011)

    # Lines falling into place, then the page read by two readers.
    for i in range(9):
        click(b["align"] + .35 + .07 * i, 520 + 46 * i, .034, (i % 3 - 1) * .4)
    motif(b["readers"], (69, 74), .2, .085, "warm", 1.1)

    # A question hangs on a second and a fourth; the answer resolves it.
    motif(b["probe"], (64, 67), .3, .07, "ring", 1.6)
    motif(b["flag"], (64, 70), .16, .09, "ring", 1.8)
    motif(b["answer"], (65, 69, 74), .13, .11, "warm", 1.6)
    click(b["answer"] + .55, 640, .07)

    # Measuring, and the shape it leaves.
    duration = b["outline"] - b["scan"]
    t = timebase(duration)
    tone_ = np.sin(TAU * (196 * t + 60 * t ** 2 / duration))
    place(bus, b["scan"], tone_ * envelope(t, .25, .4), .03)
    for i in range(int(duration / .17)):
        click(b["scan"] + i * .17, 760, .018, -.6 + 1.2 * i * .17 / duration)
    for i in range(2):
        click(b["outline"] + .3 + .2 * i, 430, .07, .3)
    for name, note in (("code", 62), ("research", 65), ("strategy", 67), ("docs", 69), ("settle", 62)):
        click(b[name], 470, .066)
        play(b[name], note, "warm", .8, .07)

    for i, name in enumerate(("rules", "hooks", "board")):
        click(b[name], 300, .13, (i - 1) * .4)
        touch(b[name], .05, (i - 1) * .4)
    click(b["plan"], 560, .05)

    # One press, a warm chord, and the parts turn solid behind it.
    click(b["approve"], 420, .15)
    motif(b["approve"] + .04, (57, 62, 65, 69), .05, .1, "warm", 2.2)
    motif(b["approve"] + .3, (74, 77, 81), .14, .075, "ring", 2)
    touch(b["approve"] + .25, .06)

    motif(b["module"] + .4, (74, 81), .14, .08)
    # Refused: short and low, and the music does not stop for it.
    swell(b["launch"], b["hit"] - b["launch"], 3400, 5600, .011)
    place(dry, b["hit"], drop(.32, 112, 46, 24, 12), .36)
    t = timebase(.16)
    metal = sum(np.sin(TAU * f * t) for f in (827, 3583, 5247))
    place(dry, b["hit"], metal * envelope(t, .0008, .05) * np.exp(-34 * t), .036)

    for i in range(4):
        click(b["read"] + .5 + i * (b["passed"] - b["read"] - .7) / 4, 690, .024, .2)
    motif(b["passed"], (69, 74), .12, .085, "bell", .9)
    click(b["merge"], 420, .15)
    swell(b["merge"] + .1, .85, 3000, 6400, .012)
    motif(b["merge"] + .95, (62, 69, 74, 77, 81), .07, .1, "warm", 2)
    touch(b["merge"] + .95, .06, .4)

    motif(b["graph"] + .4, (62, 65, 69, 72, 74, 77), .16, .055)
    swell(b["back"], 2.3, 2600, 6000, .016)
    motif(b["back"] + 1.5, (62, 69, 74, 81), .2, .09, "ring", 2.4)
    touch(b["title"] + .9, .055, -.3)
    for i in range(2):
        click(b["commands"] + .16 * i, 500, .06, -.3)


def room(bus, rng):
    # Overlap-add keeps the transforms small even with a longer narration.
    block = 65536
    size = 2 * block
    t = timebase(.94)
    send = bus.mean(axis=1)
    for channel in range(2):
        ir = rng.standard_normal(len(t)) * np.exp(-7.6 * t) * ease((t - .014) / .03)
        ir = np.convolve(ir, np.hanning(25), mode="same")
        ir *= .15 / np.linalg.norm(ir)
        for delay, gain in ((.021, .072), (.039, -.053), (.061, .04)):
            ir[samples(delay + channel * .006)] += gain
        response = np.fft.rfft(ir.astype("f4"), n=size)
        for start in range(0, len(bus), block):
            spectrum = np.fft.rfft(send[start:start + block], n=size)
            wet = np.fft.irfft(spectrum * response, n=size)
            dest = bus[start:start + size, channel]
            dest += wet[:len(dest)]


def render(lang):
    timing = json.loads((ROOT / "data" / f"timing.{lang}.json").read_text(encoding="utf-8"))
    rng = np.random.default_rng(120)
    bus = np.zeros((int(np.ceil(timing["total"] * RATE)), 2), dtype="f4")
    dry = np.zeros_like(bus)
    cache = {}

    def play(at, note, voice, duration, gain, pan=0):
        # Keep the low end centered and spread only the upper oscillators.
        spread = {"pad": 5, "warm": 3, "ring": 3, "pulse": 2}.get(voice, 0)
        for side in ((-1, 1) if spread else (0,)):
            key = note, voice, duration, side * spread
            if key not in cache:
                cache[key] = tone(*key)
            place(bus, at, cache[key], gain * (.56 if spread else 1), pan + side * .46)

    arrange(bus, timing, play)
    effects(bus, dry, timing["beats"], play, rng)
    room(bus, rng)

    bus += dry
    fade = min(len(bus), samples(.42))
    bus[-fade:] *= ease(np.linspace(1, 0, fade))[:, None]

    # Aim for roughly -22 dB RMS per channel before stereo summation.
    # Adjust drive to the crest factor so both edits retain the same impact.
    peak = float(np.max(np.abs(bus)))
    target = 10 ** (-3 / 20)
    low, high = .01, 6.
    probe = bus[::16] / peak
    for _ in range(12):
        drive = (low + high) / 2
        test = np.tanh(probe * drive) * (target / np.tanh(drive))
        if np.mean(test * test) < .078 ** 2:
            low = drive
        else:
            high = drive
    bus *= drive / peak
    np.tanh(bus, out=bus)
    # How far the whole score sits below that, in dB: more under the Japanese voice, which speaks
    # more softly (measure-mix.mjs is the check).
    under = 10 ** ({"en": -1, "ja": -3}[lang] / 20)
    bus *= 32767 * under * target / np.tanh(drive)
    path = ROOT / "audio" / f"score.{lang}.wav"
    path.parent.mkdir(exist_ok=True)
    with wave.open(str(path), "wb") as wav:
        wav.setparams((2, 2, RATE, len(bus), "NONE", "not compressed"))
        wav.writeframes(np.rint(bus).astype("<i2").tobytes())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lang", nargs="?", choices=("en", "ja"))
    language = parser.parse_args().lang
    for lang in ([language] if language else ["en", "ja"]):
        render(lang)
