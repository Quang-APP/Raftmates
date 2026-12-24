# What was changed in the vendored crates

All are version 0.3.0 from crates.io. Each change is marked `Local patch (Raftmates)` in the code.

**gpui**: SVG drawing is behind the feature `svg`, which is off, and only the picture formats people send are built in (size). The Windows manifest comes from the app (`packaging/raftmates.manifest`). A click also calls off a tooltip that has not come up yet. `drop_guard.rs` stands in for a part of the standard library that is not stable yet. The test platform does nothing, instead of stopping, when a window is moved, minimised or zoomed.

**gpui_platform_linux**: everything that talks to D-Bus is behind the feature `desktop-services`. There is no keyring. Copied files can be pasted on X11 and Wayland. On X11, a large picture is waited for, and a program that does not answer is asked only once. On X11, letters only go to the input method while something takes text, so shortcuts work with Unikey or Bamboo switched on.

**gpui_platform_windows**: opens without Direct Manipulation where Windows does not offer it, and needs no `icuuc.dll`. Finds fonts without font sets, which Wine 9 does not have.

**gpui_renderer_wgpu**: the search for installed fonts waits until a letter needs one, which is what makes the first window quick. Emoji are always asked for from the coloured font. OpenGL is only tried when there is no Vulkan.

**gpui_renderer_d3d11**: the shaders are kept compiled in `compiled/`, because the Windows program is built on Linux, where `fxc.exe` does not run. `tools/shaders.c` makes them again.

**zed-xim-ctext**: reads the text of X11 input methods as the format is written down. Before, a word such as "cười" lost its last letter.
