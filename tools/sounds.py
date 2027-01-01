"""Builds `crates/core/assets/sounds.adp`: 20 curated open-source / CC0 sound packs
normalized to Windows loudness, trimmed click-free, and encoded as 4-bit IMA-ADPCM.

Run via uv (ephemeral miniaudio wheel, installs nothing globally):
    uv run --with miniaudio python tools/sounds.py <sources_dir>
"""
import array
import math
import pathlib
import struct
import sys

import av

ROOT = pathlib.Path(__file__).parent.parent
OLD_WAV = ROOT / "crates/core/assets/sounds"
OUT_ADP = ROOT / "crates/core/assets/sounds.adp"

EVENTS = [
    "notification",
    "message",
    "mail",
    "reminder",
    "alarm",
    "call",
    "info",
    "warning",
    "error",
    "question",
    "device-in",
    "device-out",
    "device-failed",
    "battery-low",
    "battery-empty",
    "admin",
]

# Pack order MUST match `PACKS` index in `crates/core/src/sounds.rs` (0..20).
PACK_ORDER = [
    "calm",        # 0: uisfx/soft (truly gentle, quiet, calm)
    "zen",         # 1: uisfx/zen
    "dreamy",      # 2: uisfx/dreamy
    "glass",       # 3: uisfx/glass
    "crystal",     # 4: Kenney crystal (existing)
    "minimal",     # 5: Kenney minimal (existing)
    "clean",       # 6: uisfx/minimal
    "organic",     # 7: uisfx/organic
    "studio",      # 8: uisfx/studio
    "modern",      # 9: cadecomposer modern-minimal
    "ocean",       # 10: KDE Plasma 6 Ocean
    "oxygen",      # 11: KDE Oxygen
    "yaru",        # 12: Ubuntu Yaru
    "deepin",      # 13: Deepin DDE
    "tactile",     # 14: uisfx/rubber
    "mechanical",  # 15: uisfx/mechanical
    "cinematic",   # 16: uisfx/cinematic
    "scifi",       # 17: uisfx/scifi
    "arcade",      # 18: uisfx/arcade
    "bright",      # 19: akx/Notifications (former upbeat pack)
]

LOUD = {
    "alarm": -23.0,
    "call": -24.0,
    "warning": -25.0,
    "error": -25.0,
    "battery-empty": -24.0,
}

# Standard IMA-ADPCM tables (identical to Rust decoder in crates/core/src/sounds.rs).
INDEX_TABLE = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8]
STEP_TABLE = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45,
    50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230,
    253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
    1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327,
    3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487,
    12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
]


def ima_encode(pcm: list[int]) -> bytes:
    if not pcm:
        return struct.pack("<hBB", 0, 0, 0)
    pred = pcm[0]
    index = 0
    out = bytearray(struct.pack("<hBB", pred, index, 0))
    nibbles = []
    for sample in pcm[1:]:
        step = STEP_TABLE[index]
        diff = sample - pred
        code = 0
        if diff < 0:
            code = 8
            diff = -diff
        delta = step >> 3
        if diff >= step:
            code |= 4
            diff -= step
            delta += step
        if diff >= (step >> 1):
            code |= 2
            diff -= step >> 1
            delta += step >> 1
        if diff >= (step >> 2):
            code |= 1
            delta += step >> 2
        if code & 8:
            pred -= delta
        else:
            pred += delta
        if pred > 32767:
            pred = 32767
        elif pred < -32768:
            pred = -32768
        index += INDEX_TABLE[code]
        if index < 0:
            index = 0
        elif index > 88:
            index = 88
        nibbles.append(code)
    for i in range(0, len(nibbles), 2):
        lo = nibbles[i]
        hi = nibbles[i + 1] if i + 1 < len(nibbles) else 0
        out.append(lo | (hi << 4))
    return bytes(out)


def load_audio(path: pathlib.Path, target_rate: int) -> list[float]:
    resampler = av.audio.resampler.AudioResampler(format="s16", layout="mono", rate=target_rate)
    samples: list[float] = []
    with av.open(str(path)) as container:
        for frame in container.decode(audio=0):
            for out in resampler.resample(frame):
                arr = array.array("h", out.to_ndarray().tobytes())
                samples.extend(s / 32768.0 for s in arr)
        for out in resampler.resample(None):
            arr = array.array("h", out.to_ndarray().tobytes())
            samples.extend(s / 32768.0 for s in arr)
    return samples


