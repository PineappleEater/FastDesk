use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};

pub(super) fn prioritize_current_thread() {
    // The example dedicates these threads to timed audio and loopback QUIC.
    // Use a normal scheduler priority boost rather than a realtime class.
    if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) } == 0 {
        eprintln!(
            "MIC_WARNING thread priority boost failed: {}",
            std::io::Error::last_os_error()
        );
    }
}
