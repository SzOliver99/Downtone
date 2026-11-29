fn main() {
    println!("cargo:rerun-if-changed=assets/icons/downtone.ico");

    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/downtone.ico");
        res.set("ProductName", "Downtone");
        res.set(
            "FileDescription",
            "Downtone — Native Audio & Video Downloader",
        );
        res.set("OriginalFilename", "downtone.exe");
        res.set("InternalName", "downtone");
        if let Err(err) = res.compile() {
            panic!("failed to compile Windows icon/version resources: {err}");
        }
    }
}
