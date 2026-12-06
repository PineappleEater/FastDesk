fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=c/win_ml_bridge.c");
        let mut build = cc::Build::new();
        build.file("c/win_ml_bridge.c");
        if let Ok(inc) = std::env::var("DEP_MOONLIGHT_COMMON_C_INCLUDE") {
            build.include(inc);
        }
        build.compile("fastdesk_render_win_shim");

        for lib in [
            "d3d11",
            "dxgi",
            "dwmapi",
            "mfplat",
            "mfuuid",
            "mfreadwrite",
            "evr",
            "ole32",
            "user32",
            "gdi32",
        ] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}
