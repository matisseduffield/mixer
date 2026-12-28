fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=src/lib.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // The name is written down once, in lib.rs.
        let lib = std::fs::read_to_string("src/lib.rs").expect("src/lib.rs");
        let name = lib.split("const NAME: &str = \"").nth(1).and_then(|rest| rest.split('"').next()).expect("NAME in src/lib.rs");
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon.ico");
        resource.set("ProductName", name).set("FileDescription", name).set("OriginalFilename", &format!("{name}.exe"));
        // Copies know each other by this, see `says_mixer` in src/sound.rs.
        resource.set("Comments", &std::env::var("CARGO_PKG_REPOSITORY").expect("cargo says where it's from"));
        // Not for the examples: a player that's made to look like Discord has to be in the list.
        resource.compile_for("mixer").expect("the Windows icon and version details should compile");
    }
}
