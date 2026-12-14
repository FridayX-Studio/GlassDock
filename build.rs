fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "GlassDock");
        res.set("FileDescription", "GlassDock - Liquid Glass File Box");
        res.set("LegalCopyright", "Copyright (c) 2026 GlassDock Contributors");
        res.compile().expect("failed to embed Windows resources");
    }
}
