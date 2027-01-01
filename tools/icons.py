"""Builds crates/compose/assets/icons.ttf, the icons of Smoove, from Fluent UI System Icons (MIT, Microsoft).

    python -I tools/icons.py <folder with FluentSystemIcons-{Regular,Filled}.{ttf,json}>

The files are in `fonts/` of https://github.com/microsoft/fluentui-system-icons, commit
acc9fdaa5aa29883ff9acf9b5c944c18d2eb7331. Nothing but Python itself is needed. Every icon keeps the place it has in
Segoe Fluent Icons, so that the font of Windows can stand in for this one.
"""
import json
import struct
import sys
from pathlib import Path

# Place, name, size it was drawn for, f = filled.
ICONS = """
E713 settings 20          E700 navigation 20        E721 search 20            E839 virtual_network 20
F384 globe_off 20         E702 bluetooth 20         E74F speaker_mute 20      E7E8 power 20
E72E lock_closed 20       E708 weather_moon 20      E8AB arrow_swap 20        E777 arrow_counterclockwise 20
F3B1 sign_out 20          F5B0 play 20f             F8AE pause 20f            F8AD next 20f
F8AC previous 20f         EA8F alert 20             E787 calendar_ltr 20      E710 add 20
E896 arrow_download 20    E74D delete 20            E718 pin 20               E77A pin_off 20
E711 dismiss 20           E73E checkmark 20         E76C chevron_right 20     E76B chevron_left 20
E70E chevron_up 20        E70D chevron_down 20      E72B arrow_left 20        E8B7 folder 20
E8A5 document 20          E774 globe 20             E8EF calculator 20        E8C8 copy 20
E77F clipboard_paste 20   E722 camera 20            E720 mic 20               E706 weather_sunny 20
F08C weather_sunny_low 20  E916 timer 20             E823 clock 20             E950 developer_board 20
EEA0 ram 20               EDA2 hard_drive 20        E968 arrow_sort 20     E7F6 headphones 20
E7F5 speaker_box 20         E765 keyboard 20          E77B person 20            E771 paint_brush 20
E71D apps 20  E946 info 20              E71B link 20              EA18 shield 20
E8B9 image 20             E8D2 text_font 20         E712 more_horizontal 20   E724 send 20
EC0A leaf_one 20          EC4A top_speed 20         E80F home 20              ED1A eye_off 20
E8A7 open 20        F272 target 20            E9D5 task_list_square_ltr 20
F0E3 clipboard_text_ltr 20         E945 flash 20             E7F4 desktop 20           E707 location 20
EC15 cast 20              EF3C eyedropper 20        E776 accessibility 20     E70F edit 20
E921 subtract 20          EBE8 bug 20               E7FC games 20             E90E panel_bottom 20
E7C4 window_multiple 20   E74E save 20              E8D7 key 20               E71A stop 20
E90F wrench 20            E943 braces 20            E8D6 music_note_2 20      E734 star 20
E756 window_console 20    E99A bot 20               E81C history 20           EA80 lightbulb 20
E8EA phone 20             E72C arrow_clockwise 20        ED14 qr_code 20           E89E camera_switch 20
EB5E wifi_warning 20      E872 wifi_4 20            E873 wifi_3 20            E874 wifi_2 20
E701 wifi_1 20            E992 speaker_0 20         E993 speaker_1 20         E994 speaker_1 20
E995 speaker_2 20         E8CE plug_connected 20f   E8CD plug_disconnected 20  EC05 live 20
F8F1 games 20f            F8F2 keyboard 20f         F8F3 info 20f
F700 eye 20                       F701 color 20                     F702 shapes 20
F703 blur 20                      F704 resize 20                    F705 window_header_horizontal 20
F706 cursor 20                    F707 flash_flow 20                F708 arrow_autofit_width 20
F709 text_bullet_list 20          F70A emoji 20                     F70B zoom_in 20
F70C chat 20                      F70D alert_off 20                 F70E screenshot 20
F70F video_clip 20                F711 temperature 20
F712 arrow_import 20              F713 arrow_export 20              F714 tap_single 20
F715 people 20                    F716 briefcase 20                 F717 border_outside 20
F718 hourglass 20                 F719 arrow_sort_down_lines 20     F71A number_symbol 20
F71B question_circle 20           F71C column_triple 20             F71D panel_left 20
F71E swipe_right 20               F71F data_pie 20                  F720 drag 20
F721 certificate 20               F722 image_edit 20
"""
ICONS = [tuple(ICONS.split()[i : i + 3]) for i in range(0, len(ICONS.split()), 3)]
ICONS += [(f"{0xE850 + i:X}" if i < 10 else "E83F", f"battery_{i}", "20") for i in range(11)]
ICONS += [(f"{0xE85A + i:X}" if i < 9 else ["E83E", "EA93"][i - 9], f"battery_charge_{i}", "20") for i in range(11)]


