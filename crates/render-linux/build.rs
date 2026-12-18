fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    for name in ["decoder.c", "decoder.h", "present.c", "present.h"] {
        println!("cargo:rerun-if-changed=native/{name}");
    }
    let mut build = cc::Build::new();
    build
        .std("c11")
        .files(["native/decoder.c", "native/present.c"]);
    let includes = std::process::Command::new("pkg-config")
        .args([
            "--cflags-only-I",
            "libdrm",
            "libavcodec",
            "libavutil",
            "libva",
            "egl",
            "glesv2",
            "wayland-egl",
            "x11",
        ])
        .output()
        .expect("Linux renderer needs pkg-config");
    assert!(
        includes.status.success(),
        "{}",
        String::from_utf8_lossy(&includes.stderr)
    );
    for include in String::from_utf8_lossy(&includes.stdout).split_whitespace() {
        if let Some(dir) = include.strip_prefix("-I") {
            build.include(dir);
        }
    }
    build.compile("fastdesk_linux");
    for lib in [
        "avcodec",
        "avutil",
        "va",
        "va-drm",
        "drm",
        "EGL",
        "GLESv2",
        "wayland-egl",
        "X11",
        "dl",
        "m",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
