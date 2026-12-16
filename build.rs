fn main() {
    static_vcruntime::metabuild();
    println!("cargo:rerun-if-changed=ghost.ico");
    tauri_winres::WindowsResource::new()
        .set_icon("ghost.ico")
        .set("CompanyName", "Kraden Labs")
        .set("FileDescription", "Ghost")
        .set("ProductName", "Ghost")
        .set("LegalCopyright", "© Kraden Labs")
        .compile()
        .unwrap();
}
