//! Static linkage crate for official `moonlight-common-c` + `enet` + `libcrypto` + `libopus`.
//! Platform rendering engines (e.g. `fastdesk-render-mac`) include `Limelight.h` directly via
//! `DEP_MOONLIGHT_COMMON_C_INCLUDE` for zero-drift C ABI compatibility.

pub const MOONLIGHT_LINKED: bool = true;

#[test]
fn links_moonlight_connection_api() {
    // Referencing a C symbol forces the linker to load the native archive.
    // The Rust marker constant alone cannot catch a mismatched MSVC runtime.
    unsafe extern "C" {
        fn LiGetStageName(stage: std::ffi::c_int) -> *const std::ffi::c_char;
    }
    // SAFETY: STAGE_NONE (0) indexes a static table, even before connecting.
    assert!(!unsafe { LiGetStageName(0) }.is_null());
}
