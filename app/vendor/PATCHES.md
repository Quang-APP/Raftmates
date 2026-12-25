# What was changed in the vendored crates

All are version 0.3.0 from crates.io. Each change is marked `Local patch (Raftmates)` in the code.

**gpui**: SVG drawing is behind the feature `svg`, which is off, and only the picture formats people send are built in (size). The Windows manifest comes from the app (`packaging/raftmates.manifest`). A click also calls off a tooltip that has not come up yet. `drop_guard.rs` stands in for a part of the standard library that is not stable yet. `Window::pressable` tells an element which button it stands on, so an icon can move when its button is touched. The test platform does nothing, instead of stopping, when a window is moved, minimised or zoomed.

`art.rs` adds a kind of background that a shader works out for every pixel: the seas, the faces of people without a picture and the app's mark. Its clock is one number for the window, so while water moves the last scene is presented again and no view is drawn. It stops when `keep_moving` runs out. It also draws what lies on a canvas: strokes, shapes and the dotted ground, one quad each. `with_element_opacity` is public. `between_pixels` lets a picture drift without jumping from pixel to pixel.

**gpui_platform_linux**: everything that talks to D-Bus is behind the feature `desktop-services`. There is no keyring. Copied files can be pasted on X11 and Wayland. On X11, a large picture is waited for, and a program that does not answer is asked only once. On X11, letters only go to the input method while something takes text, so shortcuts work with Unikey or Bamboo switched on.

**gpui_platform_windows**: opens without Direct Manipulation where Windows does not offer it, and needs no `icuuc.dll`. Finds fonts without font sets, which Wine 9 does not have.

**gpui_renderer_wgpu**: with `RAFTMATES_TRACE` set, every 50th picture prints what the app holds of the graphics memory. The depth buffer has 16 bits, half of what it had. the search for installed fonts waits until a letter needs one, which is what makes the first window quick. Emoji are always asked for from the coloured font. OpenGL is only tried when there is no Vulkan. A pipeline of its own draws `art`; it is made on a thread after the first frame, because drivers take long over it and the window should not wait. Its shader, after the mark `--- art ---`, is written by `tools/art.py` from `tools/art.txt`.

**gpui_renderer_d3d11**: the depth buffer has 16 bits here too. the shaders are kept compiled in `compiled/`, because the Windows program is built on Linux, where `fxc.exe` does not run. `tools/shaders.c` makes them again. `art` is drawn here too, with the vertices of the quads and a pixel shader from the same `tools/art.txt`.

**zed-xim-ctext**: reads the text of X11 input methods as the format is written down. Before, a word such as "cười" lost its last letter.

**Films** (gpui, gpui_renderer_wgpu, gpui_renderer_d3d11): a `PaintSurface` can carry a `Film`: a `Reel` that hands over its newest picture in NV12 at the moment the scene is presented. `Window::paint_film` puts one into the scene, with round corners and turned like a mirror if wanted, and `Window::show_films` presents the last scene again, so 30 pictures a second draw no view. The shaders turn BT.709 into RGB, average when a picture is shown smaller, and sharpen edges (Catmull-Rom) when it is shown larger. On macOS surfaces are as they were.

**str0m-rust-crypto** (0.7.0): the certificate of a call is made with `ring`, which the app uses anyway, in place of a second encryption library.
