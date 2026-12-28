//! Gives the Windows program its icon and version details.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon.ico").set("ProductName", "Rustify");
        resource.set("FileDescription", "Rustify").set("LegalCopyright", "MIT License");
        resource.compile().expect("the Windows resources compile");
    }
}
