use std::path::Path;
use std::process::Command;

fn brew_prefix(pkg: &str) -> Option<String> {
    let out = Command::new("brew").args(["--prefix", pkg]).output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=objc/metal_window.m");
        println!("cargo:rerun-if-changed=objc/stream_glass.h");
        println!("cargo:rerun-if-changed=objc/stream_glass.m");
        println!("cargo:rerun-if-changed=objc/core_media_engine.m");
        println!("cargo:rerun-if-changed=objc/aux_window.m");
        println!("cargo:rerun-if-changed=objc/notice.m");
        println!("cargo:rerun-if-changed=objc/fastdesk_mac_internal.h");
        println!("cargo:rerun-if-env-changed=OPUS_ROOT_DIR");

        let opus_root = std::env::var("OPUS_ROOT_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| brew_prefix("opus"))
            .unwrap_or_else(|| "/opt/homebrew/opt/opus".to_string());

        let mut build = cc::Build::new();
        build
            .file("objc/metal_window.m")
            .file("objc/stream_glass.m")
            .file("objc/core_media_engine.m")
            .file("objc/aux_window.m")
            .file("objc/notice.m")
            .include("objc")
            .include(format!("{opus_root}/include"))
            .flag("-fobjc-arc")
            .flag("-Wno-deprecated-declarations");

        build.compile("fastdesk_render_mac");

        println!("cargo:rustc-link-search=native={opus_root}/lib");
        if Path::new(&format!("{opus_root}/lib/libopus.a")).exists() {
            println!("cargo:rustc-link-lib=static=opus");
        } else {
            println!("cargo:rustc-link-lib=dylib=opus");
        }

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
