import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import release_manifest as manifest

class ReleaseManifestTest(unittest.TestCase):
    def test_unsigned_and_pinned_ed25519_signing(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)
            for k,name in manifest.FILES.items(): (path/name).write_bytes(k.encode())
            with patch.dict(os.environ, {"RAFTMATES_UPDATE_PRIVATE_KEY":"","RAFTMATES_UPDATE_PUBLIC_KEY_HEX":""}):
                unsigned=manifest.make(path,"1.8.4",True)
                assert "signature" not in unsigned
            assert unsigned["linux"]["sha256"]==hashlib.sha256(b"linux").hexdigest()
            key=path/"key.pem"
            subprocess.run(["openssl","genpkey","-algorithm","ED25519","-out",str(key)],check=True)
            pub=path/"pub.pem"
            subprocess.run(["openssl","pkey","-in",str(key),"-pubout","-out",str(pub)],check=True)
            der=subprocess.check_output(["openssl","pkey","-in",str(key),"-pubout","-outform","DER"])
            with patch.dict(os.environ, {"RAFTMATES_UPDATE_PRIVATE_KEY":key.read_text(),"RAFTMATES_UPDATE_PUBLIC_KEY_HEX":der[-32:].hex()}):
                signed=manifest.make(path,"1.8.4",True)
            msg=path/"message";msg.write_bytes(manifest.canonical(signed))
            sig=path/"sig";sig.write_bytes(bytes.fromhex(signed["signature"]))
            subprocess.run(["openssl","pkeyutl","-verify","-rawin","-pubin","-inkey",str(pub),"-in",str(msg),"-sigfile",str(sig)],check=True)
            signed["linux"]["size"]+=1;msg.write_bytes(manifest.canonical(signed))
            assert subprocess.run(["openssl","pkeyutl","-verify","-rawin","-pubin","-inkey",str(pub),"-in",str(msg),"-sigfile",str(sig)],capture_output=True).returncode != 0
            with patch.dict(os.environ, {"RAFTMATES_UPDATE_PRIVATE_KEY":key.read_text(),"RAFTMATES_UPDATE_PUBLIC_KEY_HEX":"00"*32}):
                with self.assertRaises(ValueError): manifest.make(path,"1.8.4",True)