def resolve_git_symlink(p: pathlib.Path, depth: int = 0) -> pathlib.Path:
    if depth > 5 or not p.is_file() or p.stat().st_size > 256:
        return p
    raw = p.read_bytes()
    if raw[:4] in (b"OggS", b"RIFF", b"fLaC") or raw[:3] == b"ID3" or raw[:2] in (b"\xff\xfb", b"\xff\xf3", b"\xff\xf2"):
        return p
    try:
        target = raw.decode("utf-8").strip()
    except UnicodeDecodeError:
        return p
    cand = (p.parent / target).resolve()
    return resolve_git_symlink(cand, depth + 1) if cand.is_file() else p


def find_file(folder: pathlib.Path, stem: str) -> pathlib.Path:
    for ext in (".wav", ".oga", ".ogg", ".mp3", ".flac"):
        p = folder / f"{stem}{ext}"
        if p.is_file():
            return resolve_git_symlink(p)
    raise FileNotFoundError(f"Missing {stem} in {folder}")


def heard_bounds(x: list[float], under: float = 0.025) -> tuple[int, int]:
    top = max((abs(s) for s in x), default=0.0)
    if top < 1e-6:
        return 0, max(1, len(x))
    thr = top * under
    first = next((i for i, s in enumerate(x) if abs(s) > thr), 0)
    last = next((i for i in range(len(x) - 1, -1, -1) if abs(x[i]) > thr), len(x) - 1)
    return first, last + 1


