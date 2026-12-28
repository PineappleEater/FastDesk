use std::path::{Path, PathBuf};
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
    println!("cargo:rerun-if-changed=objc/mac_capture_encode.m");
    println!("cargo:rerun-if-changed=objc/mac_virtual_display.m");
    println!("cargo:rerun-if-changed=objc/mac_virtual_mic.m");
    println!("cargo:rerun-if-changed=objc/mac_input.c");
    println!("cargo:rerun-if-env-changed=OPUS_ROOT_DIR");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    let opus_root = std::env::var("OPUS_ROOT_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| brew_prefix("opus"))
        .unwrap_or_else(|| "/opt/homebrew/opt/opus".to_string());
    let opus_inc = PathBuf::from(&opus_root).join("include");

    let mut cap = cc::Build::new();
    cap.file("objc/mac_capture_encode.m")
        .file("objc/mac_virtual_display.m")
        .file("objc/mac_virtual_mic.m")
        .flag("-fobjc-arc")
        .flag("-mmacosx-version-min=13.0");
    if opus_inc.exists() {
        cap.include(&opus_inc).include(opus_inc.join("opus"));
        cap.define("FD_HAS_OPUS", "1");
    }
    cap.compile("fastdesk_host_mac_capture");

    if Path::new(&format!("{opus_root}/lib")).exists() {
        println!("cargo:rustc-link-search=native={opus_root}/lib");
        if Path::new(&format!("{opus_root}/lib/libopus.a")).exists() {
            println!("cargo:rustc-link-lib=static=opus");
        } else {
            println!("cargo:rustc-link-lib=dylib=opus");
        }
    }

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
