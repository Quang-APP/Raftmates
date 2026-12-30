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
export binary evidence root
xvfb-run -a -s '-screen 0 1366x768x24' bash -eu <<'NATIVE'
  pid=""
  trap 'if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi' EXIT
  start() {
    "$binary" >"$evidence/$1.log" 2>&1 &
    pid=$!
    id=""
    for i in $(seq 1 80); do
      kill -0 "$pid"
      id=$(xdotool search --onlyvisible --class raftmates 2>/dev/null | head -1 || true)
      if [ -n "$id" ] && grep -q "first picture" "$evidence/$1.log"; then break; fi
      sleep .5
    done
    test -n "$id"; grep -q "first picture" "$evidence/$1.log"
  }
  capture() {
    # A mapped GPUI window may be black for a few seconds with software Vulkan.
    colors=0
    for i in $(seq 1 20); do
      kill -0 "$pid"
      xdotool mousemove --window "$id" 100 200
      sleep .5
      if import -window "$id" "$evidence/$1.png"; then
        colors=$(identify -format "%k" "$evidence/$1.png" 2>/dev/null || echo 0)
        if [[ "$colors" =~ ^[0-9]+$ ]] && [ "$colors" -gt 100 ]; then break; fi
      fi
    done
    printf "Rendered screenshot %s: %s distinct colors\n" "$1" "$colors"
    [[ "$colors" =~ ^[0-9]+$ ]] && [ "$colors" -gt 100 ]
  }
  close() {
    # Xvfb has no window manager. Send the ordinary WM close message, not a kill.
    python3 - "$id" <<'PYTHON'
import ctypes as c, sys
x = c.CDLL("libX11.so.6")
x.XOpenDisplay.argtypes = [c.c_char_p]
x.XOpenDisplay.restype = c.c_void_p
x.XInternAtom.argtypes = [c.c_void_p, c.c_char_p, c.c_int]
x.XInternAtom.restype = c.c_ulong
x.XFlush.argtypes = [c.c_void_p]
x.XCloseDisplay.argtypes = [c.c_void_p]
class Client(c.Structure):
    _fields_ = [("type", c.c_int), ("serial", c.c_ulong), ("send_event", c.c_int), ("display", c.c_void_p),
                ("window", c.c_ulong), ("message_type", c.c_ulong), ("format", c.c_int), ("data", c.c_long * 5)]
class Event(c.Union):
    _fields_ = [("client", Client), ("pad", c.c_long * 24)]
x.XSendEvent.argtypes = [c.c_void_p, c.c_ulong, c.c_int, c.c_long, c.POINTER(Event)]
d = x.XOpenDisplay(None)
assert d
w = int(sys.argv[1])
e = Event()
e.client.type, e.client.display, e.client.window = 33, d, w
e.client.message_type = x.XInternAtom(d, b"WM_PROTOCOLS", 0)
e.client.format = 32
e.client.data[0] = x.XInternAtom(d, b"WM_DELETE_WINDOW", 0)
assert x.XSendEvent(d, w, 0, 0, c.byref(e))
x.XFlush(d)
x.XCloseDisplay(d)
PYTHON
    for i in $(seq 1 40); do
      if ! kill -0 "$pid" 2>/dev/null; then wait "$pid"; pid=""; return; fi
      sleep .25
    done
    echo "Raftmates did not close normally" >&2; return 1
  }
  prefs="$RAFTMATES_HOME/prefs.json"
  start window
  xprop -id "$id" WM_CLASS >"$evidence/window-properties.txt"
  grep -qi raftmates "$evidence/window-properties.txt"
  capture installed-window
  # Actual native language toggle; fixed 400px login card centered in this isolated display.
  sleep 2
  eval "$(xdotool getwindowgeometry --shell "$id")"
  xdotool mousemove --window "$id" "$((WIDTH/2+152))" "$((HEIGHT/2-186))" click 1
  sleep 1
  capture language-selected
  python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))["en"] is True' "$prefs"
  close
  # Reinstall using the real installer, which must not touch the data home.
  before=$(sha256sum "$prefs")
  "$root/raftmates/install.sh"
  test "$before" = "$(sha256sum "$prefs")"
  # Simulate a migrated prefs file with one incompatible legacy field, not user data.
  python3 - "$prefs" <<'PYTHON'
import json, sys
from pathlib import Path
p = Path(sys.argv[1])
d = json.loads(p.read_text())
d.update(theme=2, look=3, calm=True, mute=True, voice="legacy incompatible value")
p.write_text(json.dumps(d))
PYTHON
  start restarted
  sleep 2
  capture restarted-dark-english
  # Check the actual dark login card, not just JSON. This point is within its left margin.
  eval "$(xdotool getwindowgeometry --shell "$id")"
  dark=$(convert "$evidence/restarted-dark-english.png" -format "%[fx:p{$((WIDTH/2-185)),$((HEIGHT/2-100))}.r<0.35 && p{$((WIDTH/2-185)),$((HEIGHT/2-100))}.g<0.35 && p{$((WIDTH/2-185)),$((HEIGHT/2-100))}.b<0.35]" info:)
  test "$dark" = 1
  close
  python3 - "$prefs" <<'PYTHON'
import json, sys
from pathlib import Path
p = Path(sys.argv[1])
d = json.loads(p.read_text())
assert d["en"] and d["theme"] == 2 and d["look"] == 3 and d["calm"] and d["mute"]
assert isinstance(d["voice"], dict)  # only the broken field is replaced
safe = json.loads(p.with_suffix(".last-good.json").read_text())
assert safe["en"] and safe["theme"] == 2 and not safe["texts"] and safe["draft"] is None
p.write_text("{truncated")
PYTHON
  start recovered
  sleep 2
  capture recovered-preferences
  close
  python3 -c 'import json,sys; p=json.load(open(sys.argv[1])); assert p["en"] and p["theme"]==2 and p["calm"] and p["mute"]' "$prefs"
  echo "Native language selection, graceful reopen, installer reinstall, legacy-field migration and corrupted-file recovery passed."
NATIVE
"$root/raftmates/install.sh" --remove
test ! -e "$binary"
test ! -e "$XDG_DATA_HOME/applications/raftmates.desktop"
