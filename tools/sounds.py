"""Makes the sound sets in crates/core/assets/sounds. Needs nothing but Python.

    python tools/sounds.py AKX KENNEY

AKX     a folder with the sounds of https://github.com/akx/Notifications (db184d3) as 16-bit WAV.
        Some of them come as OGG only and have to be decoded first.
KENNEY  addons/kenney_interface_sounds of https://github.com/Calinou/kenney-interface-sounds (4596a49).

Each sound is trimmed, brought to the loudness that Windows' own sounds have, and saved as mono.
What is taken may be changed and passed on by anybody, see THIRD_PARTY_LICENSES.md.
"""
import array, math, pathlib, struct, sys

RATE = 44100
OUT = pathlib.Path(__file__).parent.parent / "crates/core/assets/sounds"

# What is played: (file, seconds from the beginning, pitch). The last number is how long it is with its silence,
# for those that Windows plays again and again.
CALM = {
    "notification": [("Calm", 0, 1)],
    "message": [("Information_Block", 0, 1)],
    "mail": [("Koto", 0, 1)],
    "reminder": [("Cloud", 0, 1)],
    "alarm": [("Enharpment", 0, 1), 3.0],
    "call": [("Reverie", 0, 1), 7.0],
    "info": [("Glass", 0, 1)],
    "warning": [("PizzaBox", 0, 1)],
    "error": [("Glass", 0, 0.5)],
    "question": [("Chord", 0, 1)],
    "device-in": [("Chord2", 0, 1)],
    "device-out": [("Doorbell", 0, 1)],
    "device-failed": [("Modular", 0, 1)],
    "battery-low": [("Chord2_Rev", 0, 1)],
    "battery-empty": [("Ponderous", 0, 1)],
    "admin": [("Flit_Flute", 0, 1)],
}
CRYSTAL = {
    "notification": [("confirmation_002", 0, 1)],
    "message": [("glass_006", 0, 0.6), ("glass_006", 0.12, 0.8)],
    "mail": [("glass_001", 0, 0.75), ("glass_001", 0.14, 1)],
    "reminder": [("confirmation_001", 0, 1)],
    "alarm": [("confirmation_004", 0, 1), ("confirmation_004", 0.55, 1), 2.2],
    "call": [("confirmation_002", 0, 0.75), ("confirmation_002", 0.6, 1), 3.2],
    "info": [("glass_006", 0, 0.75)],
    "warning": [("question_002", 0, 1)],
    "error": [("question_004", 0, 1)],
    "question": [("question_003", 0, 0.5)],
    "device-in": [("maximize_006", 0, 1)],
    "device-out": [("minimize_006", 0, 1)],
    "device-failed": [("error_007", 0, 1)],
    "battery-low": [("minimize_005", 0, 0.75)],
    "battery-empty": [("question_004", 0, 1), ("question_004", 0.4, 0.84)],
    "admin": [("glass_001", 0, 0.5)],
}
MINIMAL = {
    "notification": [("drop_004", 0, 1)],
    "message": [("drop_002", 0, 1)],
    "mail": [("pluck_002", 0, 1)],
    "reminder": [("drop_003", 0, 1), ("drop_003", 0.16, 1.26)],
    "alarm": [("drop_003", 0, 1), ("drop_003", 0.15, 1), ("drop_003", 0.3, 1.26), 1.4],
    "call": [("pluck_002", 0, 0.75), ("pluck_002", 0.18, 1), ("pluck_002", 0.36, 0.75), 2.4],
    "info": [("drop_003", 0, 1)],
    "warning": [("bong_001", 0, 1.5), ("bong_001", 0.13, 1.5)],
    "error": [("bong_001", 0, 1), ("bong_001", 0.13, 0.8)],
    "question": [("pluck_001", 0, 0.6), ("pluck_001", 0.12, 0.8)],
    "device-in": [("maximize_008", 0, 1)],
    "device-out": [("minimize_008", 0, 1)],
    "device-failed": [("bong_001", 0, 0.8)],
    "battery-low": [("bong_001", 0, 1.5), ("bong_001", 0.16, 1.2)],
    "battery-empty": [("bong_001", 0, 1.5), ("bong_001", 0.16, 1.2), ("bong_001", 0.32, 0.9)],
    "admin": [("pluck_002", 0, 0.6)],
}
# In decibels, over the part that can be heard.
LOUD = {"alarm": -23, "call": -24, "warning": -25, "error": -25, "battery-empty": -24}


