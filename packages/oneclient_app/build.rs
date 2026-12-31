fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icons/icon.ico");

        let version = env!("CARGO_PKG_VERSION");
        res.set("CompanyName", "KealXD");
        res.set("ProductName", "Brthrhd --Reincarnated--");
        res.set("FileDescription", "Brthrhd --Reincarnated--");
        res.set("LegalCopyright", "© 2026 KealXD, built on OneClient © 2026 Polyfrost Inc. GPL-3.0");
        res.set("OriginalFilename", "brthrhd-reincarnated.exe");
        res.set("InternalName", "brthrhd-reincarnated");
        res.set("FileVersion", version);
        res.set("ProductVersion", version);

        res.compile()
            .expect("failed to embed Windows icon resource");
    }
}
