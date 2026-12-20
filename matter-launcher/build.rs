fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("icon.ico").set("ProductName", "Matter").set("FileDescription", "Matter Launcher");
        r.compile().expect("the icon goes into the program");
    }
}
