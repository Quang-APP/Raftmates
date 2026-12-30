#!/usr/bin/env bash
# Runs only on a disposable CI runner; real package, isolated HOME/data, actual X11 window.
set -euo pipefail
archive=$(realpath "$1")
evidence=$(realpath -m "$2")
mkdir -p "$evidence"
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
export HOME="$root/home" XDG_DATA_HOME="$root/data" RAFTMATES_HOME="$root/session"
mkdir -p "$HOME" "$XDG_DATA_HOME"
tar -xzf "$archive" -C "$root"
"$root/raftmates/install.sh"
binary="$HOME/.local/lib/raftmates/raftmates"
"$binary" --version | tee "$evidence/version.txt"
test -x "$binary"
test -f "$XDG_DATA_HOME/icons/hicolor/256x256/apps/raftmates.png"
export RAFTMATES_TRACE=1 GDK_BACKEND=x11
# Software Vulkan, not a real GPU claim. GPUI must reach its ordinary first frame.
icd=$(find /usr/share/vulkan/icd.d -name 'lvp_icd*.json' | head -1)
test -n "$icd"
export VK_ICD_FILENAMES="$icd" VK_DRIVER_FILES="$icd"
unset WAYLAND_DISPLAY
export binary evidence
xvfb-run -a -s '-screen 0 1366x768x24' bash -eu -c '
  "$binary" >"$evidence/window.log" 2>&1 &
  pid=$!
  trap "kill $pid 2>/dev/null || true; wait $pid 2>/dev/null || true" EXIT
  for i in $(seq 1 80); do
    kill -0 "$pid"
    id=$(xdotool search --onlyvisible --class raftmates 2>/dev/null | head -1 || true)
    if [ -n "$id" ] && grep -q "first picture" "$evidence/window.log"; then break; fi
    sleep .5
  done
  test -n "$id"; grep -q "first picture" "$evidence/window.log"
  xprop -id "$id" WM_CLASS >"$evidence/window-properties.txt"
  grep -qi raftmates "$evidence/window-properties.txt"
  # A mapped GPUI window can remain black for a few seconds with software Vulkan.
  # Do not count a blank image as visual evidence, even after the first-picture trace.
  colors=0
  for i in $(seq 1 20); do
    kill -0 "$pid"
    xdotool mousemove --window "$id" 100 200
    sleep .5
    if import -window "$id" "$evidence/installed-window.png"; then
      colors=$(identify -format "%k" "$evidence/installed-window.png" 2>/dev/null || echo 0)
      if [[ "$colors" =~ ^[0-9]+$ ]] && [ "$colors" -gt 100 ]; then break; fi
    fi
  done
  printf "Rendered screenshot: %s distinct colors\n" "$colors"
  [[ "$colors" =~ ^[0-9]+$ ]] && [ "$colors" -gt 100 ]
'
"$root/raftmates/install.sh" --remove
test ! -e "$binary"
test ! -e "$XDG_DATA_HOME/applications/raftmates.desktop"
