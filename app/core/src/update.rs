//! Release manifests are authenticated independently of the group's server.
use serde_json::Value;

pub const FILES: [(&str, &str); 2] = [("linux", "raftmates-linux-x86_64.tar.gz"), ("windows", "Raftmates-Setup.exe")];
pub const MAX_INSTALLER: u64 = 25 * 1024 * 1024;

pub fn hex(s: &str, bytes: usize) -> Option<Vec<u8>> {
    if s.len() != bytes * 2 || !s.bytes().all(|x| x.is_ascii_hexdigit()) { return None; }
    (0..bytes).map(|i| u8::from_str_radix(&s[i*2..i*2+2],16).ok()).collect()
}
pub fn version(s: &str) -> Option<[u32; 3]> {
    let mut n = s.split('.');
    let v = [n.next()?.parse().ok()?, n.next()?.parse().ok()?, n.next()?.parse().ok()?];
    n.next().is_none().then_some(v)
}
pub fn entry<'a>(v: &'a Value, platform: &str) -> Option<(&'a str, u64, &'a str)> {
    let row = v.get(platform)?;
    let expected = FILES.iter().find(|(k, _)| *k == platform)?.1;
    let file = row.get("file")?.as_str().filter(|x| *x == expected)?;
    let size = row.get("size")?.as_u64().filter(|n| (1..MAX_INSTALLER).contains(n))?;
    let digest = row.get("sha256")?.as_str()?;
    hex(digest, 32)?;
    Some((file,size,digest))
}
/// Stable, explicit signed representation (order and separators match tools/release_manifest.py).
pub fn message(v: &Value) -> Option<Vec<u8>> {
    let ver = v.get("version")?.as_str()?;
    version(ver)?;
    let mut text = format!("raftmates-update-v1\n{ver}\n");
    for (platform, _) in FILES {
        let (file,size,digest) = entry(v,platform)?;
        text.push_str(&format!("{platform}\n{file}\n{size}\n{}\n",digest.to_ascii_lowercase()));
    }
    Some(text.into_bytes())
}
pub fn signed(v: &Value, public_key: &str) -> bool {
    let Some(key) = hex(public_key,32) else { return false };
    let Some(sig) = v.get("signature").and_then(Value::as_str).and_then(|s|hex(s,64)) else { return false };
    let Some(payload) = message(v) else { return false };
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519,key).verify(&payload,&sig).is_ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    use ring::{signature::{Ed25519KeyPair,KeyPair},rand::SystemRandom};
    use serde_json::json;
    fn to_hex(b:&[u8])->String { b.iter().map(|x|format!("{x:02x}")).collect() }
    #[test]
    fn manifests_pin_signer_and_every_installation_byte() {
        let pkcs = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(pkcs.as_ref()).unwrap();
        let public = to_hex(key.public_key().as_ref());
        let digest = crate::io::sha256_hex(b"example");
        let mut v = json!({"version":"99.1.0","linux":{"file":FILES[0].1,"size":7,"sha256":digest},"windows":{"file":FILES[1].1,"size":7,"sha256":digest}});
        assert!(!signed(&v,&public));
        v["signature"]=json!(to_hex(key.sign(&message(&v).unwrap()).as_ref()));
        assert!(signed(&v,&public));
        assert!(!signed(&v,&"00".repeat(32)));
        let mut bad=v.clone();bad["linux"]["size"]=json!(8);assert!(!signed(&bad,&public));
        let mut bad=v.clone();bad["windows"]["sha256"]=json!("00".repeat(32));assert!(!signed(&bad,&public));
        let mut bad=v.clone();bad["version"]=json!("99.1.bad");assert!(!signed(&bad,&public));
        v["linux"]["file"]=json!("../payload");assert!(!signed(&v,&public));
    }
}
