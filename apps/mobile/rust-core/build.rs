use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(fastdesk_has_native_opus)");
    println!("cargo:rerun-if-env-changed=MOONLIGHT_COMMON_C_DIR");
    println!("cargo:rerun-if-env-changed=FASTDESK_ANDROID_OPUS_LIB_DIR");
    println!("cargo:rerun-if-changed=csrc/ml_bridge.c");
    println!("cargo:rerun-if-changed=csrc/oblas_portable.c");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ml_dir = env::var("MOONLIGHT_COMMON_C_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| manifest_dir.join("../../../third_party/moonlight-common-c"));

    let ml_src = ml_dir.join("src");
    let enet_dir = ml_dir.join("enet");
    let nanors_dir = ml_dir.join("nanors");

    if !ml_src.join("Limelight.h").exists() {
        panic!(
            "moonlight-common-c not found at {}. Clone https://github.com/moonlight-stream/moonlight-common-c into third_party/moonlight-common-c or set MOONLIGHT_COMMON_C_DIR.",
            ml_dir.display()
        );
    }

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let is_windows = target_os == "windows";

    let mut build = cc::Build::new();
    build
        .warnings(false)
        .define("NDEBUG", None)
        .include(&ml_src)
        .include(enet_dir.join("include"))
        .include(&nanors_dir)
        .include(nanors_dir.join("deps"))
        .include(nanors_dir.join("deps/obl"));

    if is_windows && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Moonlight's audio and input streams use <stdatomic.h> on Windows too.
        build
            .flag_if_supported("/std:c11")
            .flag_if_supported("/experimental:c11atomics");
    } else if !is_windows {
        build
            .flag_if_supported("-std=gnu11")
            .flag_if_supported("-fvisibility=hidden")
            .define("_GNU_SOURCE", None)
            .define("HAS_FCNTL", "1")
            .define("HAS_IOCTL", "1")
            .define("HAS_POLL", "1")
            .define("HAS_GETADDRINFO", "1")
            .define("HAS_GETNAMEINFO", "1")
            .define("HAS_INET_PTON", "1")
            .define("HAS_INET_NTOP", "1")
            .define("HAS_MSGHDR_FLAGS", "1")
            .define("HAS_SOCKLEN_T", "1");
    }

    // 1. ENet C sources
    let enet_files = [
        "callbacks.c",
        "compress.c",
        "host.c",
        "list.c",
        "packet.c",
        "peer.c",
        "protocol.c",
        if is_windows { "win32.c" } else { "unix.c" },
    ];
    for f in enet_files {
        build.file(enet_dir.join(f));
    }

    // 2. NanoRS FEC C sources
    build
        .file(nanors_dir.join("rs.c"))
        .file(nanors_dir.join("deps/obl/oblas_common.c"));
    if target_os == "android" && target_arch == "x86_64" {
        build.file(manifest_dir.join("csrc/oblas_portable.c"));
    } else {
        build.file(nanors_dir.join("deps/obl/oblas_lite.c"));
    }

    // 3. moonlight-common-c/src/*.c EXCLUDING PlatformCrypto.c (replaced by pure-Rust src/ml_crypto.rs)
    let mut src_files: Vec<PathBuf> = fs::read_dir(&ml_src)
        .expect("read moonlight-common-c/src")
        .filter_map(|entry| {
            let p = entry.ok()?.path();
            if p.extension().and_then(|e| e.to_str()) != Some("c") {
                return None;
            }
            if p.file_name().and_then(|n| n.to_str()) == Some("PlatformCrypto.c") {
                return None;
            }
            Some(p)
        })
        .collect();
    src_files.sort();
    for f in src_files {
        build.file(f);
    }

    // 4. Our lightweight C bridge wrapper
    build.file(manifest_dir.join("csrc/ml_bridge.c"));

    build.compile("moonlight_common_mobile");

    if is_windows {
        println!("cargo:rustc-link-lib=ws2_32");
        println!("cargo:rustc-link-lib=winmm");
    } else if target_os == "android" {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-z,max-page-size=16384");
        let arch_env = match target_arch.as_str() {
            "aarch64" => "FASTDESK_ANDROID_OPUS_LIB_DIR_ARM64",
            "x86_64" => "FASTDESK_ANDROID_OPUS_LIB_DIR_X86_64",
            _ => "",
        };
        if !arch_env.is_empty() {
            println!("cargo:rerun-if-env-changed={arch_env}");
        }
        let opus_dir = (!arch_env.is_empty())
            .then(|| env::var_os(arch_env))
            .flatten()
            .or_else(|| env::var_os("FASTDESK_ANDROID_OPUS_LIB_DIR"))
            .map(PathBuf::from);
        if let Some(dir) = opus_dir {
            let archive = dir.join("libopus.a");
            if archive.exists() {
                println!("cargo:rerun-if-changed={}", archive.display());
                println!("cargo:rustc-link-search=native={}", dir.display());
                println!("cargo:rustc-link-lib=static=opus");
                println!("cargo:rustc-link-lib=m");
                println!("cargo:rustc-cfg=fastdesk_has_native_opus");
            } else if env::var_os("CARGO_FEATURE_ANDROID_MIC_QA").is_some() {
                panic!("libopus.a not found at {}", archive.display());
            }
        } else if env::var_os("CARGO_FEATURE_ANDROID_MIC_QA").is_some() {
            panic!("set FASTDESK_ANDROID_OPUS_LIB_DIR to the Android libopus.a directory");
        }
        // Avoid R_X86_64_PC32 relocation errors against compiler-rt __cpu_features2 on Android x86_64 cdylib
        println!("cargo:rustc-cdylib-link-arg=-Wl,-Bsymbolic");
    }
}
