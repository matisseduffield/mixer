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
        // Who made it, for Windows and for whoever looks at the file.
        resource.set("CompanyName", "Matisse Duffield").set("LegalCopyright", "Copyright (c) 2026 Matisse Duffield, MIT License");
        // It never needs an administrator, and says so.
        resource.set_manifest(MANIFEST);
        // Copies know each other by this, see `says_mixer` in src/sound.rs.
        resource.set("Comments", &std::env::var("CARGO_PKG_REPOSITORY").expect("cargo says where it's from"));
        // Not for the examples: a player that's made to look like Discord has to be in the list.
        resource.compile_for("mixer").expect("the Windows icon and version details should compile");
    }
}

/// No more than that: how sharp it is on each screen it says itself, once it runs.
const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application>
  </compatibility>
</assembly>"#;
