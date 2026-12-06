use std::path::PathBuf;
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
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src_dir = manifest_dir
        .join("../../third_party/moonlight-common-c")
        .canonicalize()
        .expect("third_party/moonlight-common-c missing");

    println!("cargo:rerun-if-changed={}", src_dir.join("CMakeLists.txt").display());

    let mut cfg = cmake::Config::new(&src_dir);
    cfg.define("BUILD_SHARED_LIBS", "OFF")
        .define("CMAKE_POLICY_VERSION_MINIMUM", "3.5");

    let openssl_root = std::env::var("OPENSSL_ROOT_DIR")
        .ok()
        .or_else(|| brew_prefix("openssl@3"));
    if let Some(ref root) = openssl_root {
        cfg.define("OPENSSL_ROOT_DIR", root);
        println!("cargo:rustc-link-search=native={root}/lib");
    }

    let opus_root = brew_prefix("opus");
    if let Some(ref root) = opus_root {
        println!("cargo:rustc-link-search=native={root}/lib");
        println!("cargo:opus_include={root}/include");
    }

    // Build static libraries moonlight-common-c + enet directly (CMake project has no install target)
    let dst = cfg.build_target("moonlight-common-c").build();
    let build_dir = dst.join("build");

    // Emit include paths for downstream crates (e.g. render-mac)
    println!("cargo:include={}", src_dir.join("src").display());

    println!("cargo:rustc-link-search=native={}", build_dir.display());
    println!("cargo:rustc-link-search=native={}", build_dir.join("enet").display());
    println!("cargo:rustc-link-lib=static=moonlight-common-c");
    println!("cargo:rustc-link-lib=static=enet");
    println!("cargo:rustc-link-lib=dylib=crypto");
    println!("cargo:rustc-link-lib=dylib=opus");
}
