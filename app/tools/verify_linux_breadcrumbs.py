#!/usr/bin/env python3
"""Native installed Linux regression under Xvfb + Openbox, using only the synthetic fixture."""
import argparse
import ctypes as c
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile
import time


def run(*args, env, timeout=15):
    return sp.check_output(args, text=True, env=env, timeout=timeout).strip()


def wm_state(window, action, atoms):
    """Send the same EWMH window-state request a desktop window manager handles."""
    x = c.CDLL("libX11.so.6")
    x.XOpenDisplay.argtypes = [c.c_char_p]
    x.XOpenDisplay.restype = c.c_void_p
    x.XDefaultRootWindow.argtypes = [c.c_void_p]
    x.XDefaultRootWindow.restype = c.c_ulong
    x.XInternAtom.argtypes = [c.c_void_p, c.c_char_p, c.c_int]
    x.XInternAtom.restype = c.c_ulong
    x.XFlush.argtypes = [c.c_void_p]
    x.XCloseDisplay.argtypes = [c.c_void_p]

    class Client(c.Structure):
        _fields_ = [("type", c.c_int), ("serial", c.c_ulong), ("send_event", c.c_int),
                    ("display", c.c_void_p), ("window", c.c_ulong), ("message_type", c.c_ulong),
                    ("format", c.c_int), ("data", c.c_long * 5)]

    class Event(c.Union):
        _fields_ = [("client", Client), ("pad", c.c_long * 24)]

    x.XSendEvent.argtypes = [c.c_void_p, c.c_ulong, c.c_int, c.c_long, c.POINTER(Event)]
    d = x.XOpenDisplay(None)
    assert d, "cannot open X11 display"
    try:
        e = Event()
        e.client.type, e.client.display, e.client.window = 33, d, int(window)
        e.client.message_type = x.XInternAtom(d, b"_NET_WM_STATE", 0)
        e.client.format = 32
        e.client.data[0] = action
        for i, atom in enumerate(atoms, 1):
            e.client.data[i] = x.XInternAtom(d, atom.encode(), 0)
        e.client.data[3] = 2  # pager/desktop client source
        assert x.XSendEvent(d, x.XDefaultRootWindow(d), 0, (1 << 19) | (1 << 20), c.byref(e))
        x.XFlush(d)
    finally:
        x.XCloseDisplay(d)


