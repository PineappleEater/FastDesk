use fastdesk_core_proto::control::{CoreInputEvent, HostCapabilities, StreamSpec};
use fastdesk_core_proto::mic::MicPacket;
use fastdesk_core_proto::session::{CoreEncoderSession, CoreFrameSink, CoreMediaBackend};
use fastdesk_proto::{DisplayMode, OsKind, RemoteDisplayInfo};
use tokio::sync::mpsc;
struct NoVideo;
impl CoreEncoderSession for NoVideo {
    fn set_bitrate(&self, _: u32) -> std::result::Result<(), String> {
        Ok(())
    }
    fn force_idr(&self) {}
    fn set_display(
        &self,
        _: u32,
        _: u32,
        _: u32,
        _: DisplayMode,
        _: Option<u32>,
        _: Option<String>,
    ) -> std::result::Result<
        (
            u32,
            u32,
            u32,
            DisplayMode,
            Option<u32>,
            String,
            Vec<RemoteDisplayInfo>,
        ),
        String,
    > {
        Err("audio-only test".into())
    }
    fn set_privacy_screen(&self, _: bool) -> std::result::Result<(), String> {
        Err("audio-only test".into())
    }
    fn stop(&self) {}
}
pub(super) struct Host(pub(super) mpsc::Sender<MicPacket>);
impl CoreMediaBackend for Host {
    fn host_name(&self) -> String {
        "mic-loopback".into()
    }
    fn host_os(&self) -> OsKind {
        OsKind::Windows
    }
    fn capabilities(&self) -> HostCapabilities {
        let mut caps = HostCapabilities::default();
        caps.supports_clipboard = false;
        caps.extensions.supports_mic_passthrough = true;
        caps
    }
    fn open_mic_sink(&self) -> Option<mpsc::Sender<MicPacket>> {
        Some(self.0.clone())
    }
    fn start_session(
        &self,
        spec: StreamSpec,
        _: CoreFrameSink,
    ) -> std::result::Result<(StreamSpec, Box<dyn CoreEncoderSession>), String> {
        Ok((spec, Box::new(NoVideo)))
    }
    fn handle_input(&self, _: CoreInputEvent) {}
}
