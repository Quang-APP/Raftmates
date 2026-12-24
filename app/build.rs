//! Makes the release small, and gives the Windows program its icon, version and manifest.
use std::{env, path::PathBuf, process::Command};

fn main() {
    for f in ["build.rs", "tools/no-unwind.ld", "packaging/raftmates.rc", "packaging/raftmates.ico", "packaging/raftmates.manifest"] { println!("cargo::rerun-if-changed={f}"); }
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    // PROFILE also says "release" for the profile "fast", whose tests have to unwind.
    let release = PathBuf::from(env::var("OUT_DIR").unwrap()).ancestors().nth(3).is_some_and(|p| p.ends_with("release"));
    if os == "linux" && release && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        // Functions with the same machine code become one; relocations are packed (needs glibc 2.36, from 2022).
        for o in ["--icf=all", "--gc-sections", "-O2", "-z,pack-relative-relocs", "--no-eh-frame-hdr"] { println!("cargo::rustc-link-arg-bins=-Wl,{o}"); }
        println!("cargo::rustc-link-arg-bins=-Wl,-T,{root}/tools/no-unwind.ld");
    }
    if os == "windows" {
        let v = env::var("CARGO_PKG_VERSION").unwrap();
        let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("raftmates-res.o");
        let tool = if cfg!(windows) { "windres" } else { "x86_64-w64-mingw32-windres" };
        let done = Command::new(tool).current_dir(format!("{root}/packaging")).arg(format!("-DVER_COMMA={},0", v.replace('.', ","))).arg(format!("-DVER_TEXT=\\\"{v}\\\"")).args(["-O", "coff", "raftmates.rc"]).arg(&out).status();
        match done { Ok(s) if s.success() => println!("cargo::rustc-link-arg-bins={}", out.display()), _ if release => panic!("{tool} is needed for the icon and version of the Windows program"), e => println!("cargo::warning=no icon in the program: {tool} did not run ({e:?})") }
    }
}
