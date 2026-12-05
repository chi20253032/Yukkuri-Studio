fn main() {
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../app/composeApp/icons/app.ico");
        r.set("FileDescription", "Yukkuri Studio Setup");
        r.set("ProductName", "Yukkuri Studio");
        let _ = r.compile();
    }
}
