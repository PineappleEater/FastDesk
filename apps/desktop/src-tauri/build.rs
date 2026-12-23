use std::{env, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        build_voice();
    }
    tauri_build::build()
}

fn build_voice() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => panic!("unsupported Mac architecture"),
    };
    let mut swift = Command::new("xcrun");
    swift.args([
        "--sdk",
        "macosx",
        "swiftc",
        "-parse-as-library",
        "-O",
        "-emit-library",
        "-static",
        "-module-name",
        "FastDeskVoice",
        "-target",
        &format!("{arch}-apple-macos13.0"),
    ]);
    for name in [
        "VoiceSession",
        "VoiceTargets",
        "VoiceVision",
        "VoiceCommands",
        "VoiceMicrophone",
        "VoiceRealtime",
    ] {
        let file = format!("src/voice/{name}.swift");
        println!("cargo:rerun-if-changed={file}");
        swift.arg(file);
    }
    // Shared with the iPhone app.
    let label = "../../mobile/ios/FastDeskMobile/Sources/MobileActionLabel.swift";
    println!("cargo:rerun-if-changed={label}");
    swift.arg(label);
    for name in [
        "MacLiveConfig",
        "MacLivePlan",
        "MacLiveVoice",
        "MacAgentFrame",
    ] {
        let file = format!("src/{name}.swift");
        println!("cargo:rerun-if-changed={file}");
        swift.arg(file);
    }
    println!("cargo:rerun-if-changed=src/MacVoice.swift");
    assert!(swift
        .arg("src/MacVoice.swift")
        .arg("-o")
        .arg(out.join("libFastDeskVoice.a"))
        .status()
        .expect("Xcode with Swift is required")
        .success());
    let swiftc = Command::new("xcrun")
        .args(["--find", "swiftc"])
        .output()
        .unwrap();
    let path = PathBuf::from(String::from_utf8(swiftc.stdout).unwrap().trim());
    let runtime = path
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib/swift/macosx");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={}", runtime.display());
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=FastDeskVoice");
}
