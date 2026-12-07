fn main() {
    println!("cargo:rerun-if-changed=assets/icons/downtone.ico");

    #[cfg(target_os = "windows")]
    {
        // Match Linux/macOS 8 MB default stack size so deeply nested GPUI debug builds
        // never overflow Windows' 1 MB default main-thread stack.
        match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
            Ok("msvc") => println!("cargo:rustc-link-arg=/STACK:8388608"),
            Ok("gnu") => println!("cargo:rustc-link-arg=-Wl,--stack,8388608"),
            _ => {}
        }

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
