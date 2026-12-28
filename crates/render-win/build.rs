fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=c/win_core_audio.c");
        println!("cargo:rerun-if-env-changed=OPUS_ROOT_DIR");
        let mut build = cc::Build::new();
        build.file("c/win_core_audio.c");
        if let Ok(opus_root) = std::env::var("OPUS_ROOT_DIR") {
            build.include(format!("{opus_root}/include"));
        }
        build.compile("fastdesk_render_win_shim");

        if let Ok(opus_root) = std::env::var("OPUS_ROOT_DIR") {
            println!("cargo:rustc-link-search=native={opus_root}/lib");
            if std::path::Path::new(&format!("{opus_root}/lib/opus.lib")).exists() {
                println!("cargo:rustc-link-lib=static=opus");
            }
        }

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
