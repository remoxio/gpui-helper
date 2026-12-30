// The examples load libcef.so from where cef-dll-sys put it; an app's own build.rs does the same (README.md).
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && let Ok(dir) = std::env::var("DEP_CEF_DLL_WRAPPER_CEF_DIR")
    {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
    }
}