def load(path):
    b = path.read_bytes()
    at, fmt, data = 12, None, b""
    while at + 8 <= len(b):
        kind, n = b[at : at + 4], struct.unpack("<I", b[at + 4 : at + 8])[0]
        if kind == b"fmt ":
            fmt = struct.unpack("<HHIIHH", b[at + 8 : at + 24])
        if kind == b"data":
            data = b[at + 8 : at + 8 + n]
        at += 8 + n + (n & 1)
    assert fmt[5] == 16 and fmt[2] == RATE, f"{path}: 16 bit and {RATE} Hz are needed"
    v, ch = array.array("h", data[: len(data) // 2 * 2]), fmt[1]
    return [sum(v[i : i + ch]) / ch / 32768 for i in range(0, len(v) // ch * ch, ch)]


def pitched(x, by):
    if by == 1:
        return x
    n = int((len(x) - 1) / by)
    return [x[int(i * by)] * (1 - i * by % 1) + x[int(i * by) + 1] * (i * by % 1) for i in range(n)]


def heard(x, under=0.03):
    top = max(map(abs, x))
    live = [i for i, s in enumerate(x) if abs(s) > top * under]
    return live[0], live[-1] + 1


def make(name, spec, folder, quiet):
    long = spec[-1] if isinstance(spec[-1], (int, float)) else None
    mix = []
    for file, at, by in (s for s in spec if isinstance(s, tuple)):
        x = pitched(load(folder / f"{file}.wav"), by)
        x = x[heard(x, 0.002)[0] :]
        at = int(at * RATE)
        mix += [0.0] * (at + len(x) - len(mix))
        for i, s in enumerate(x):
            mix[at + i] += s
    a, z = heard(mix)
    loud = math.sqrt(sum(s * s for s in mix[a:z]) / (z - a))
    gain = min(10 ** ((LOUD.get(name, -26) - quiet) / 20) / loud, 0.5 / max(map(abs, mix)))
    # The end is cut where nobody hears it any more, and faded so that it does not click.
    mix = mix[: min(heard(mix, 0.004)[1] + RATE // 50, int((long or 2.4) * RATE))]
    fade, tail = RATE // 500, min(len(mix) // 4, RATE // 12)
    for i in range(fade):
        mix[i] *= i / fade
    for i in range(tail):
        mix[-1 - i] *= i / tail
    rate = RATE
    if long:
        mix += [0.0] * (int(long * RATE) - len(mix))
        # Long ones do not need the highest tones.
        mix = [(mix[max(i - 1, 0)] + 2 * mix[i] + mix[min(i + 1, len(mix) - 1)]) / 4 for i in range(0, len(mix), 2)]
        rate //= 2
    pcm = array.array("h", (round(max(-1, min(1, s * gain)) * 32767) for s in mix)).tobytes()
    head = struct.pack("<4sI4s4sIHHIIHH4sI", b"RIFF", 36 + len(pcm), b"WAVE", b"fmt ", 16, 1, 1, rate, rate * 2, 2, 16, b"data", len(pcm))
    return head + pcm


def main(akx, kenney):
    total = 0
    for name, sounds, folder, quiet in [("calm", CALM, akx, 0), ("crystal", CRYSTAL, kenney, 1), ("minimal", MINIMAL, kenney, 0)]:
        (OUT / name).mkdir(parents=True, exist_ok=True)
        for event, spec in sounds.items():
            b = make(event, spec, pathlib.Path(folder), quiet)
            (OUT / name / f"{event}.wav").write_bytes(b)
            total += len(b)
    print(f"{total / 1e6:.2f} MB in {OUT}")


if __name__ == "__main__":
    main(*sys.argv[1:3])