def stop(process):
    if process and process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except sp.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("archive", type=Path, help="release tar.gz or locally built executable")
    parser.add_argument("fixture", type=Path)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("--binary", action="store_true")
    args = parser.parse_args()
    evidence = args.evidence.resolve()
    evidence.mkdir(parents=True, exist_ok=True)
    sample = json.loads(args.fixture.read_text())
    issue = next(i for i in sample["issues"] if i.get("parentId") and i.get("projectId"))
    parent = next(i for i in sample["issues"] if i["id"] == issue["parentId"])
    prefix = sample["workspace"][0]["key"]
    url = "http://127.0.0.1:9"  # intentionally refused; never connect to real user data
    child_url = f"{url}/issue/{prefix}-{issue['number']}"
    parent_url = f"{url}/issue/{prefix}-{parent['number']}"
    max_atoms = ["_NET_WM_STATE_MAXIMIZED_VERT", "_NET_WM_STATE_MAXIMIZED_HORZ"]
    fullscreen = ["_NET_WM_STATE_FULLSCREEN"]

    with tempfile.TemporaryDirectory(prefix="raftmates-breadcrumb-") as tmp:
        root = Path(tmp)
        home, data, session, runtime, config, cache = [root / n for n in ["home", "data", "session", "runtime", "config", "cache"]]
        for path in [home, data, session, runtime, config, cache]:
            path.mkdir(mode=0o700)
        env = os.environ.copy()
        env.update(HOME=str(home), XDG_DATA_HOME=str(data), RAFTMATES_HOME=str(session),
                   XDG_RUNTIME_DIR=str(runtime), XDG_CONFIG_HOME=str(config), XDG_CACHE_HOME=str(cache),
                   RAFTMATES_TRACE="1", GDK_BACKEND="x11",
                   NO_PROXY="127.0.0.1,localhost")
        env.pop("WAYLAND_DISPLAY", None)
        # Production CI installs Openbox; a local QA sysroot can point at its bundled theme.
        if os.environ.get("RAFTMATES_QA_OPENBOX_THEME"):
            shutil.copytree(os.environ["RAFTMATES_QA_OPENBOX_THEME"], home / ".themes" / "Clearlooks")
        icds = list(Path("/usr/share/vulkan/icd.d").glob("lvp_icd*.json"))
        if not env.get("VK_ICD_FILENAMES") and icds:
            env.update(VK_ICD_FILENAMES=str(icds[0]), VK_DRIVER_FILES=str(icds[0]))
        if args.binary:
            binary = args.archive.resolve()
        else:
            sp.run(["tar", "-xzf", str(args.archive.resolve()), "-C", str(root)], env=env, check=True)
            sp.run([str(root / "raftmates" / "install.sh")], env=env, check=True)
            binary = home / ".local" / "lib" / "raftmates" / "raftmates"
        (session / "cache.json").write_text(json.dumps(sample))
        (session / "session.json").write_text(json.dumps({"url": url, "me": sample["me"],
                                                         "key": list(b"synthetic-fixture-token")}))
        (session / "prefs.json").write_text(json.dumps({"en": True, "theme": 1, "calm": True,
                                                       "no_splash": True, "server": url,
                                                       "size": [120, 90, 1280, 820, False]}))
        wm = app = None
        try:
            wm_cmd = ["openbox"]
            if os.environ.get("RAFTMATES_QA_OPENBOX_CONFIG"):
                wm_cmd += ["--config-file", os.environ["RAFTMATES_QA_OPENBOX_CONFIG"]]
            with (evidence / "openbox.log").open("wb") as wm_log:
                wm = sp.Popen(wm_cmd, env=env, stdout=wm_log, stderr=sp.STDOUT)
            time.sleep(1)
            assert wm.poll() is None, "Openbox did not start"
            assert "window id" in run("xprop", "-root", "_NET_SUPPORTING_WM_CHECK", env=env)
            app_log = evidence / "native.log"
            with app_log.open("wb") as log:
                app = sp.Popen([str(binary), child_url], env=env, stdout=log, stderr=sp.STDOUT)
            window = None
            for _ in range(80):
                assert app.poll() is None, "Raftmates exited before first frame"
                try:
                    found = run("xdotool", "search", "--onlyvisible", "--class", "raftmates", env=env)
                    if found and "first picture" in app_log.read_text(errors="replace"):
                        window = found.splitlines()[0]
                        break
                except sp.CalledProcessError:
                    pass
                time.sleep(0.25)
            assert window, "no actual native window"
            time.sleep(3)

            def geometry():
                values = dict(line.split("=", 1) for line in
                              run("xdotool", "getwindowgeometry", "--shell", window, env=env).splitlines())
                states = run("xprop", "-id", window, "_NET_WM_STATE", env=env)
                return (int(values["X"]), int(values["Y"]), int(values["WIDTH"]), int(values["HEIGHT"]),
                        tuple(a for a in max_atoms + fullscreen if a in states))

            def capture(label):
                # Moving the pointer after click is essential: the old drag grab followed it.
                w, h = geometry()[2:4]
                run("xdotool", "mousemove", "--window", window, "10", str(min(h - 10, 700)), env=env)
                time.sleep(0.45)
                path = evidence / f"{label}.png"
                run("import", "-window", window, str(path), env=env)
                assert int(run("identify", "-format", "%k", str(path), env=env)) > 100
                return path

            def header_offset(path):
                # The offline banner can appear/disappear while the fixture retries loopback.
                # Its solid light-grey background at the left margin gives its actual height.
                raw = sp.check_output(["convert", str(path), "-crop", "1x90+250+0", "+repage",
                                       "-depth", "8", "rgb:-"], env=env, timeout=15)
                white = bytes([255, 255, 255])
                offset = next((i for i in range(90) if raw[3*i:3*i+3] == white), None)
                assert offset is not None and 0 <= offset <= 60, ("unrecognized header", offset)
                return offset

            def fingerprint(path, w):
                # Normalize the optional network banner; compare the actual issue title.
                y = 62 + header_offset(path)
                return sp.check_output(["convert", str(path), "-crop", f"{min(680, w-270)}x65+260+{y}",
                                        "+repage", "-depth", "8", "rgb:-"], env=env, timeout=15)

            def delta(a, b):
                assert len(a) == len(b)
                return sum(x != y for x, y in zip(a, b))

            def link(target):
                # Standard single-instance entry point, never direct state mutation.
                sp.run([str(binary), target], env=env, check=True, timeout=15, stdout=sp.DEVNULL)
                time.sleep(0.55)

            def unchanged(want, label):
                got = geometry()
                print(f"{label}: {got}", flush=True)
                assert got == want, f"window moved/resized/state changed during {label}: {want} -> {got}"

            run("xdotool", "windowactivate", "--sync", window, env=env)
            for name, dimensions in [("normal", (1280, 820)), ("compact", (760, 480)),
                                     ("maximized", None), ("fullscreen", None)]:
                wm_state(window, 0, max_atoms)
                wm_state(window, 0, fullscreen)
                time.sleep(0.35)
                if dimensions:
                    run("xdotool", "windowsize", window, str(dimensions[0]), str(dimensions[1]), env=env)
                    run("xdotool", "windowmove", window, "120", "90", env=env)
                else:
                    wm_state(window, 1, max_atoms if name == "maximized" else fullscreen)
                time.sleep(0.85)
                g = geometry()
                if dimensions:
                    assert g[2:4] == dimensions, (name, g)
                else:
                    assert set(g[4]) == set(max_atoms if name == "maximized" else fullscreen), (name, g)
                w = g[2]
                # References come from the existing app's real native deep-link entry point.
                link(child_url)
                child_image = capture(f"{name}-child")
                unchanged(g, f"{name} reference child")
                link(parent_url)
                parent_image = capture(f"{name}-parent-reference")
                unchanged(g, f"{name} reference parent")
                want_child = fingerprint(child_image, w)
                want_parent = fingerprint(parent_image, w)
                separation = delta(want_child, want_parent)
                assert separation > 400, "fixture title screenshots must distinguish the two routes"

                def check_route(label, expected, other):
                    path = capture(label)
                    unchanged(g, label)
                    got = fingerprint(path, w)
                    # The static title should be much closer to the intended route than to its sibling.
                    assert delta(got, expected) < min(delta(got, other), max(100, separation // 5)), label

                # Known fixture titlebar positions; compact labels shrink but remain individually clickable.
                crumb_x = 465 if name == "compact" else 545
                for attempt, count in enumerate([1, 2, 1], 1):
                    link(child_url)
                    before_click = capture(f"{name}-preclick-{attempt}")
                    offset = header_offset(before_click)
                    run("xdotool", "mousemove", "--window", window, str(crumb_x), str(24+offset), env=env)
                    run("xdotool", "click", "--repeat", str(count), "--delay", "70", "1", env=env)
                    time.sleep(0.4)
                    after_click = capture(f"{name}-click-check-{attempt}")
                    unchanged(g, f"{name} click {attempt}")
                    # Only if the optional network banner moved between the captured frame and click,
                    # and the exact child title is still visible, retry on the relocated hit area.
                    actual = fingerprint(after_click, w)
                    if header_offset(after_click) != offset and delta(actual, want_child) < 100:
                        run("xdotool", "mousemove", "--window", window, str(crumb_x), str(24+header_offset(after_click)), env=env)
                        run("xdotool", "click", "--repeat", str(count), "--delay", "70", "1", env=env)
                        time.sleep(0.4)
                    check_route(f"{name}-breadcrumb-{attempt}-clicks{count}", want_parent, want_child)
                    run("xdotool", "key", "alt+Left", env=env)
                    time.sleep(0.35)
                    check_route(f"{name}-back-{attempt}", want_child, want_parent)
                    run("xdotool", "key", "alt+Right", env=env)
                    time.sleep(0.35)
                    check_route(f"{name}-forward-{attempt}", want_parent, want_child)
            # Deliberate blank-titlebar move and double-click are still normal desktop behavior.
            # Test both so a workaround that merely disables dragging cannot pass.
            wm_state(window, 0, fullscreen)
            wm_state(window, 0, max_atoms)
            time.sleep(0.5)
            run("xdotool", "windowsize", window, "1280", "820", env=env)
            run("xdotool", "windowmove", window, "120", "90", env=env)
            time.sleep(0.65)
            link(parent_url)
            g = geometry()
            assert g[2:4] == (1280, 820) and not g[4]
            before_drag = capture("intentional-drag-before")
            run("xdotool", "mousemove", "--window", window, "900", str(24+header_offset(before_drag)), env=env)
            run("xdotool", "mousedown", "1", env=env)
            time.sleep(0.12)
            run("xdotool", "mousemove_relative", "--", "15", "12", env=env)
            time.sleep(0.22)
            run("xdotool", "mousemove_relative", "--", "90", "35", env=env)
            time.sleep(0.2)
            run("xdotool", "mouseup", "1", env=env)
            time.sleep(0.5)
            moved = geometry()
            assert moved[2:] == g[2:] and abs(moved[0]-g[0])+abs(moved[1]-g[1]) > 40, (g, moved)
            after_drag = capture("intentional-drag-after")
            unchanged(moved, "intentional drag released")
            print("Deliberate drag", g, "->", moved, flush=True)
            run("xdotool", "mousemove", "--window", window, "900", str(24+header_offset(after_drag)), env=env)
            run("xdotool", "click", "--repeat", "2", "--delay", "70", "1", env=env)
            time.sleep(0.75)
            maximized = geometry()
            assert set(maximized[4]) == set(max_atoms), maximized
            max_image = capture("intentional-maximize")
            run("xdotool", "mousemove", "--window", window, "900", str(24+header_offset(max_image)), env=env)
            run("xdotool", "click", "--repeat", "2", "--delay", "70", "1", env=env)
            time.sleep(0.75)
            restored = geometry()
            assert restored[2:4] == (1280, 820) and not restored[4], restored
            capture("intentional-restore")
            print("Deliberate maximize and restore", maximized, "->", restored, flush=True)
            print("Native breadcrumb navigation preserves position, size, maximize/fullscreen and history.", flush=True)
        finally:
            stop(app)
            stop(wm)


if __name__ == "__main__":
    main()
