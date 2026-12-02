//! Windows only: embed the app icon and version information into `sshrr.exe`, so Explorer, the
//! taskbar and the file's Properties show them.
//!
//! Elsewhere this does nothing. A missing resource compiler is a warning, so a cross build still
//! links, unless `SSHRR_REQUIRE_WINRES=1` (set by the release packaging) makes it an error.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/app-icon/sshrr.ico");
    println!("cargo:rerun-if-env-changed=SSHRR_REQUIRE_WINRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/app-icon/sshrr.ico")
        .set("ProductName", "sshrr")
        .set("FileDescription", "sshrr SSH client")
        .set("LegalCopyright", "Copyright (c) the sshrr contributors. MIT OR Apache-2.0.")
        .set("OriginalFilename", "sshrr.exe")
        .set("InternalName", "sshrr");
    if let Err(e) = res.compile() {
        if std::env::var_os("SSHRR_REQUIRE_WINRES").is_some() {
            println!("cargo:warning=embedding Windows resources failed: {e}");
            std::process::exit(1);
        }
        println!("cargo:warning=sshrr.exe built without its icon and version resources: {e}");
    }
}
