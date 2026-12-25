"""Collects the licences of everything inside the program: licenses.py <app folder> <out file>"""
import glob, hashlib, json, os, re, subprocess, sys
app, out = os.path.abspath(sys.argv[1]), sys.argv[2]
seen, texts = {}, {}
for target in ("x86_64-unknown-linux-gnu", "x86_64-pc-windows-gnu"):
    m = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target], cwd=app))
    nodes, by = {n["id"]: n for n in m["resolve"]["nodes"]}, {p["id"]: p for p in m["packages"]}
    todo = [m["resolve"]["root"]]
    while todo:
        i = todo.pop()
        if i in seen: continue
        seen[i] = by[i]
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
rows = []
for p in sorted(seen.values(), key=lambda p: p["name"].lower()):
    if p["source"] is None and p["name"] in ("raftmates", "raftmates-core", "raftmates-call"): continue
    d = os.path.dirname(p["manifest_path"]); refs = []
    # Libraries in C lie inside the crate that builds them, with licences and patent grants of their own.
    for f in sorted(glob.glob(d + "/*") + (glob.glob(d + "/opus/*") + glob.glob(d + "/vendor/*") + glob.glob(d + "/vendor/third_party/*/*") if p["name"].endswith("-sys") else [])):
        if re.match(r"(?i)(licen[sc]e|copying|notice|unlicense|patents)", os.path.basename(f)) and os.path.isfile(f):
            t = open(f, errors="replace").read().strip()
            # The same words with another line length are the same text.
            k = hashlib.sha1(re.sub(r"\s+", " ", t).encode()).hexdigest()
            texts.setdefault(k, (len(texts) + 1, t)); refs.append(str(texts[k][0]))
    rows.append(f"{p['name']} {p['version']}  {p['license'] or ''}  [{', '.join(refs)}]")
extra = open(os.path.join(app, "assets/licenses.txt")).read().strip()
with open(out, "w") as f:
    f.write("Raftmates: Apache-2.0\n\nFonts, icons and emoji names\n\n" + extra + "\n\nProgram parts, each with its licence and the number of the text below\n\n" + "\n".join(rows))
    for n, t in sorted(texts.values()): f.write(f"\n\n======== {n} ========\n\n{t}")
    f.write("\n")
print(len(rows), "parts,", len(texts), "texts,", os.path.getsize(out) // 1024, "KB")
