"""Makes the strokes the app moves when an icon is touched, from the raw icons of Phosphor (MIT licence).
usage: icons.py <folder with phosphor-icons/core> <src/icons.rs> <assets/icons.bin>
Every icon of src/icons.rs becomes a few lines of points on a 256 x 256 board, one line for each part of its SVG.
File: u16 how many icons; for each: u32 letter, u8 parts; for each part: u8 kind (0 line, 1 closed line, 2 filled), u8 width,
u8 runs; for each run: u16 points, then x and y as i16 in sixteenths."""
import sys, re, os, struct, math
import xml.etree.ElementTree as ET
from fontTools.svgLib.path import parse_path
from fontTools.pens.recordingPen import RecordingPen

core, rs, out = sys.argv[1:4]
TOL = 0.35

def flat(d):
    pen = RecordingPen(); parse_path(d, pen)
    runs, run = [], []
    for op, a in pen.value:
        if op == "moveTo":
            if len(run) > 1: runs.append((run, False))
            run = [a[0]]
        elif op == "lineTo": run.append(a[0])
        elif op in ("curveTo", "qCurveTo"):
            p = [run[-1], *a]
            if len(p) == 3: p = [p[0], tuple(p[0][i] + 2 / 3 * (p[1][i] - p[0][i]) for i in (0, 1)), tuple(p[2][i] + 2 / 3 * (p[1][i] - p[2][i]) for i in (0, 1)), p[2]]
            bend = max(math.hypot(p[0][0] - 2 * p[1][0] + p[2][0], p[0][1] - 2 * p[1][1] + p[2][1]), math.hypot(p[1][0] - 2 * p[2][0] + p[3][0], p[1][1] - 2 * p[2][1] + p[3][1]))
            n = max(1, math.ceil(math.sqrt(0.75 * bend / TOL)))
            for k in range(1, n + 1):
                t = k / n; u = 1 - t
                run.append(tuple(u ** 3 * p[0][i] + 3 * u * u * t * p[1][i] + 3 * u * t * t * p[2][i] + t ** 3 * p[3][i] for i in (0, 1)))
        elif op == "closePath":
            if len(run) > 1: runs.append((run, True))
            run = [run[0]] if run else []
    if len(run) > 1: runs.append((run, False))
    return runs

def oval(cx, cy, rx, ry): return f"M{cx},{cy - ry}A{rx},{ry},0,1,1,{cx},{cy + ry}A{rx},{ry},0,1,1,{cx},{cy - ry}Z"
def box(x, y, w, h, r):
    if not r: return f"M{x},{y}H{x + w}V{y + h}H{x}Z"
    return f"M{x + r},{y}H{x + w - r}A{r},{r},0,0,1,{x + w},{y + r}V{y + h - r}A{r},{r},0,0,1,{x + w - r},{y + h}H{x + r}A{r},{r},0,0,1,{x},{y + h - r}V{y + r}A{r},{r},0,0,1,{x + r},{y}Z"

def parts(path):
    v = []
    for e in ET.parse(path).getroot().iter():
        tag, g = e.tag.split("}")[-1], lambda k, d=0.0: float(e.get(k, d))
        if tag == "rect" and g("width") == 256 and g("height") == 256: continue
        if tag == "path": d = e.get("d")
        elif tag == "line": d = f"M{e.get('x1')},{e.get('y1')}L{e.get('x2')},{e.get('y2')}"
        elif tag in ("polyline", "polygon"):
            n = re.findall(r"-?[\d.]+", e.get("points")); d = "M" + "L".join(f"{n[i]},{n[i + 1]}" for i in range(0, len(n), 2)) + ("Z" if tag == "polygon" else "")
        elif tag == "circle": d = oval(g("cx"), g("cy"), g("r"), g("r"))
        elif tag == "ellipse": d = oval(g("cx"), g("cy"), g("rx"), g("ry"))
        elif tag == "rect": d = box(g("x"), g("y"), g("width"), g("height"), g("rx"))
        else: continue
        turn = e.get("transform")
        runs = flat(d)
        if turn:
            # Only half turns and mirrors about the middle appear in the set, and they leave these shapes as they were.
            m = re.fullmatch(r"translate\(([-\d.]+)[ ,]+([-\d.]+)\) rotate\(([-\d.]+)\)", turn); assert m, (path, turn)
            a = math.radians(float(m[3])); tx, ty = float(m[1]), float(m[2])
            runs = [([(tx + x * math.cos(a) - y * math.sin(a), ty + x * math.sin(a) + y * math.cos(a)) for x, y in r], c) for r, c in runs]
        line = e.get("stroke") not in (None, "none")
        v.append((line, float(e.get("stroke-width", 16)) if line else 0, runs))
    return v

names = re.findall(r"pub const (\w+): Icon = Icon\('\\u\{(\w+)\}'\)", open(rs).read())
blob, total = b"", 0
for name, at in names:
    n = name.lower().replace("_", "-"); style = "regular"
    for s in ("fill", "bold"):
        if n.endswith("-" + s): n, style = n[:-len(s) - 1], s
    f = f"{core}/raw/{style}/{n}{'' if style == 'regular' else '-' + style}.svg"
    if style == "fill": f = f"{core}/assets/fill/{n}-fill.svg"
    # Without its lines at hand an icon moves as a whole, from the outline that the font has.
    if not os.path.exists(f): f = f"{core}/assets/{style}/{n}{'' if style == 'regular' else '-' + style}.svg"
    v = parts(f); assert 0 < len(v) < 30, (name, len(v))
    blob += struct.pack("<IB", int(at, 16), len(v))
    for line, wide, runs in v:
        shut = all(c for _, c in runs)
        blob += struct.pack("<BBB", (1 if shut else 0) if line else 2, round(wide), len(runs))
        for r, _ in runs:
            if shut and math.dist(r[0], r[-1]) < 0.05 and len(r) > 2: r = r[:-1]
            total += len(r); blob += struct.pack("<H", len(r)) + b"".join(struct.pack("<hh", round(x * 16), round(y * 16)) for x, y in r)
open(out, "wb").write(struct.pack("<H", len(names)) + blob)
print("icons", len(names), "points", total, "bytes", len(blob) + 2)
