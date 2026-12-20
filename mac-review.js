(function(){
const params = new URLSearchParams(location.search)
localStorage.setItem("fastdesk_lang","zh-CN")
localStorage.setItem("fastdesk_theme",params.get("theme"))
const mocks={
local_os:()=>"macos",get_workspace_config:()=>({}),
set_orb_glass:args=>window.webkit.messageHandlers.glass.postMessage(args),
    get_stream_telemetry: () => (params.get("orb") ? {
      active: true, host_name: "Studio-PC", measured_fps: 119.6, decode_queue_frames: 0, frame_time_ms: 8.3, bitrate_mbps: 34.2,
      width: 2560, height: 1600, chroma: "4:4:4", mouse_inside: false, mouse_norm_x: 0, mouse_norm_y: 0, elapsed_secs: 754, show_hud: true,
      last_shortcut: "", mouse_mode: "free_absolute", keymap_mode: "office_smart", privacy_screen: false, virtual_display: true,
      is_fullscreen: true, always_on_top: false, mini_mode: false, read_only: false, scale_mode: "fit", fs_pin_topbar: true,
      link_mode: "relay", relay_region: "深圳", target_fps: 120, target_bitrate_kbps: 40000, active_route_kind: "p2p_relay",
      active_route_label: "中继 · 深圳", active_relay_url: "http://relay.example:3340", active_rtt_ms: 126, auto_switch_better_route: true,
      audio_muted: false, host_muted: false, auto_lock_on_disconnect: true, host_os: "windows", configured_bitrate_kbps: 40000,
      supports_virtual_display: true, supports_privacy_screen: true, display_mode: "virtual_extend", stream_engine: "core",
      displays: [{ id: "1", name: "屏1", width: 2560, height: 1600, fps: 120, primary: true, enabled: true }], active_display_id: "1",
      open_aux_display_ids: [], hide_local_cursor: false, preferred_codec: "hevc", chroma_profile: "444_10", color_full_range: true,
      fec_group_size: 4, vfr_enabled: false, frame_time_p99_ms: 11.2, fps_1pct_low: 112, nack_recovered: 3, idr_count: 1
    } : { active: false, host_name: "" }),
};
  let cb = 1;
  window.__FD_UNMOCKED = [];
  window.__TAURI_INTERNALS__ = {
    invoke: async (cmd, args) => {
      const f = mocks[cmd];
      if (f !== undefined) return typeof f === "function" ? f(args) : f;
      if (!window.__FD_UNMOCKED.includes(cmd)) window.__FD_UNMOCKED.push(cmd);
      return null;
    },
    transformCallback: (fn) => { const id = cb++; window["_" + id] = fn; return id; },
    unregisterCallback: (id) => { delete window["_" + id]; },
    convertFileSrc: (p) => p,
    metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
})();