class Font:
    def __init__(self, folder, style):
        self.b = Path(folder, f"FluentSystemIcons-{style}.ttf").read_bytes()
        self.names = json.loads(Path(folder, f"FluentSystemIcons-{style}.json").read_text("utf-8"))
        n = struct.unpack_from(">H", self.b, 4)[0]
        self.at = {}
        for i in range(n):
            tag, _, off, size = struct.unpack_from(">4sIII", self.b, 12 + 16 * i)
            self.at[tag.decode()] = (off, size)
        self.upem = struct.unpack_from(">H", self.b, self.at["head"][0] + 18)[0]
        self.long = struct.unpack_from(">h", self.b, self.at["head"][0] + 50)[0]
        self.wide = struct.unpack_from(">H", self.b, self.at["hhea"][0] + 34)[0]
        self.cmap = self.read_cmap()

    def table(self, tag):
        off, size = self.at[tag]
        return self.b[off : off + size]

    def read_cmap(self):
        t = self.table("cmap")
        out = {}
        for i in range(struct.unpack_from(">H", t, 2)[0]):
            o = struct.unpack_from(">HHI", t, 4 + 8 * i)[2]
            kind = struct.unpack_from(">H", t, o)[0]
            if kind == 12:
                for g in range(struct.unpack_from(">I", t, o + 12)[0]):
                    a, b, first = struct.unpack_from(">III", t, o + 16 + 12 * g)
                    out.update((c, first + c - a) for c in range(a, b + 1))
            elif kind == 4:
                n = struct.unpack_from(">H", t, o + 6)[0] // 2
                ends = struct.unpack_from(f">{n}H", t, o + 14)
                starts = struct.unpack_from(f">{n}H", t, o + 16 + 2 * n)
                deltas = struct.unpack_from(f">{n}H", t, o + 16 + 4 * n)
                base = o + 16 + 6 * n
                offs = struct.unpack_from(f">{n}H", t, base)
                for s in range(n):
                    for c in range(starts[s], ends[s] + 1):
                        g = c
                        if offs[s]:
                            g = struct.unpack_from(">H", t, base + 2 * s + offs[s] + 2 * (c - starts[s]))[0]
                            if g == 0:
                                continue
                        if c != 0xFFFF:
                            out[c] = (g + deltas[s]) & 0xFFFF
        return out

    def glyph(self, name):
        """Outline, width and left side of one icon."""
        g = self.cmap[self.names[name]]
        loca = self.at["loca"][0]
        a, b = struct.unpack_from(">II", self.b, loca + 4 * g) if self.long else (2 * x for x in struct.unpack_from(">HH", self.b, loca + 2 * g))
        d = self.table("glyf")[a:b]
        if not d or struct.unpack_from(">h", d)[0] < 0:
            raise SystemExit(f"{name}: empty or made of other glyphs")
        m = self.at["hmtx"][0]
        if g >= self.wide:
            raise SystemExit(f"{name}: no width of its own")
        return d, *struct.unpack_from(">Hh", self.b, m + 4 * g)


def cmap(places):
    """Format 4, each place on its own."""
    segs = [(c, (g - c) & 0xFFFF) for c, g in places] + [(0xFFFF, 1)]
    n = len(segs)
    top = 2 ** (n.bit_length() - 1)
    body = struct.pack(">HHHH", 2 * n, 2 * top, top.bit_length() - 1, 2 * (n - top))
    body += b"".join(struct.pack(">H", s[0]) for s in segs) + b"\0\0"
    body += b"".join(struct.pack(">H", s[0]) for s in segs)
    body += b"".join(struct.pack(">H", s[1]) for s in segs) + b"\0\0" * n
    return struct.pack(">HHHHI", 0, 1, 3, 1, 12) + struct.pack(">HHH", 4, 6 + len(body), 0) + body


