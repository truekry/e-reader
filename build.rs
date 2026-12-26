fn main() {
    println!("cargo:rerun-if-changed=assets/icon/e-reader.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon/e-reader.ico")
            .set("ProductName", "e-reader")
            .set("FileDescription", "e-reader - portable library")
            .set("OriginalFilename", "e-reader.exe")
            .set("LegalCopyright", "MIT License")
            .set("FileVersion", env!("CARGO_PKG_VERSION"))
            .set("ProductVersion", env!("CARGO_PKG_VERSION"));
        if let Err(err) = res.compile() {
            println!("cargo:warning=Could not embed the Windows icon resource: {err}");
        }
    }
}
