use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=csrc/win_capture_encode.cpp");
    println!("cargo:rerun-if-changed=csrc/win_cursor.h");
    println!("cargo:rerun-if-changed=csrc/win_cursor_test.cpp");
    println!("cargo:rerun-if-changed=csrc/win_virtual_display.cpp");
    println!("cargo:rerun-if-changed=csrc/win_desktop_controls.cpp");
    println!("cargo:rerun-if-changed=csrc/nvEncodeAPI.h");
    println!("cargo:rerun-if-changed=csrc/win_input.c");
    println!("cargo:rerun-if-changed=csrc/win_service.c");
    println!("cargo:rerun-if-env-changed=OPUS_ROOT_DIR");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut cap = cc::Build::new();
    cap.cpp(true)
        .file("csrc/win_capture_encode.cpp")
        .file("csrc/win_cursor_test.cpp")
        .file("csrc/win_virtual_display.cpp")
        .file("csrc/win_desktop_controls.cpp")
        .flag_if_supported("/EHsc")
        .flag_if_supported("/std:c++17");

    let mut opus_lib_root: Option<PathBuf> = None;
    if let Ok(opus_inc) = std::env::var("DEP_MOONLIGHT_COMMON_C_OPUS_INCLUDE") {
        let p = PathBuf::from(&opus_inc);
        cap.include(&p).include(p.join("opus"));
        if let Some(parent) = p.parent() {
            opus_lib_root = Some(parent.to_path_buf());
        }
    }
    if let Ok(opus_root) = std::env::var("OPUS_ROOT_DIR") {
        let root = PathBuf::from(&opus_root);
        let inc = root.join("include");
        cap.include(&inc).include(inc.join("opus"));
        opus_lib_root = Some(root);
    }
    cap.compile("fastdesk_host_win_capture");

    if let Some(root) = opus_lib_root {
        let lib_dir = root.join("lib");
        if lib_dir.join("opus.lib").exists() {
            println!("cargo:rustc-link-search=native={}", lib_dir.display());
            println!("cargo:rustc-link-lib=static=opus");
        }
    }

    cc::Build::new()
        .file("csrc/win_input.c")
        .file("csrc/win_service.c")
        .compile("fastdesk_host_win_input");

    for lib in [
        "d3d11", "dxgi", "mfplat", "mfuuid", "ole32", "oleaut32", "user32", "dwmapi", "gdi32",
        "avrt", "winmm", "advapi32", "wtsapi32", "userenv", "setupapi",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
