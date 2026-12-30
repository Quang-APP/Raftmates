#!/usr/bin/env python3
"""A manifest shared by local builds, the release bundle and in-app signature checks."""
from pathlib import Path
import argparse, hashlib, json, os, subprocess, tempfile, re

FILES = {"linux": "raftmates-linux-x86_64.tar.gz", "windows": "Raftmates-Setup.exe"}
MAX = 25 * 1024 * 1024

def canonical(manifest):
    version = manifest["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("invalid version")
    lines = ["raftmates-update-v1", version]
    for platform, name in FILES.items():
        row = manifest[platform]
        if row["file"] != name or not 0 < row["size"] < MAX or not re.fullmatch(r"[a-fA-F0-9]{64}", row["sha256"]):
            raise ValueError("invalid installer entry")
        lines.extend([platform, name, str(row["size"]), row["sha256"].lower()])
    return ("\n".join(lines) + "\n").encode()

def make(directory, version, sign=False):
    result = {"version": version}
    for platform, name in FILES.items():
        file = directory / name
        if file.is_file():
            data = file.read_bytes()
            if not 0 < len(data) < MAX:
                raise ValueError(f"invalid installer size: {name}")
            result[platform] = {"file": name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
    if sign:
        payload = canonical(result)
        private = os.environ.get("RAFTMATES_UPDATE_PRIVATE_KEY", "")
        public = os.environ.get("RAFTMATES_UPDATE_PUBLIC_KEY_HEX", "")
        if bool(private) != bool(public):
            raise ValueError("Configure both release signing secret and pinned public key, or neither.")
        if private:
            if not re.fullmatch(r"[a-fA-F0-9]{64}", public):
                raise ValueError("Invalid pinned public key")
            with tempfile.TemporaryDirectory() as tmp:
                key = Path(tmp) / "key.pem"
                key.write_text(private); key.chmod(0o600)
                der = subprocess.check_output(["openssl","pkey","-in",str(key),"-pubout","-outform","DER"])
                # RFC 8410 Ed25519 SPKI: fixed algorithm/bit-string header then the raw 32-byte public key.
                if der != bytes.fromhex("302a300506032b6570032100" + public):
                    raise ValueError("Signing secret does not match the pinned Ed25519 public key")
                msg=Path(tmp)/"message"; msg.write_bytes(payload)
                sig=subprocess.check_output(["openssl","pkeyutl","-sign","-rawin","-inkey",str(key),"-in",str(msg)])
                if len(sig)!=64: raise ValueError("Unexpected Ed25519 signature length")
                result["signature"]=sig.hex()
    return result

def main():
    p=argparse.ArgumentParser()
    p.add_argument("directory",type=Path)
    p.add_argument("version")
    p.add_argument("--sign",action="store_true")
    a=p.parse_args()
    result=make(a.directory,a.version,a.sign)
    (a.directory/"latest.json").write_text(json.dumps(result,indent=2)+"\n")

if __name__=="__main__": main()
