use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=csrc/enet_control.c");

    let ml_inc = PathBuf::from(
        std::env::var("DEP_MOONLIGHT_COMMON_C_INCLUDE")
            .expect("DEP_MOONLIGHT_COMMON_C_INCLUDE missing from fastdesk-moonlight-sys"),
    );
    let enet_inc = ml_inc
        .parent()
        .expect("moonlight-common-c root")
        .join("enet")
        .join("include");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let mut build = cc::Build::new();
    build.file("csrc/enet_control.c").include(&enet_inc);
    if target_os == "macos" {
        build.flag("-mmacosx-version-min=13.0");
    }
    build.compile("fastdesk_host_proto_enet");
}
