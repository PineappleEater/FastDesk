fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=objc/metal_window.m");
        cc::Build::new()
            .file("objc/metal_window.m")
            .flag("-fobjc-arc")
            .flag("-Wno-deprecated-declarations")
            .compile("fastdesk_render_mac");

        for fw in [
            "AppKit",
            "Foundation",
            "QuartzCore",
            "Metal",
            "CoreVideo",
            "CoreGraphics",
        ] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    }
}
