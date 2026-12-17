use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=csrc/win_capture_encode.cpp");
    println!("cargo:rerun-if-changed=csrc/win_cursor.h");
    println!("cargo:rerun-if-changed=csrc/win_cursor_test.cpp");
    println!("cargo:rerun-if-changed=csrc/win_virtual_display.cpp");
    println!("cargo:rerun-if-changed=csrc/win_desktop_controls.cpp");
    println!("cargo:rerun-if-changed=csrc/win_ocr.h");
    println!("cargo:rerun-if-changed=csrc/win_ocr.cpp");
    println!("cargo:rerun-if-changed=csrc/win_mic_wasapi.cpp");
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
        .file("csrc/win_mic_wasapi.cpp")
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

    let mut ocr = cc::Build::new();
    ocr.cpp(true)
        .file("csrc/win_ocr.cpp")
        .define("_SILENCE_EXPERIMENTAL_COROUTINE_DEPRECATION_WARNINGS", None)
        .flag_if_supported("/EHsc")
        .flag_if_supported("/std:c++17")
        .flag_if_supported("/bigobj");
    let mut cppwinrt_dir: Option<PathBuf> = None;
    if let Some(inc_var) = std::env::var_os("INCLUDE") {
        for dir in std::env::split_paths(&inc_var) {
            if dir.join("winrt").join("Windows.Media.Ocr.h").exists() {
                cppwinrt_dir = Some(dir);
                break;
            }
            if let Some(parent) = dir.parent() {
                let candidate = parent.join("cppwinrt");
                if candidate.join("winrt").join("Windows.Media.Ocr.h").exists() {
                    cppwinrt_dir = Some(candidate);
                    break;
                }
            }
        }
    }
    if cppwinrt_dir.is_none() {
        if let (Ok(sdk_dir), Ok(sdk_ver)) = (
            std::env::var("WindowsSdkDir"),
            std::env::var("WindowsSDKVersion"),
        ) {
            let ver = sdk_ver.trim_matches(['\\', '/']);
            let candidate = PathBuf::from(sdk_dir)
                .join("Include")
                .join(ver)
                .join("cppwinrt");
            if candidate.join("winrt").join("Windows.Media.Ocr.h").exists() {
                cppwinrt_dir = Some(candidate);
            }
        }
    }
    if cppwinrt_dir.is_none() {
        let pf86 = std::env::var("ProgramFiles(x86)")
            .unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());
        let kits_inc = PathBuf::from(pf86)
            .join("Windows Kits")
            .join("10")
            .join("Include");
        if let Ok(entries) = std::fs::read_dir(&kits_inc) {
            let mut versions: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path().join("cppwinrt"))
                .filter(|p| p.join("winrt").join("Windows.Media.Ocr.h").exists())
                .collect();
            versions.sort();
            if let Some(best) = versions.pop() {
                cppwinrt_dir = Some(best);
            }
        }
    }
    if let Some(dir) = cppwinrt_dir {
        ocr.include(dir).define("FASTDESK_HAS_WINRT_OCR", "1");
    }
    ocr.compile("fastdesk_host_win_ocr");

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
        "d3d11",
        "dxgi",
        "mfplat",
        "mfuuid",
        "ole32",
        "oleaut32",
        "user32",
        "dwmapi",
        "gdi32",
        "avrt",
        "winmm",
        "advapi32",
        "wtsapi32",
        "userenv",
        "setupapi",
        "runtimeobject",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
