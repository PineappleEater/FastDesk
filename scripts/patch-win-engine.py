#!/usr/bin/env python3
"""Patch upstream Apollo v0.4.6 source tree into a pure headless, tray-free
FastDesk Streaming Engine binary (fastdesk-engine.exe) under GPL-3.0-only.
"""

import sys
from pathlib import Path


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("Usage: patch-win-engine.py <engine-src-dir> <icon-ico-path>")

    src_dir = Path(sys.argv[1]).resolve()
    ico_src = Path(sys.argv[2]).resolve()
    ico_dst = src_dir / "fastdesk.ico"
    ico_dst.write_bytes(ico_src.read_bytes())
    ico_posix = ico_dst.resolve().as_posix()

    # 1. Disable system tray completely on Windows (SUNSHINE_TRAY = 0)
    const_p = src_dir / "cmake" / "prep" / "constants.cmake"
    txt = const_p.read_text(encoding="utf-8")
    if "set(SUNSHINE_TRAY 1)" not in txt:
        raise RuntimeError(f"Expected 'set(SUNSHINE_TRAY 1)' in {const_p}")
    const_p.write_text(txt.replace("set(SUNSHINE_TRAY 1)", "set(SUNSHINE_TRAY 0)"), encoding="utf-8")

    # 2. Provide empty no-op stubs in src/system_tray.cpp when SUNSHINE_TRAY == 0
    #    so any unguarded system_tray::* references link cleanly with zero tray UI.
    tray_p = src_dir / "src" / "system_tray.cpp"
    t = tray_p.read_text(encoding="utf-8")
    idx = t.rfind("#endif")
    if idx == -1:
        raise RuntimeError(f"Closing #endif not found in {tray_p}")
    stubs = """#else
#include <string>
#include "system_tray.h"
namespace system_tray {
  void tray_open_ui_cb(struct tray_menu *) {}
  void tray_force_stop_cb(struct tray_menu *) {}
  void tray_reset_display_device_config_cb(struct tray_menu *) {}
  void tray_restart_cb(struct tray_menu *) {}
  void tray_quit_cb(struct tray_menu *) {}
  int system_tray() { return 0; }
  int run_tray() { return 0; }
  int end_tray() { return 0; }
  void update_tray_playing(std::string) {}
  void update_tray_pausing(std::string) {}
  void update_tray_stopped(std::string) {}
  void update_tray_launch_error(std::string, int) {}
  void update_tray_require_pin() {}
  void update_tray_paired(std::string) {}
  void update_tray_client_connected(std::string) {}
}  // namespace system_tray
#endif
"""
    tray_p.write_text(t[:idx] + stubs, encoding="utf-8")

    # 3. Replace Windows PE VersionInfo & Icon so Task Manager shows FastDesk Streaming Engine
    rc_p = src_dir / "src" / "platform" / "windows" / "windows.rc"
    rc = f"""#include "winver.h"

VS_VERSION_INFO VERSIONINFO
FILEVERSION     0,2,7,0
PRODUCTVERSION  0,2,7,0
FILEOS          VOS__WINDOWS32
FILETYPE        VFT_APP
FILESUBTYPE     VFT2_UNKNOWN
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904E4"
        BEGIN
            VALUE "CompanyName",      "FastDesk"
            VALUE "FileDescription",  "FastDesk Streaming Engine"
            VALUE "FileVersion",      "0.2.7"
            VALUE "InternalName",     "fastdesk-engine"
            VALUE "OriginalFilename", "fastdesk-engine.exe"
            VALUE "ProductName",      "FastDesk"
            VALUE "ProductVersion",   "0.2.7"
            VALUE "LegalCopyright",   "GPL-3.0-only (FastDesk / Apollo / Sunshine)"
        END
    END

    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1252
    END
END
SuperDuperAmazing ICON DISCARDABLE "{ico_posix}"
"""
    rc_p.write_text(rc, encoding="utf-8")

    # 4. CMake 4.x rejects Boost 1.88's libs/locale source_group() prefix check (IDE-only metadata,
    #    unused by Ninja). Stub source_group() right before FetchContent_MakeAvailable(Boost) so
    #    exact upstream Boost 1.88.0 builds cleanly on modern MSYS2 CMake 4.x.
    boost_cmake = src_dir / "cmake" / "dependencies" / "Boost_Sunshine.cmake"
    btxt = boost_cmake.read_text(encoding="utf-8")
    target = "FetchContent_MakeAvailable(Boost)"
    if target in btxt and "function(source_group)" not in btxt:
        btxt = btxt.replace(
            target,
            "function(source_group)\n    endfunction()\n    " + target,
            1,
        )
        boost_cmake.write_text(btxt, encoding="utf-8")

    # 5. OpenSSL 4.x compatibility in src/crypto.cpp (opaque ASN1_BIT_STRING and const X509_get_subject_name)
    crypto_p = src_dir / "src" / "crypto.cpp"
    ctxt = crypto_p.read_text(encoding="utf-8").replace("\r\n", "\n")
    old_sig = "return {(const char *) asn1->data, (std::size_t) asn1->length};"
    new_sig = "return {(const char *) ASN1_STRING_get0_data(asn1), (std::size_t) ASN1_STRING_length(asn1)};"
    if old_sig not in ctxt:
        raise RuntimeError("Expected asn1->data pattern in src/crypto.cpp")
    ctxt = ctxt.replace(old_sig, new_sig, 1)
    old_name = (
        "    auto name = X509_get_subject_name(x509.get());\n"
        '    X509_NAME_add_entry_by_txt(name, "CN", MBSTRING_ASC, (const std::uint8_t *) cn.data(), cn.size(), -1, 0);\n'
        "\n"
        "    X509_set_issuer_name(x509.get(), name);"
    )
    new_name = (
        "    X509_NAME *name = X509_NAME_new();\n"
        '    X509_NAME_add_entry_by_txt(name, "CN", MBSTRING_ASC, (const std::uint8_t *) cn.data(), cn.size(), -1, 0);\n'
        "    X509_set_subject_name(x509.get(), name);\n"
        "    X509_set_issuer_name(x509.get(), name);\n"
        "    X509_NAME_free(name);"
    )
    if old_name not in ctxt:
        raise RuntimeError("Expected X509_get_subject_name pattern in src/crypto.cpp")
    ctxt = ctxt.replace(old_name, new_name, 1)
    crypto_p.write_text(ctxt, encoding="utf-8")

    # 6. Replace internal PROJECT_NAME from Apollo to FastDeskEngine
    cm_p = src_dir / "CMakeLists.txt"
    cmtxt = cm_p.read_text(encoding="utf-8")
    if "project(Apollo " in cmtxt:
        cm_p.write_text(cmtxt.replace("project(Apollo ", "project(FastDeskEngine ", 1), encoding="utf-8")

    # 7. Modern mingw-w64 winuser.h already declares HSYNTHETICPOINTERDEVICE & synthetic pointer APIs
    input_p = src_dir / "src" / "platform" / "windows" / "input.cpp"
    itxt = input_p.read_text(encoding="utf-8").replace("\r\n", "\n")
    old_mingw_blk = (
        "#ifdef __MINGW32__\n"
        "DECLARE_HANDLE(HSYNTHETICPOINTERDEVICE);\n"
        "WINUSERAPI HSYNTHETICPOINTERDEVICE WINAPI CreateSyntheticPointerDevice(POINTER_INPUT_TYPE pointerType, ULONG maxCount, POINTER_FEEDBACK_MODE mode);\n"
        "WINUSERAPI BOOL WINAPI InjectSyntheticPointerInput(HSYNTHETICPOINTERDEVICE device, CONST POINTER_TYPE_INFO *pointerInfo, UINT32 count);\n"
        "WINUSERAPI VOID WINAPI DestroySyntheticPointerDevice(HSYNTHETICPOINTERDEVICE device);\n"
        "#endif"
    )
    if old_mingw_blk not in itxt:
        raise RuntimeError("Expected legacy __MINGW32__ HSYNTHETICPOINTERDEVICE block in windows/input.cpp")
    input_p.write_text(
        itxt.replace(old_mingw_blk, "// HSYNTHETICPOINTERDEVICE provided by mingw-w64 winuser.h", 1),
        encoding="utf-8",
    )

    print(f"Patched {src_dir} for pure headless FastDesk engine (icon={ico_posix})")


if __name__ == "__main__":
    main()
