fn main() {
    println!("cargo:rerun-if-changed=assets/notepad.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/notepad.ico");
        resource.set("FileDescription", "Notepad");
        resource.set("ProductName", "Notepad");
        resource
            .compile()
            .expect("failed to embed the Windows icon resource");
    }
}
