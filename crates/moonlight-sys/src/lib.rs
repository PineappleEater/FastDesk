//! Static linkage crate for official `moonlight-common-c` + `enet` + `libcrypto` + `libopus`.
//! Platform rendering engines (e.g. `fastdesk-render-mac`) include `Limelight.h` directly via
//! `DEP_MOONLIGHT_COMMON_C_INCLUDE` for zero-drift C ABI compatibility.

pub const MOONLIGHT_LINKED: bool = true;
