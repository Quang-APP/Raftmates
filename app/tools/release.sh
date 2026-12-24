#!/bin/sh
# Builds what friends install and puts it where the server hands it out: server/site/download.
#   tools/release.sh            Linux and Windows
#   tools/release.sh linux      only one of them
# The next "cf deploy" publishes it, and every open app offers the update by itself.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=../server/site/download
what=${1:-all}
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
python3 tools/licenses.py . "$tmp/licenses.txt"
if [ "$what" != windows ]; then
    cargo build --release --locked
    mkdir "$tmp/be"
    cp target/release/be packaging/install.sh packaging/be.desktop packaging/be.svg packaging/be.png "$tmp/licenses.txt" "$tmp/be/"
    tar -C "$tmp" --owner=0 --group=0 -c be | gzip -9n > "$out/be-linux-x86_64.tar.gz"
fi
if [ "$what" != linux ]; then
    ./win.sh build --release --locked
    makensis -V2 -DVERSION="$version" -DEXE="$PWD/target-win/x86_64-pc-windows-gnu/release/be.exe" -DLICENSES="$tmp/licenses.txt" -DOUT="$PWD/$out/Be-Setup.exe" packaging/be.nsi
fi
python3 - "$out" "$version" <<'P'
import json, os, sys
out, version = sys.argv[1:]
v = {"version": version}
for k, f in (("windows", "Be-Setup.exe"), ("linux", "be-linux-x86_64.tar.gz")):
    p = os.path.join(out, f)
    if os.path.exists(p):
        v[k] = {"file": f, "size": os.path.getsize(p)}
        # A file of a free Cloudflare deployment may be 25 MiB at most.
        assert v[k]["size"] < 25 * 1024 * 1024, f + " is too large"
json.dump(v, open(os.path.join(out, "latest.json"), "w"), indent=2)
print(json.dumps(v))
P
