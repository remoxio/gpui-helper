# gpui-web

Chromium (CEF, off-screen) as a GPUI Kit view, for HTML that has to look and edit as in a browser: mail.

- `gpui_web::run_subprocess()` first in `main`, `gpui_web::init(cx)` after `gpui_kit::init(cx)`.
- `WebView::open(html, data_folder, pictures, cx)`. Chromium reaches no network; `pictures` gives it each picture by its address (`https:`, `cid:`).
- `view.run(script)`; the page answers with `gpuiWeb(text)`, which arrives as `WebViewEvent::Message`.
- Give the page a `Content-Security-Policy` without scripts, and clean foreign HTML first, as `examples/editor.js` does.

Try it: `cargo run -p gpui-web --example mail [mail.html]`; with `--check` it needs no window, tests itself and exits with 0 when right (on Linux without a display add `--ozone-platform=headless`).

Building needs CMake and Ninja and downloads CEF once; set `CEF_PATH` to a folder to keep it there. On Linux the app's `build.rs` adds the rpath as this crate's does, from `DEP_GPUI_WEB_CEF`.
The program's folder needs CEF's files beside it (about 300 MB without debug symbols).

On macOS Chromium runs only from an app bundle, with its framework and five helper apps in `Contents/Frameworks`; without them `WebView::open` gives `None`. `gpui-web/mac-app.sh` builds such a bundle for the example and runs it; `mac-chromium.sh` puts Chromium into any app's bundle, with a small helper program as `examples/helper.rs`.

CEF as downloaded is 1.5 GB on Linux, 440 MB on Windows and 340 MB on macOS. Ship the trimmed copy, about 270 to 340 MB and 100 to 130 MB compressed: `gpui-web/slim.sh` makes it for Linux and Windows, `mac-chromium.sh` trims a bundle's itself.
