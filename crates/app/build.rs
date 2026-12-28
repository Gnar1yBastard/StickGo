//! Gives the Windows executable its icon, version information and manifest.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        println!("cargo::rerun-if-changed=../../assets/icon.ico");
        println!("cargo::rerun-if-changed=stickgo.manifest");
        winresource::WindowsResource::new()
            .set_icon("../../assets/icon.ico")
            .set_manifest(include_str!("stickgo.manifest"))
            .set("ProductName", "StickGo")
            .set("FileDescription", "StickGo")
            .set("CompanyName", "Gnar1yBastard")
            .set("OriginalFilename", "stickgo.exe")
            .compile()
            .expect("cannot add the Windows resources");
    }
}
