#!/bin/sh
# Builds for Windows from Linux: win.sh build --release
# Until our GNU toolchain is upgraded, pin the last Rust without native Windows-GNU TLS.
# Rust 1.101 emits section-relative TLS offsets that Ubuntu 24.04's old GNU linker
# wrongly puts in .reloc; ASLR corrupts the offsets at startup (Raftmates 1.8.2).
# Upgrade only with a supported toolchain (binutils >= 2.44, GCC >= 14.2, MinGW-w64 >= 12
# or MSVC), tools/verify_windows_pe.py + native Windows startup tests.
# Needs mingw-w64 and: rustup toolchain install $(./win.sh --toolchain) --target x86_64-pc-windows-gnu
# Without rustup, RAFTMATES_WIN_RUSTC can name a compiler that has its library's source; the library is then built along.
toolchain=1.100.1
if [ "${1:-}" = --toolchain ]; then printf '%s\n' "$toolchain"; exit 0; fi
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-target-win}
if [ -n "${RAFTMATES_WIN_RUSTC:-}" ]; then
    export RUSTC=$RAFTMATES_WIN_RUSTC RUSTC_BOOTSTRAP=1
    exec cargo "$@" -Zbuild-std=std,panic_abort -Zbuild-std-features= --target x86_64-pc-windows-gnu
fi
exec cargo "+$toolchain" "$@" --target x86_64-pc-windows-gnu