def names(version):
    rows = [
        (0, "Copyright (c) 2020 Microsoft Corporation. MIT License. A selection for Smoove."),
        (1, "Smoove Icons"),
        (2, "Regular"),
        (3, "Smoove Icons " + version),
        (4, "Smoove Icons"),
        (5, "Version " + version),
        (6, "SmooveIcons"),
    ]
    text, recs = b"", b""
    for i, s in rows:
        s = s.encode("utf-16-be")
        recs += struct.pack(">HHHHHH", 3, 1, 0x409, i, len(s), len(text))
        text += s
    return struct.pack(">HHH", 0, len(rows), 6 + len(recs)) + recs + text


def total(b):
    b += b"\0" * (-len(b) % 4)
    return sum(struct.unpack(f">{len(b) // 4}I", b)) & 0xFFFFFFFF


def main(folder, out):
    fonts = {"r": Font(folder, "Regular"), "f": Font(folder, "Filled")}
    src = fonts["r"]
    em = src.upem
    icons = sorted((int(p, 16), name, size) for p, name, size in ICONS)
    if len({i[0] for i in icons}) != len(icons):
        raise SystemExit("two icons in one place")
    glyf, loca, hmtx, places, points, rings = b"", [0, 0], struct.pack(">Hh", em, 0), [], 0, 0
    for n, (place, name, size) in enumerate(icons, 1):
        style = "filled" if size.endswith("f") else "regular"
        f = fonts[style[0]]
        d, wide, left = f.glyph(f"ic_fluent_{name}_{size.rstrip('f')}_{style}")
        if f.upem != em:
            raise SystemExit("the fonts have different sizes")
        k = struct.unpack_from(">h", d)[0]
        rings, points = max(rings, k), max(points, struct.unpack_from(">H", d, 8 + 2 * k)[0] + 1)
        glyf += d + b"\0" * (-len(d) % 4)
        loca.append(len(glyf))
        hmtx += struct.pack(">Hh", wide, left)
        places.append((place, n))
    count = len(icons) + 1
    head = bytearray(src.table("head"))
    struct.pack_into(">I", head, 8, 0)
    struct.pack_into(">h", head, 50, 1)
    hhea = bytearray(src.table("hhea"))
    struct.pack_into(">H", hhea, 34, count)
    maxp = bytearray(src.table("maxp"))
    struct.pack_into(">HHH", maxp, 4, count, points, rings)
    os2 = bytearray(src.table("OS/2"))
    struct.pack_into(">HH", os2, 64, places[0][0], places[-1][0])
    tables = {
        "OS/2": bytes(os2),
        "cmap": cmap(places),
        "glyf": glyf,
        "head": bytes(head),
        "hhea": bytes(hhea),
        "hmtx": hmtx,
        "loca": struct.pack(f">{len(loca)}I", *loca),
        "maxp": bytes(maxp),
        "name": names("1.0"),
        "post": struct.pack(">IIhhIIIII", 0x30000, 0, 0, 0, 1, 0, 0, 0, 0),
    }
    n = len(tables)
    top = 2 ** (n.bit_length() - 1)
    start = struct.pack(">IHHHH", 0x10000, n, 16 * top, top.bit_length() - 1, 16 * (n - top))
    off, body, recs, where = 12 + 16 * n, b"", b"", 0
    for tag, d in tables.items():
        if tag == "head":
            where = off + len(body)
        recs += struct.pack(">4sIII", tag.encode(), total(d), off + len(body), len(d))
        body += d + b"\0" * (-len(d) % 4)
    font = bytearray(start + recs + body)
    struct.pack_into(">I", font, where + 8, (0xB1B0AFBA - total(bytes(font))) & 0xFFFFFFFF)
    Path(out).write_bytes(font)
    print(f"{len(icons)} icons, {len(font)} bytes")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else Path(__file__).parent.parent / "crates/compose/assets/icons.ttf")
