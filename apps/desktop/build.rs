fn main() {
    let cfg = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("../../ui/app.slint", cfg).expect("Slint UI failed to compile");
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../assets/brand/app.ico");
        r.set("ProductName", "MURAYON Media");
        r.set("FileDescription", "MURAYON Media");
        r.set("CompanyName", "MURAYON");
        r.set("LegalCopyright", "© MURAYON");
        let _ = r.compile();
    }
}
