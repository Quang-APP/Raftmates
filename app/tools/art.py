"""Makes the shader for what is drawn by numbers alone (vendor/gpui/src/art.rs) out of tools/art.txt, in both languages:
the end of gpui_renderer_wgpu/src/shaders.wgsl and of gpui_renderer_d3d11/src/shaders.hlsl. After it, run tools/shaders.c for Windows.
art.txt is WGSL with every type written out, so the other language is a matter of spelling."""
import re, os
here = os.path.dirname(os.path.abspath(__file__)); v = os.path.join(here, "../vendor")
MOODS = {  # colours: horizon, low, middle, top of the sky; sun, its glow; clouds in shade and light; water far and near, light through it; islands far and near; haze; foam
    "sunset": [0xffcc99, 0xf79973, 0x548080, 0x0e3c3c, 0xfff5d6, 0xff9e52, 0xed806b, 0xffdbb3, 0x135c59, 0x0a3d3e, 0x0b3a34, 0xcc8f78, 0x546b69, 0xffc794, 0xdbf7ed],
    "aurora": [0x3f6f86, 0x27496f, 0x16244d, 0x0a0f2a, 0xf6f7ff, 0x7f9bd8, 0x1d2c55, 0x3d5583, 0x12345a, 0x0a1a38, 0x0d3a3a, 0x2a4265, 0x101b38, 0x4a7f94, 0xbfe3f2],
    "dawn": [0xffe3d0, 0xffc2bd, 0xc6a4cf, 0x7f8fc6, 0xfffaf0, 0xffb7a0, 0xd59bb8, 0xfff0ea, 0x7a86ab, 0x4a5788, 0x5a4470, 0xd9a9bd, 0x9a86ae, 0xffdccf, 0xfff6f8],
    "tropic": [0xd9f5f7, 0x9fe0f0, 0x4db4e6, 0x1a7fd0, 0xfffef2, 0xfff0c0, 0xbcdcee, 0xffffff, 0x17a3b5, 0x087f9f, 0x2a8f80, 0x86c3d2, 0x3f8f86, 0xe4fbfa, 0xffffff],
    "ink": [0xf1ece0, 0xe6e0d3, 0xd3d0c6, 0xb9bab4, 0xd1402f, 0xf0d9c4, 0xc3c1b8, 0xf6f2e8, 0x9ca39f, 0x5f6a69, 0x1c2423, 0xc2c4bd, 0x6d7674, 0xf4efe4, 0xfbf9f2],
}
# height of the sun, its size, its halo, clouds, night, mist, the path of light on the water
NUMBERS = {"sunset": (62, 40, 1, 1, 0, 0, 1), "aurora": (250, 26, .55, .35, 1, 0, .75), "dawn": (44, 34, 1.1, .9, 0, .45, .8), "tropic": (265, 34, 1.1, 1.25, 0, 0, .9), "ink": (150, 46, .25, 0, 0, 1, .22)}
NAMES = "a b c d sun glow shade lit deep deep2 shine far_isle near_isle haze foam".split()
FLOATS = "sun_up sun_size halo clouds night mist path".split()
def table():
    s = "struct Mood {\n" + "".join(f"    {n}: vec3<f32>,\n" for n in NAMES) + "".join(f"    {n}: f32,\n" for n in FLOATS) + "}\n\nfn mood_of(k: f32) -> Mood {\n    var m: Mood;\n"
    for i, (name, colors) in enumerate(MOODS.items()):
        s += "    " + ("} else " if i else "") + (f"if (k < {i}.5) {{" if i < len(MOODS) - 1 else "{") + f" // {name}\n"
        for n, c in zip(NAMES, colors): s += "        m.%s = vec3<f32>(%.3f, %.3f, %.3f);\n" % (n, *(((c >> b) & 255) / 255 for b in (16, 8, 0)))
        for n, x in zip(FLOATS, NUMBERS[name]): s += "        m.%s = %.2f;\n" % (n, x)
    return s + "    }\n    return m;\n}\n"
def hlsl(s):
    t = {"vec2<f32>": "float2", "vec3<f32>": "float3", "vec4<f32>": "float4", "mat2x2<f32>": "float2x2", "f32": "float", "i32": "int", "u32": "uint"}
    ty = lambda x: t.get(x, x)
    any_ = r"(vec[234]<f32>|mat2x2<f32>|f32|i32|u32|Mood)"
    s = re.sub(r"fn (\w+)\((.*?)\) -> " + any_, lambda m: f"{ty(m[3])} {m[1]}(" + ", ".join(ty(a.split(": ")[1]) + " " + a.split(": ")[0] for a in m[2].split(", ") if a) + ")", s)
    s = re.sub(r"\b(?:let|var) (\w+): " + any_, lambda m: f"{ty(m[2])} {m[1]}", s)
    s = re.sub(r"^    (\w+): " + any_ + ",", lambda m: f"    {ty(m[2])} {m[1]};", s, flags=re.M)
    s = re.sub(r"^}$(?=\n\nfloat|\n\nMood)", "};", s, count=1, flags=re.M)
    for a, b in t.items(): s = s.replace(a + "(", b + "(")
    s = re.sub(r"\bmix\(", "lerp(", s); s = re.sub(r"\bfract\(", "frac(", s)
    left = re.findall(r"\b(?:let|var|fn)\b.*|vec\d<.*|: f32.*", re.sub(r"//.*", "", s)); assert not left, left[:5]
    return s
MARK, END = "// --- art --- //", "// --- end of art --- //"
def put(path, text):
    p = os.path.join(v, path); s = open(p, encoding="utf-8").read(); s = s.split(MARK)[0].rstrip() + "\n\n" + MARK + "\n\n// Local patch (Raftmates): written by app/tools/art.py. Change app/tools/art.txt instead.\n\n" + text.strip() + "\n" + END + "\n"; open(p, "w", encoding="utf-8", newline="\n").write(s)
if __name__ == "__main__":
    src = table() + "\n" + open(os.path.join(here, "art.txt"), encoding="utf-8").read()
    body, wgsl_end, hlsl_end = re.split(r"^// === \w+ ===\n", src, flags=re.M)
    put("gpui_renderer_wgpu/src/shaders.wgsl", body + wgsl_end); put("gpui_renderer_d3d11/src/shaders.hlsl", hlsl(body) + hlsl_end)
    print(len(body), "characters")
