"""Prints the colour table of src/theme.rs. The first theme is drawn by hand; the others keep how light each of its colours is and take hues of their own."""
import math
BASE = """bg 0xffffff 0x0f1817, bg2 0xf3f7f6 0x14201e, bg3 0xe6edeb 0x1d2d2a, card 0xffffff 0x182624, line 0xdfe7e5 0x223330, line2 0xc5d2ce 0x35504b,
ink 0x12211f 0xe6f0ee, ink2 0x465a56 0xadc0bc, ink3 0x647872 0x879c97,
hot 0xff6b35 0xff6b35, hot2 0xff824f 0xff824f, hot_soft 0xffe9df 0x3b2018, on_hot 0x1e0d05 0x1e0d05, hot_text 0xb83f12 0xff9a73,
water 0x0b736d 0x5fd4c8, water_soft 0xdcf0ed 0x15403c, bad 0xc22f28 0xff8d85, bad_soft 0xfde8e6 0x3b1c1a, warn 0x8a5a00 0xffcf7a, warn_soft 0xfff2d9 0x362a12,
good 0x1d8a60 0x4fd09a, gold 0xd99b0c 0xffd166,
side 0x0f3d3a 0x0a2321, side2 0x185550 0x123633, side3 0x1f6761 0x194642, side_ink 0xe6f3f0 0xe6f3f0, side_dim 0xa3c8c2 0x8fb5af"""
lin = lambda x: x / 12.92 if x <= .04045 else ((x + .055) / 1.055) ** 2.4
gam = lambda x: 12.92 * x if x <= .0031308 else 1.055 * x ** (1 / 2.4) - .055
def lch(h):
    r, g, b = (lin(((h >> k) & 255) / 255) for k in (16, 8, 0))
    l, m, s = (v ** (1 / 3) for v in (.4122214708 * r + .5363325363 * g + .0514459929 * b, .2119034982 * r + .6806995451 * g + .1073969566 * b, .0883024619 * r + .2817188376 * g + .6299787005 * b))
    L, a, c = .2104542553 * l + .793617785 * m - .0040720468 * s, 1.9779984951 * l - 2.428592205 * m + .4505937099 * s, .0259040371 * l + .7827717662 * m - .808675766 * s
    return L, math.hypot(a, c), math.degrees(math.atan2(c, a)) % 360
def rgb(L, C, H):
    while True:
        a, b = C * math.cos(math.radians(H)), C * math.sin(math.radians(H))
        l, m, s = ((L + x * a + y * b) ** 3 for x, y in ((.3963377774, .2158037573), (-.1055613458, -.0638541728), (-.0894841775, -1.291485548)))
        v = [4.0767416621 * l - 3.3077115913 * m + .2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - .3413193965 * s, -.0041960863 * l - .7034186147 * m + 1.707614701 * s]
        if all(-.0005 <= x <= 1.0005 for x in v) or C < .002: return sum(round(255 * gam(min(max(x, 0), 1))) << k for x, k in zip(v, (16, 8, 0)))
        C *= .97
NEUTRAL, SIDE = "bg bg2 bg3 card line line2 ink ink2 ink3".split(), "side side2 side3 side_ink side_dim".split()
# hue and strength of the greys, of the sidebar and of the second colour; then what is said outright
THEMES = {
    "aurora": dict(n=(272, 1.5), s=(278, 1.75), w=(285, 1.75), hot=(0x35dfa4, 0x35dfa4), on=0x03170f, text=(0x067a55, 0x5fe9b8)),
    "dawn": dict(n=(345, 1.25), s=(332, 1.7), w=(322, 1.35), hot=(0xff7a96, 0xff7a96), on=0x2b0711, text=(0xb8305a, 0xff9db2)),
    "tropic": dict(n=(228, 1.35), s=(243, 1.65), w=(240, 1.35), hot=(0xffb21a, 0xffb21a), on=0x241500, text=(0x8a5400, 0xffc65c)),
    "ink": dict(n=(85, .75), s=(75, .16), w=(60, .10), hot=(0xc93a2e, 0xcd4034), on=0xffffff, text=(0xb02e24, 0xff9c90), light=dict(bg=0xfdfbf6, card=0xfffefa, bg2=0xf6f2ea, bg3=0xece6db, line=0xe6dfd2, line2=0xd1c8b8)),
}
rows = [r.split() for r in BASE.replace("\n", " ").split(", ")]
rows = [(r[0], int(r[1], 16), int(r[2], 16)) for r in (" ".join(x).replace(",", " ").split() for x in rows)]
def make(t, name, dark, h):
    d = THEMES[t]; L, C, H = lch(h); pick = lambda k: d[k][dark]
    if not dark and name in d.get("light", {}): return d["light"][name]
    if name in NEUTRAL: return h if C < .001 else rgb(L, C * d["n"][1], d["n"][0])
    if name in SIDE: return rgb(L, C * d["s"][1], d["s"][0])
    if name in ("water", "water_soft"): return rgb(L, C * d["w"][1], d["w"][0])
    hl, hc, hh = lch(pick("hot"))
    if name == "hot": return pick("hot")
    if name == "hot2": return rgb(min(hl + .045, .93), hc, hh)
    if name == "hot_soft": return rgb(.945 if not dark else .29, .042 if not dark else .05, hh)
    if name == "on_hot": return d["on"]
    if name == "hot_text": return pick("text")
    return h
for name, light, dark in rows:
    v = [(light, dark)] + [(make(t, name, 0, light), make(t, name, 1, dark)) for t in THEMES]
    print(f"    {name} " + " ".join(f"[{a:#08x} {b:#08x}]" for a, b in v) + ",")
