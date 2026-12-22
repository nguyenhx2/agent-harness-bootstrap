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

# Harmony, pulse positions in eighths, kick positions in quarters.
PARTS = {
    "stop": ((OPEN, OPEN, BB, ASUS), (0, 5), ()),
    "build": ((DM, BB, F, C), (0, 3, 6), (0,)),
    "work": ((DM, C, BB, C), (0, 2, 3, 5, 6), (0, 2)),
    "graph": ((BB, F, C, DM), (0, 3, 4, 6), (0, 2.5)),
    "score": ((GM, DM, BB, ASUS, DM, F), (0, 3, 6), (0, 2)),
    "update": ((BB, C, DM, F), (0, 3, 5), (0,)),
    "again": ((OPEN, BB, ASUS), (0, 5), ()),
    "start": ((DM, BB, F, C), (0, 2, 3, 5, 7), (0, 2)),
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
    section, first = "stop", 0
    for bar in range(int(np.ceil(end / BAR))):
        if bar in sections:
            section, first = sections[bar], bar
        chords, steps, kicks = PARTS[section]
        index = bar - first
        root, notes = chords[index % len(chords)]
        at = bar * BAR
        level = .58 if section in ("stop", "again") else 1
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
    t = timebase(1.2)
    for side in (-1, 1):
        rise = t / 1.2
        sweep = (1 - rise) * air(rng, t, 4100, 5300)
        sweep += rise * air(rng, t, 6500, 9900)
        sweep *= rise ** 2
        for blow in ("hit", "strike"):
            place(dry, b[blow] - 1.2, sweep * envelope(t, .1, .004), .028, side)
        u = timebase(.54)
        place(bus, b["pass"], air(rng, u, 4800, 7500) * envelope(u, .19, .35),
              .012, side)

    thump = drop(.55, 125, 45, 19, 7.8)
    t = timebase(.19)
    metal = sum(np.sin(TAU * f * t) for f in (827, 4583, 6247, 7919))
    metal *= envelope(t, .0008, .05) * np.exp(-32 * t)
    for at, gain in ((b["hit"], 1), (b["node"], 10 ** (-10 / 20)), (b["strike"], .8)):
        place(dry, at, thump, .55 * gain)
        place(dry, at, metal, .078 * gain)

    def click(at, hz, gain, pan=0):
        place(dry, at, drop(.055, hz * 1.7, hz, 155, 86), gain, pan)

    for i in range(2):
        click(b["exit"] + i * .105, 280 - i * 54, .102)
        click(b["lock"] + i * .045, 640 - i * 210, .125, .3 * (2 * i - 1))
        play(b["review"] + i * .22, 57 + i * 5, "pulse", .46, .09)
    for i in range(3):
        click(b["verify"] + i * .35, 830, .073)
        click(b["write"] + i * .12, 490, .052)

    for name, duration in (("title", 1.65), ("seal", b["end"] - b["seal"])):
        t = timebase(max(.1, duration))
        swell = envelope(t, duration * .84, min(.42, duration * .25))
        for i, note in enumerate((50, 57, 65, 69)):
            sound = tone(note, "pad", duration + .6, i - 2)[:len(t)]
            place(bus, b[name], sound * swell, .067, (i - 1.5) * .36)

    t = timebase(.6)
    chirp = np.sin(TAU * (320 * t + 440 * t**2))
    place(bus, b["scan"], chirp * envelope(t, .07, .14), .038)
    for name in ("fix", "fix2"):
        place(bus, b[name], drop(.21, 760, 294, 14, 11), .097)

    def motif(name, notes, spacing, gain, voice="bell", length=.72):
        for i, note in enumerate(notes):
            pan = (i / max(1, len(notes) - 1) - .5) * .48
            play(b[name] + i * spacing, note, voice, length, gain, pan)

    for name in ("approve", "install"):
        motif(name, (62, 69), .16, .105, "warm", 1.05)
    motif("merge", (65, 74), .18, .113, "warm", 1.2)
    motif("run", (57, 62), .135, .085, "warm", .92)
    motif("write", (74, 77, 81), .12, .115, "pulse", .24)
    motif("light", (62, 65, 67, 69, 72, 74, 77), .2, .07)
    click(b["select"], 530, .095)
    play(b["select"], 81, "bell", .85, .15)
    motif("check1", (74, 81), .17, .13)
    motif("check2", (77, 81, 84), .18, .165, "ring", 2.5)
    place(bus, b["back"], tone(74, "bell", .56)[::-1], .113, -.21)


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

    # Gate the room return too. Only the dry signature survives the cut.
    hit = samples(timing["beats"]["hit"])
    lo = max(0, hit - samples(.009))
    hi = min(len(bus), hit + samples(.57))
    t = (np.arange(lo, hi) - hit) / RATE
    bus[lo:hi] *= (ease(-t / .009) + ease((t - .35) / .22))[:, None]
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
    bus *= 32767 * target / np.tanh(drive)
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
