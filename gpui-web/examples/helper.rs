// macOS only: the small program in the bundle's helper apps, where Chromium's renderer and others run.
fn main() {
    gpui_web::run_subprocess();
}
