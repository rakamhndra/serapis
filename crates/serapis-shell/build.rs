#[cfg(windows)]
use std::env;
#[cfg(windows)]
use std::path::Path;

#[path = "../../tools/windows/build_target.rs"]
mod build_target;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=../../assets/brand/serapis.ico");
    println!("cargo:rerun-if-changed=../../tools/windows/build_target.rs");
    #[cfg(windows)]
    if build_target::is_windows_target(env::var("CARGO_CFG_TARGET_OS").ok().as_deref()) {
        windows_reactor_setup::as_self_contained();
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:api-ms-win-appmodel-runtime-l1-1-5.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
        embed_resource()?;
    }
    Ok(())
}

#[cfg(windows)]
fn embed_resource() -> Result<(), Box<dyn std::error::Error>> {
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/brand/serapis.ico");
    let icon = icon.to_str().ok_or("icon path is not valid UTF-8")?;
    let numeric = build_target::numeric_version(env!("CARGO_PKG_VERSION"))
        .ok_or("package version cannot be packed into a Windows version resource")?;

    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(icon)
        .set("ProductName", "Serapis")
        .set("FileDescription", "Serapis shell")
        .set("OriginalFilename", "serapis-shell.exe")
        .set("InternalName", "serapis-shell")
        .set("LegalCopyright", "Copyright (c) Serapis contributors")
        .set_version_info(winresource::VersionInfo::FILEVERSION, numeric)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, numeric);
    resource.compile()?;
    Ok(())
}
