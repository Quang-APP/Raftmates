"""Makes the app's fonts from the npm packages @fontsource-variable/* and @phosphor-icons/core (see README).
usage: fonts.py <node_modules> <assets/fonts> <src/icons.rs>"""
import sys, os, re, io
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from fontTools.merge import Merger
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.svgLib.path import SVGPath
from fontTools import subset

nm, out, rs = sys.argv[1:4]
os.makedirs(out, exist_ok=True)
TEXT = [*range(0x20, 0x7f), *range(0xa0, 0x180), 0x192, 0x1a0, 0x1a1, 0x1af, 0x1b0, *range(0x300, 0x32a), *range(0x1ea0, 0x1efa), *range(0x2010, 0x2028), 0x2030, 0x2032, 0x2033, 0x2039, 0x203a, 0x20ab, 0x20ac, 0x2116, 0x2122, *range(0x2190, 0x219a), 0x2212, 0x2248, 0x2260, 0x2264, 0x2265, 0x25cf, 0x2713]

def gap(f):
    """A blank letter as wide as a picture emoji: the app leaves room with it and paints the group's own emoji there."""
    if 0xE8FF in f.getBestCmap(): return
    order = f.getGlyphOrder() + ["be.gap"]; f["glyf"]["be.gap"] = TTGlyphPen(None).glyph(); f.setGlyphOrder(order)
    f["hmtx"]["be.gap"] = (round(f["head"].unitsPerEm * 1.42), 0); f["maxp"].numGlyphs = len(order)
    for t in f["cmap"].tables:
        if t.isUnicode(): t.cmap[0xE8FF] = "be.gap"

def text_font(pkg, prefix, axes, family, style, weight, name, chars=TEXT, italic=False, feats=("kern", "mark", "mkmk", "ccmp", "locl", "tnum")):
    parts = []
    for sub in ("latin", "latin-ext", "vietnamese"):
        p = f"{nm}/@fontsource-variable/{pkg}/files/{prefix}-{sub}-wght-{'italic' if italic else 'normal'}.woff2"
        if not os.path.exists(p): continue
        f = instantiateVariableFont(TTFont(p), axes); f.flavor = None
        for t in ("STAT", "avar", "MVAR", "HVAR", "DSIG", "meta"):
            if t in f: del f[t]
        path = f"/tmp/part-{len(parts)}.ttf"; f.save(path); parts.append(path)
    f = Merger().merge(parts)
    o = subset.Options(); o.layout_features = list(feats); o.hinting = False; o.name_IDs = [0, 1, 2, 13, 14]; o.notdef_outline = True
    s = subset.Subsetter(o); s.populate(unicodes=chars); s.subset(f)
    n = f["name"]
    for i, v in ((1, family), (2, style), (3, f"{family} {style}"), (4, f"{family} {style}"), (6, (family + "-" + style).replace(" ", ""))):
        n.setName(v, i, 3, 1, 0x409); n.setName(v, i, 1, 0, 0)
    n.names = [r for r in n.names if r.nameID in (0, 1, 2, 3, 4, 6, 13, 14)]
    f["OS/2"].usWeightClass = weight
    f["OS/2"].fsSelection = (f["OS/2"].fsSelection & ~0x61) | (1 if italic else 0) | (0x20 if weight == 700 else 0) | (0 if italic or weight == 700 else 0x40)
    f["head"].macStyle = (1 if weight == 700 else 0) | (2 if italic else 0)
    gap(f); f.save(f"{out}/{name}.ttf")
    have = f.getBestCmap(); missing = [hex(c) for c in list(range(0x1ea0, 0x1efa)) + [0x110, 0x111, 0x1a0, 0x1b0] if c not in have]
    print(name, os.path.getsize(f"{out}/{name}.ttf"), "missing", missing)

for w, st in ((400, "Regular"), (500, "Medium"), (600, "SemiBold"), (700, "Bold")):
    text_font("hanken-grotesk", "hanken-grotesk", {"wght": w}, "Be Sans", st, w, f"BeSans-{st}")
text_font("hanken-grotesk", "hanken-grotesk", {"wght": 400}, "Be Sans", "Italic", 400, "BeSans-Italic", italic=True)
text_font("unbounded", "unbounded", {"wght": 600}, "Be Display", "Regular", 400, "BeDisplay")
text_font("jetbrains-mono", "jetbrains-mono", {"wght": 450}, "Be Mono", "Regular", 400, "BeMono", feats=("mark", "mkmk", "ccmp"))

