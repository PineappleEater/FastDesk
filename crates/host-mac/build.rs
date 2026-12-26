use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=objc/mac_capture_encode.m");
    println!("cargo:rerun-if-changed=objc/mac_virtual_display.m");
    println!("cargo:rerun-if-changed=objc/mac_virtual_mic.m");
    println!("cargo:rerun-if-changed=objc/mac_input.c");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    let mut cap = cc::Build::new();
    cap.file("objc/mac_capture_encode.m")
        .file("objc/mac_virtual_display.m")
        .file("objc/mac_virtual_mic.m")
        .flag("-fobjc-arc")
        .flag("-mmacosx-version-min=13.0");
    if let Ok(opus_inc) = std::env::var("DEP_MOONLIGHT_COMMON_C_OPUS_INCLUDE") {
        let p = PathBuf::from(&opus_inc);
        cap.include(&p).include(p.join("opus"));
        cap.define("FD_HAS_OPUS", "1");
    }
    cap.compile("fastdesk_host_mac_capture");

    cc::Build::new()
        .file("objc/mac_input.c")
        .flag("-mmacosx-version-min=13.0")
        .compile("fastdesk_host_mac_input");

    for fw in [
        "ScreenCaptureKit",
        "VideoToolbox",
        "CoreMedia",
        "CoreVideo",
        "CoreGraphics",
        "Foundation",
        "IOSurface",
        "ApplicationServices",
        "CoreAudio",
        "AudioToolbox",
    ] {
        println!("cargo:rustc-link-lib=framework={fw}");
    }
}
