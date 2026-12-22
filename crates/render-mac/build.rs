fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=objc/metal_window.m");
        println!("cargo:rerun-if-changed=objc/stream_glass.h");
        println!("cargo:rerun-if-changed=objc/stream_glass.m");
        println!("cargo:rerun-if-changed=objc/moonlight_engine.m");
        println!("cargo:rerun-if-changed=objc/aux_window.m");
        println!("cargo:rerun-if-changed=objc/notice.m");
        println!("cargo:rerun-if-changed=objc/fastdesk_mac_internal.h");

        let mut build = cc::Build::new();
        build
            .file("objc/metal_window.m")
            .file("objc/stream_glass.m")
            .file("objc/moonlight_engine.m")
            .file("objc/aux_window.m")
            .file("objc/notice.m")
            .include("objc")
            .flag("-fobjc-arc")
            .flag("-Wno-deprecated-declarations");

        if let Ok(inc) = std::env::var("DEP_MOONLIGHT_COMMON_C_INCLUDE") {
            build.include(inc);
        }
        if let Ok(opus_inc) = std::env::var("DEP_MOONLIGHT_COMMON_C_OPUS_INCLUDE") {
            build.include(opus_inc);
        } else {
            build.include("/opt/homebrew/opt/opus/include");
        }

        build.compile("fastdesk_render_mac");

        for fw in [
            "AppKit",
            "Foundation",
            "QuartzCore",
            "Metal",
            "CoreVideo",
            "CoreMedia",
            "VideoToolbox",
            "AVFoundation",
            "AudioToolbox",
            "CoreGraphics",
            "UserNotifications",
        ] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    }
}
