//! Windows builds get the star as their icon and a version resource (what Explorer shows under Properties →
//! Details), as the PyInstaller builds had. Only the MSVC toolchain the release is built with does this; the
//! GNU target used to lint from Linux has no resource compiler to ask.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/luminescent.ico");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    if !(windows && msvc) {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/luminescent.ico")
        .set("ProductName", "Luminescent")
        .set("FileDescription", "Luminescent")
        .set("InternalName", "Luminescent")
        .set("OriginalFilename", "Luminescent.exe");
    if let Err(e) = res.compile() {
        panic!("could not embed the icon and version info: {e}");
    }
}
