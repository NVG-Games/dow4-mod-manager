//! Embeds the icon and the "Properties → Details" text into the Windows exe.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/icon.ico")
        .set("ProductName", "DoW4 Mod Manager")
        .set("FileDescription", "DoW4 Mod Manager")
        .set("CompanyName", "NVG Games")
        .set("LegalCopyright", "MIT License. Copyright (c) 2026 NVG Games")
        .set("OriginalFilename", "DoW4ModManager.exe");
    if let Err(error) = resource.compile() {
        // The MSVC toolchain always has a resource compiler, so a failure there is a real error.
        // A bare MinGW toolchain may lack `windres`; such a build still works, just without the icon.
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            panic!("cannot embed the Windows resources: {error}");
        }
        println!("cargo:warning=building without the exe icon: {error}");
    }
}