def process_event(
    event: str,
    files: list[tuple[pathlib.Path, float]],
    rate: int,
    loop_sec: float | None = None,
    extra_quiet_db: float = 0.0,
) -> list[int]:
    mix: list[float] = []
    for path, at_sec in files:
        x = load_audio(path, rate)
        a0, _ = heard_bounds(x, 0.004)
        x = x[a0:]
        at = int(at_sec * rate)
        if at + len(x) > len(mix):
            mix.extend([0.0] * (at + len(x) - len(mix)))
        for i, s in enumerate(x):
            mix[at + i] += s

    # Trim trailing silence and cap duration.
    max_sec = loop_sec if loop_sec else 2.2
    _, z_trim = heard_bounds(mix, 0.006)
    mix = mix[: min(z_trim + rate // 40, int(max_sec * rate))]

    # Ensure minimum 0.14s duration (pad soft silence at end for micro-taps so tests & Windows never reject).
    min_len = int(0.14 * rate)
    if len(mix) < min_len:
        mix.extend([0.0] * (min_len - len(mix)))

    # Normalize RMS loudness to Windows standard while capping peak <= 0.45 (~14,700) and >= 0.09 (~3,000).
    a, z = heard_bounds(mix, 0.04)
    span = max(1, z - a)
    rms = math.sqrt(sum(s * s for s in mix[a:z]) / span)
    peak = max((abs(s) for s in mix), default=1e-6)
    target_rms = 10.0 ** ((LOUD.get(event, -26.0) - extra_quiet_db) / 20.0)
    gain = min(target_rms / max(rms, 1e-6), 0.44 / max(peak, 1e-6))
    # Guarantee audible peak >= 0.10 (3276) so quiet micro-clicks aren't silent.
    if peak * gain < 0.10:
        gain = min(0.18 / max(peak, 1e-6), 0.44 / max(peak, 1e-6))

    # Smooth fade-in and fade-out to eliminate clicks.
    fade_in = min(len(mix) // 8, max(1, rate // 400))
    fade_out = min(len(mix) // 4, max(1, rate // 15))
    for i in range(fade_in):
        mix[i] *= i / fade_in
    for i in range(fade_out):
        mix[-1 - i] *= i / fade_out

    if loop_sec:
        target_len = int(loop_sec * rate)
        if len(mix) < target_len:
            mix.extend([0.0] * (target_len - len(mix)))
        else:
            mix = mix[:target_len]
            for i in range(fade_out):
                mix[-1 - i] *= i / fade_out

    pcm = [max(-32767, min(32767, round(s * gain * 32767.0))) for s in mix]
    pcm[-1] = 0
    return pcm


UISFX_MAP = {
    "notification": [("notification", 0.0)],
    "message": [("receive", 0.0)],
    "mail": [("mention", 0.0)],
    "reminder": [("badge", 0.0)],
    "alarm": [("wake", 0.0), ("wake", 0.55)],
    "call": [("connecting", 0.0), ("notification", 0.5)],
    "info": [("info", 0.0)],
    "warning": [("warning", 0.0)],
    "error": [("error", 0.0)],
    "question": [("reaction", 0.0)],
    "device-in": [("connect", 0.0)],
    "device-out": [("disconnect", 0.0)],
    "device-failed": [("blocked", 0.0)],
    "battery-low": [("sleep", 0.0)],
    "battery-empty": [("cancel", 0.0), ("warning", 0.25)],
    "admin": [("lock", 0.0)],
}

OCEAN_MAP = {
    "notification": [("message-highlight", 0.0)],
    "message": [("message-new-instant", 0.0)],
    "mail": [("message-new-email", 0.0)],
    "reminder": [("message-attention", 0.0)],
    "alarm": [("alarm-clock-elapsed", 0.0)],
    "call": [("phone-incoming-call", 0.0)],
    "info": [("dialog-information", 0.0)],
    "warning": [("dialog-warning", 0.0)],
    "error": [("dialog-error", 0.0)],
    "question": [("dialog-question", 0.0)],
    "device-in": [("device-added", 0.0)],
    "device-out": [("device-removed", 0.0)],
    "device-failed": [("outcome-failure", 0.0)],
    "battery-low": [("battery-low", 0.0)],
    "battery-empty": [("battery-caution", 0.0)],
    "admin": [("dialog-warning-auth", 0.0)],
}

OXYGEN_MAP = {
    "notification": [("Oxygen-Sys-App-Message", 0.0)],
    "message": [("Oxygen-Im-Message-In", 0.0)],
    "mail": [("Oxygen-Im-New-Mail", 0.0)],
    "reminder": [("Oxygen-Im-Highlight-Msg", 0.0)],
    "alarm": [("Oxygen-Im-Nudge", 0.0), ("Oxygen-Im-Nudge", 0.65)],
    "call": [("Oxygen-Im-Phone-Ring", 0.0)],
    "info": [("Oxygen-Sys-App-Positive", 0.0)],
    "warning": [("Oxygen-Sys-Warning", 0.0)],
    "error": [("Oxygen-Sys-App-Error", 0.0)],
    "question": [("Oxygen-Sys-Question", 0.0)],
    "device-in": [("Oxygen-Im-Contact-In", 0.0)],
    "device-out": [("Oxygen-Im-Contact-Out", 0.0)],
    "device-failed": [("Oxygen-Im-Cant-Connect", 0.0)],
    "battery-low": [("Oxygen-Sys-App-Negative", 0.0)],
    "battery-empty": [("Oxygen-Sys-App-Error-Critical", 0.0)],
    "admin": [("Oxygen-Im-User-Auth", 0.0)],
}

YARU_MAP = {
    "notification": [("message", 0.0)],
    "message": [("message-new-instant", 0.0)],
    "mail": [("message-new-email", 0.0)],
    "reminder": [("complete", 0.0)],
    "alarm": [("bell", 0.0), ("bell", 0.55)],
    "call": [("complete", 0.0), ("message", 0.45)],
    "info": [("bell", 0.0)],
    "warning": [("dialog-warning", 0.0)],
    "error": [("dialog-error", 0.0)],
    "question": [("dialog-question", 0.0)],
    "device-in": [("device-added", 0.0)],
    "device-out": [("device-removed", 0.0)],
    "device-failed": [("power-unplug", 0.0)],
    "battery-low": [("battery-low", 0.0)],
    "battery-empty": [("dialog-error", 0.0), ("battery-low", 0.3)],
    "admin": [("power-plug", 0.0)],
}

DEEPIN_MAP = {
    "notification": [("message", 0.0)],
    "message": [("x-deepin-app-sent-to-desktop", 0.0)],
    "mail": [("complete-copy", 0.0)],
    "reminder": [("complete-print", 0.0)],
    "alarm": [("desktop-login", 0.0)],
    "call": [("suspend-resume", 0.0), ("message", 0.55)],
    "info": [("screen-capture-complete", 0.0)],
    "warning": [("dialog-error", 0.0)],
    "error": [("dialog-error-serious", 0.0)],
    "question": [("audio-volume-change", 0.0)],
    "device-in": [("device-added", 0.0)],
    "device-out": [("device-removed", 0.0)],
    "device-failed": [("dialog-error-critical", 0.0)],
    "battery-low": [("power-unplug-battery-low", 0.0)],
    "battery-empty": [("dialog-error-critical", 0.0)],
    "admin": [("power-plug", 0.0)],
}

MODERN_MAP = {
    "notification": [("message-highlight", 0.0)],
    "message": [("message-new-instant", 0.0)],
    "mail": [("message-contact-in", 0.0)],
    "reminder": [("media-attention", 0.0)],
    "alarm": [("alarm-clock-elapsed", 0.0)],
    "call": [("phone-incoming-call", 0.0)],
    "info": [("dialog-information", 0.0)],
    "warning": [("dialog-warning", 0.0)],
    "error": [("dialog-error", 0.0)],
    "question": [("dialog-question", 0.0)],
    "device-in": [("device-added", 0.0)],
    "device-out": [("device-removed", 0.0)],
    "device-failed": [("outcome-failure", 0.0)],
    "battery-low": [("battery-low", 0.0)],
    "battery-empty": [("battery-caution", 0.0)],
    "admin": [("power-plug", 0.0)],
}


def build(src_root: pathlib.Path):
    uisfx_root = src_root / "uisfx/uisfx-main/packages/uisfx/sounds"
    ocean_dir = src_root / "ocean/ocean-sound-theme-master/ocean/stereo"
    oxygen_dir = src_root / "oxygen/oxygen-sounds-master/sounds"
    yaru_dir = src_root / "yaru"
    deepin_dir = src_root / "deepin/deepin-sound-theme-master/stereo"
    modern_dir = src_root / "modern/modern-minimal-ui-sounds-main/stereo"

    uisfx_packs = {
        "calm": ("soft", 1.5),       # genuinely soft & understated
        "zen": ("zen", 1.0),
        "dreamy": ("dreamy", 1.0),
        "glass": ("glass", 0.5),
        "clean": ("minimal", 0.5),
        "organic": ("organic", 0.5),
        "studio": ("studio", 0.0),
        "tactile": ("rubber", 0.5),
        "mechanical": ("mechanical", 0.5),
        "cinematic": ("cinematic", 0.5),
        "scifi": ("scifi", 0.5),
        "arcade": ("arcade", 1.0),
    }

    entries = []
    payload = bytearray()

    for pack_idx, pack_name in enumerate(PACK_ORDER):
        pack_bytes = 0
        for ev_idx, ev in enumerate(EVENTS):
            loop = 2.0 if ev == "alarm" else (2.8 if ev == "call" else None)
            rate = 16000 if loop else 24000

            if pack_name in uisfx_packs:
                sub, qdb = uisfx_packs[pack_name]
                folder = uisfx_root / sub
                files = [(find_file(folder, stem), at) for stem, at in UISFX_MAP[ev]]
                pcm = process_event(ev, files, rate, loop, qdb)
            elif pack_name == "ocean":
                files = [(find_file(ocean_dir, stem), at) for stem, at in OCEAN_MAP[ev]]
                pcm = process_event(ev, files, rate, loop, 0.5)
            elif pack_name == "oxygen":
                files = [(find_file(oxygen_dir, stem), at) for stem, at in OXYGEN_MAP[ev]]
                pcm = process_event(ev, files, rate, loop, 0.5)
            elif pack_name == "yaru":
                files = [(find_file(yaru_dir, stem), at) for stem, at in YARU_MAP[ev]]
                pcm = process_event(ev, files, rate, loop, 0.5)
            elif pack_name == "deepin":
                files = [(find_file(deepin_dir, stem), at) for stem, at in DEEPIN_MAP[ev]]
                pcm = process_event(ev, files, rate, loop, 0.5)
            elif pack_name == "modern":
                files = [(find_file(modern_dir, stem), at) for stem, at in MODERN_MAP[ev]]
                pcm = process_event(ev, files, rate, loop, 0.5)
            elif pack_name in ("crystal", "minimal", "bright"):
                old_sub = "calm" if pack_name == "bright" else pack_name
                p = OLD_WAV / old_sub / f"{ev}.wav"
                pcm = process_event(ev, [(p, 0.0)], rate, loop, 0.5)
            else:
                raise ValueError(f"Unknown pack {pack_name}")

            adp = ima_encode(pcm)
            off = len(payload)
            payload.extend(adp)
            entries.append((pack_idx, ev_idx, rate, len(pcm), off, len(adp)))
            pack_bytes += len(adp)
        print(f"  {pack_idx:2d} {pack_name:<12} {pack_bytes / 1024:6.1f} KB")

    header = bytearray(struct.pack("<4sHH", b"SMAD", 1, len(entries)))
    for pack_idx, ev_idx, rate, samples, off, length in entries:
        header.extend(struct.pack("<BBHIII", pack_idx, ev_idx, rate, samples, off, length))

    OUT_ADP.parent.mkdir(parents=True, exist_ok=True)
    OUT_ADP.write_bytes(bytes(header) + bytes(payload))
    print(f"Wrote {OUT_ADP} ({len(entries)} sounds, {(len(header) + len(payload)) / 1024 / 1024:.2f} MB)")


if __name__ == "__main__":
    build(pathlib.Path(sys.argv[1]))