# Icons are letters, so they are drawn, tinted and cached like text and need no picture files.
ICONS = """tray house list-checks kanban squares-four rows arrows-clockwise boat road-horizon star star:fill gear gear-six magnifying-glass plus plus:bold x x:bold check check:bold caret-down caret-right caret-left caret-up
caret-down:bold caret-right:bold dots-three dots-three:bold user user-circle user-circle-dashed users users-three user-plus calendar-blank calendar-check calendar-x clock clock-countdown flag flag:fill flag-banner flag-checkered tag tag-simple hash link link-simple link-break
paperclip image video-camera file file-text file-zip file-audio file-pdf download-simple upload-simple trash arrow-counter-clockwise arrow-clockwise arrow-left arrow-right arrow-up arrow-down arrow-up-right arrow-bend-down-left copy
pencil-simple pencil-line eye eye-slash bell bell:fill bell-slash chat-circle chat-circle-dots chat-teardrop-text at smiley smiley-sticker heart lock key sign-out moon sun desktop monitor sidebar-simple funnel funnel-simple sliders-horizontal sort-ascending
git-branch git-pull-request git-merge git-commit warning warning-circle warning:fill info question lightning lightning:fill fire prohibit prohibit-inset lock-simple tree-structure git-fork arrows-merge copy-simple play play:fill pause stop
cloud cloud-slash cloud-check cloud-arrow-up wifi-high wifi-slash floppy-disk database hard-drives circle circle:fill circle-dashed circle-half circle-half-tilt check-circle check-circle:fill x-circle x-circle:fill minus minus:bold minus-circle
text-b text-italic text-strikethrough text-h code code-block quotes list-bullets list-numbers check-square check-square:fill square paint-brush palette globe translate keyboard command export swap push-pin push-pin:fill binoculars chart-line-up target path signpost
hourglass-medium sparkle confetti hand-waving folder folder-open stack stack-simple crown shield-check robot github-logo discord-logo envelope-simple paper-plane-tilt paper-plane-tilt:fill corners-out corners-in arrows-out arrows-in-simple arrow-square-out dots-six-vertical list text-align-left cell-signal-full arrow-fat-up speaker-high waves arrows-out-line-horizontal arrows-in-line-horizontal
cursor hand note note-blank text-t shapes line-segment pen-nib highlighter eraser frame-corners rectangle diamond hexagon triangle pill text-align-center text-align-right align-left align-center-horizontal align-right align-top align-center-vertical align-bottom columns selection-all selection lock-open magnifying-glass-plus magnifying-glass-minus paint-bucket line-segments scribble arrow-elbow-down-right cards arrows-out-cardinal chats chats-circle chart-bar-horizontal arrow-bend-up-left arrow-bend-up-right checks archive microphone microphone:fill microphone-slash microphone-slash:fill headphones speaker-slash speaker-slash:fill speaker-low video-camera:fill video-camera-slash phone phone-call:fill phone-disconnect:fill screencast screencast:fill monitor-arrow-up hand-palm hand-palm:fill music-notes music-note waveform gauge eye:fill picture-in-picture app-window ear lightning-slash phone-x phone-call""".split()
CP, used = 0xE000, {}
fb = FontBuilder(1024, isTTF=True)
glyphs, cmap, adv = {".notdef": TTGlyphPen(None).glyph()}, {}, {".notdef": (1024, 0)}
lines = []
for spec in ICONS:
    if spec in used: continue
    n, _, style = spec.partition(":"); style = style or "regular"
    p = f"{nm}/@phosphor-icons/core/assets/{style}/{n}{'' if style == 'regular' else '-' + style}.svg"
    if not os.path.exists(p): print("no icon", spec); continue
    pen = TTGlyphPen(None); SVGPath(p).draw(TransformPen(Cu2QuPen(pen, 1.0, reverse_direction=True), (4, 0, 0, -4, 0, 1024)))
    g = f"i{CP:x}"; glyphs[g] = pen.glyph(); cmap[CP] = g; adv[g] = (1024, 0); used[spec] = CP
    lines.append(f"    pub const {re.sub(r'[^A-Z0-9]', '_', spec.upper())}: Icon = Icon('\\u{{{CP:x}}}');"); CP += 1
# The text system measures every font with an 'm'; without one it leaves the font out.
cmap[ord('m')] = next(iter(cmap.values()))
fb.setupGlyphOrder(list(glyphs)); fb.setupCharacterMap(cmap); fb.setupGlyf(glyphs)
for g in adv: adv[g] = (1024, getattr(glyphs[g], "xMin", 0) or 0)
fb.setupHorizontalMetrics(adv); fb.setupHorizontalHeader(ascent=1024, descent=0); fb.setupNameTable({"familyName": "Be Icons", "styleName": "Regular", "fullName": "Be Icons Regular", "psName": "BeIcons-Regular"})
fb.setupOS2(sTypoAscender=1024, sTypoDescender=0, sTypoLineGap=0, usWinAscent=1024, usWinDescent=0); fb.setupPost(keepGlyphNames=False); fb.save(f"{out}/BeIcons.ttf")
print("icons", len(used), os.path.getsize(f"{out}/BeIcons.ttf"))
open(rs, "w").write("//! Made by tools/fonts.py. Icons: Phosphor, MIT licence.\n\n#[derive(Clone, Copy, PartialEq, Debug)]\npub struct Icon(pub char);\n#[allow(dead_code)]\nimpl Icon {\n" + "\n".join(lines) + "\n}\n")
