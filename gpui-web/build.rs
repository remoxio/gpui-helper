// The examples load libcef.so from where cef-dll-sys put it; an app's own build.rs does the same with
// DEP_GPUI_WEB_CEF (README.md).
fn main() {
    let Ok(dir) = std::env::var("DEP_CEF_DLL_WRAPPER_CEF_DIR") else {
        return;
    };
    println!("cargo:cef={dir}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
    }
}
