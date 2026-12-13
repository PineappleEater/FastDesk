use std::path::{Path, PathBuf};
use std::process::Command;

fn brew_prefix(pkg: &str) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = Command::new("brew").args(["--prefix", pkg]).output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let raw_src_dir = manifest_dir
        .join("../../third_party/moonlight-common-c")
        .canonicalize()
        .expect("third_party/moonlight-common-c missing");
    // Strip Windows UNC `\\?\` prefix produced by canonicalize() so CMake + MSBuild don't emit `///?/D:/...`
    let src_dir = {
        let s = raw_src_dir.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            PathBuf::from(stripped)
        } else {
            raw_src_dir
        }
    };
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    println!(
        "cargo:rerun-if-changed={}",
        src_dir.join("CMakeLists.txt").display()
    );
    println!("cargo:rerun-if-env-changed=OPENSSL_STATIC");
    println!("cargo:rerun-if-env-changed=OPENSSL_DIR");
    println!("cargo:rerun-if-env-changed=OPENSSL_ROOT_DIR");
    println!("cargo:rerun-if-env-changed=OPUS_ROOT_DIR");

    let mut cfg = cmake::Config::new(&src_dir);
    cfg.define("BUILD_SHARED_LIBS", "OFF")
        .define("CMAKE_POLICY_VERSION_MINIMUM", "3.5");
    if target_env == "msvc" && std::env::var("PROFILE").as_deref() != Ok("release") {
        // Rust on MSVC always links the Release CRT (msvcrt/libcmt + ucrt), never the Debug CRT.
        // Building moonlight-common-c with CMake's Debug config emits /MDd + _DEBUG references
        // (_CrtDbgReportW, _CrtDbgReport, _invalid_parameter) that fail to link under rust-lld.
        cfg.profile("RelWithDebInfo");
    }

    let openssl_root = std::env::var("OPENSSL_ROOT_DIR")
        .ok()
        .or_else(|| std::env::var("OPENSSL_DIR").ok())
        .or_else(|| brew_prefix("openssl@3"));
    if let Some(ref root) = openssl_root {
        cfg.define("OPENSSL_ROOT_DIR", root);
        println!("cargo:rustc-link-search=native={root}/lib");
        if Path::new(&format!("{root}/lib/VC/x64/MD")).exists() {
            println!("cargo:rustc-link-search=native={root}/lib/VC/x64/MD");
        }
    }
    if let Ok(lib_dir) = std::env::var("OPENSSL_LIB_DIR") {
        println!("cargo:rustc-link-search=native={lib_dir}");
    }

    let opus_root = std::env::var("OPUS_ROOT_DIR")
        .ok()
        .or_else(|| brew_prefix("opus"));
    if let Some(ref root) = opus_root {
        println!("cargo:rustc-link-search=native={root}/lib");
        println!("cargo:opus_include={root}/include");
    }

    let dst = cfg.build_target("moonlight-common-c").build();
    let build_dir = dst.join("build");

    println!("cargo:include={}", src_dir.join("src").display());
    println!("cargo:rustc-link-search=native={}", build_dir.display());
    println!(
        "cargo:rustc-link-search=native={}",
        build_dir.join("enet").display()
    );
    for sub in ["Release", "RelWithDebInfo", "Debug"] {
        let sub_dir = build_dir.join(sub);
        if sub_dir.exists() {
            println!("cargo:rustc-link-search=native={}", sub_dir.display());
            println!(
                "cargo:rustc-link-search=native={}",
                build_dir.join("enet").join(sub).display()
            );
        }
    }

    println!("cargo:rustc-link-lib=static=moonlight-common-c");
    println!("cargo:rustc-link-lib=static=enet");

    if target_os == "macos" {
        let want_static_ssl = std::env::var("OPENSSL_STATIC").ok().as_deref() == Some("1");
        let has_static_ssl = openssl_root
            .as_deref()
            .map(|r| Path::new(&format!("{r}/lib/libcrypto.a")).exists())
            .unwrap_or(false);
        if want_static_ssl && has_static_ssl {
            println!("cargo:rustc-link-lib=static=ssl");
            println!("cargo:rustc-link-lib=static=crypto");
        } else {
            println!("cargo:rustc-link-lib=dylib=crypto");
        }

        let has_static_opus = opus_root
            .as_deref()
            .map(|r| Path::new(&format!("{r}/lib/libopus.a")).exists())
            .unwrap_or(false);
        if has_static_opus {
            println!("cargo:rustc-link-lib=static=opus");
        } else {
            println!("cargo:rustc-link-lib=dylib=opus");
        }
    } else if target_os == "windows" {
        println!("cargo:rustc-link-lib=ws2_32");
        println!("cargo:rustc-link-lib=iphlpapi");
        println!("cargo:rustc-link-lib=winmm");
        println!("cargo:rustc-link-lib=crypt32");
        println!("cargo:rustc-link-lib=bcrypt");
        println!("cargo:rustc-link-lib=user32");
        println!("cargo:rustc-link-lib=advapi32");
        if std::env::var("OPENSSL_STATIC").ok().as_deref() == Some("1") {
            println!("cargo:rustc-link-lib=static=libcrypto");
        } else {
            println!("cargo:rustc-link-lib=libcrypto");
        }
    } else {
        println!("cargo:rustc-link-lib=crypto");
        println!("cargo:rustc-link-lib=opus");
    }
}
