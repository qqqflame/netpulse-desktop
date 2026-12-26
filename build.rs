fn main() {
    println!("cargo:rerun-if-changed=assets/icon/NetPulse.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");
    // The official Windows build runs on a Windows host with the Windows SDK.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/icon/NetPulse.ico")
            .set("ProductName", "NetPulse")
            .set("FileDescription", "NetPulse")
            .set("LegalCopyright", "Copyright (c) 2026 qqqflame")
            .compile()
            .expect("embed NetPulse Windows resources");
    }
}
