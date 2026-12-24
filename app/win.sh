#!/bin/sh
# Builds for Windows from Linux: win.sh build --release
# Needs mingw-w64 and: rustup target add x86_64-pc-windows-gnu
# Without rustup, RAFTMATES_WIN_RUSTC can name a compiler that has its library's source; the library is then built along.
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-target-win}
if [ -n "${RAFTMATES_WIN_RUSTC:-}" ]; then
    export RUSTC=$RAFTMATES_WIN_RUSTC RUSTC_BOOTSTRAP=1
    exec cargo "$@" -Zbuild-std=std,panic_abort -Zbuild-std-features= --target x86_64-pc-windows-gnu
fi
exec cargo "$@" --target x86_64-pc-windows-gnu
