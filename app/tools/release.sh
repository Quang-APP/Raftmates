#!/bin/sh
# Builds what friends install and puts it where the server hands it out: server/site/download.
#   tools/release.sh            Linux and Windows
#   tools/release.sh linux      only one of them
# They are not in git. The next "cf deploy" publishes it, and every open app offers the update by itself.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=../server/site/download
what=${1:-all}
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
python3 tools/licenses.py . "$tmp/licenses.txt"
# Both at the same time: the last step of each keeps only one core busy.
win=
if [ "$what" != linux ]; then ./win.sh build --release --locked & win=$!; fi
if [ "$what" != windows ]; then
    cargo build --release --locked
    mkdir "$tmp/raftmates"
    cp target/release/raftmates packaging/install.sh packaging/raftmates.desktop packaging/raftmates.png "$tmp/licenses.txt" "$tmp/raftmates/"
    # Bè 1.0.0 looks for its own name when it updates itself. A hard link costs nothing.
    mkdir "$tmp/be"
    ln "$tmp/raftmates/raftmates" "$tmp/be/be"
    tar -C "$tmp" --owner=0 --group=0 -c raftmates be | gzip -9n > "$out/raftmates-linux-x86_64.tar.gz"
fi
if [ "$what" != linux ]; then
    wait "$win"
    python3 tools/verify_windows_pe.py target-win/x86_64-pc-windows-gnu/release/raftmates.exe
    makensis -V2 -DVERSION="$version" -DEXE="$PWD/target-win/x86_64-pc-windows-gnu/release/raftmates.exe" -DLICENSES="$tmp/licenses.txt" -DOUT="$PWD/$out/Raftmates-Setup.exe" packaging/raftmates.nsi
fi
python3 - "$out" "$version" <<'P'
import json, os, sys
out, version = sys.argv[1:]
v = {"version": version}
for k, f in (("windows", "Raftmates-Setup.exe"), ("linux", "raftmates-linux-x86_64.tar.gz")):
    p = os.path.join(out, f)
    if os.path.exists(p):
        v[k] = {"file": f, "size": os.path.getsize(p)}
        # A file of a free Cloudflare deployment may be 25 MiB at most.
        assert v[k]["size"] < 25 * 1024 * 1024, f + " is too large"
json.dump(v, open(os.path.join(out, "latest.json"), "w"), indent=2)
print(json.dumps(v))
P
