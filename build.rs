fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut resource = winres::WindowsResource::new();
        resource.set_icon("assets/Current.ico");
        resource.compile().expect("failed to embed Windows application icon");
    }
}
