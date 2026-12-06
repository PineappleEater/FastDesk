import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Monitor,
  Laptop,
  RefreshCw,
  Zap,
  Shield,
  MousePointer2,
  Keyboard,
  Layers,
  Play,
  Square,
  Sparkles,
} from "lucide-react";
import type {
  KeymapMode,
  MouseMode,
  PeerDevice,
  QualityPreset,
  StreamConfig,
  StreamTelemetry,
} from "./types";

const PRESETS: Array<{
  id: QualityPreset;
  name: string;
  tag: string;
  meta: string;
  fps: number;
  bitrate: number;
}> = [
  {
    id: "true_color_office",
    name: "真彩办公",
    tag: "4:4:4",
    meta: "HEVC 10-bit 4:4:4 · 120Hz · 80 Mbps",
    fps: 120,
    bitrate: 80000,
  },
  {
    id: "smooth_low_bandwidth",
    name: "流畅省流",
    tag: "4:2:0",
    meta: "HEVC/AV1 4:2:0 · 60Hz · 20 Mbps",
    fps: 60,
    bitrate: 20000,
  },
  {
    id: "low_latency_gaming",
    name: "极速低延迟",
    tag: "120Hz",
    meta: "最小抖动缓冲 · 120Hz · 100 Mbps",
    fps: 120,
    bitrate: 100000,
  },
];

export default function ConsoleView() {
  const [tab, setTab] = useState<"devices" | "keymap">("devices");
  const [devices, setDevices] = useState<PeerDevice[]>([]);
  const [loading, setLoading] = useState(false);
  const [preset, setPreset] = useState<QualityPreset>("true_color_office");
  const [mouseMode, setMouseMode] = useState<MouseMode>("free_absolute");
  const [keymapMode, setKeymapMode] = useState<KeymapMode>("office_smart");
  const [virtualDisplay, setVirtualDisplay] = useState(true);
  const [privacyScreen, setPrivacyScreen] = useState(false);
  const [telemetry, setTelemetry] = useState<StreamTelemetry | null>(null);
  const [statusMsg, setStatusMsg] = useState("");

  async function refreshDevices() {
    setLoading(true);
    try {
      const list = await invoke<PeerDevice[]>("discover_devices");
      setDevices(list);
    } catch (e) {
      setStatusMsg(`发现设备失败: ${String(e)}`);
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    refreshDevices();
    const timer = setInterval(async () => {
      try {
        const t = await invoke<StreamTelemetry>("get_stream_telemetry");
        setTelemetry(t);
      } catch {
        // ignore outside tauri runtime
      }
    }, 350);
    return () => clearInterval(timer);
  }, []);

  async function launchStream(dev: PeerDevice) {
    const p = PRESETS.find((x) => x.id === preset) ?? PRESETS[0];
    const cfg: StreamConfig = {
      host_name: dev.name,
      host_ip: dev.ip,
      host_os: dev.os,
      media_port: dev.media_port,
      width: 2560,
      height: 1600,
      fps: p.fps,
      bitrate_kbps: p.bitrate,
      preset,
      mouse_mode: mouseMode,
      keymap_mode: keymapMode,
      virtual_display: virtualDisplay,
      privacy_screen: privacyScreen,
    };
    try {
      await invoke("open_stream_window", { config: cfg });
      setStatusMsg(`已打开 ${dev.name} 原生 Metal 120Hz 渲染窗 + 悬浮球子窗`);
    } catch (e) {
      setStatusMsg(`启动失败: ${String(e)}`);
    }
  }

  async function stopStream() {
    try {
      await invoke("close_stream_window");
      setStatusMsg("已断开并回收原生串流窗与悬浮球");
    } catch (e) {
      setStatusMsg(String(e));
    }
  }

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-mark">
            <Zap size={18} />
          </div>
          <div>
            <div className="brand-title">FastDesk</div>
            <div className="brand-sub">Stage 0 · Metal 120Hz 原型</div>
          </div>
        </div>

        <nav className="nav-list">
          <button
            className={`nav-item ${tab === "devices" ? "active" : ""}`}
            onClick={() => setTab("devices")}
          >
            <Monitor size={15} /> 我的设备
          </button>
          <button
            className={`nav-item ${tab === "keymap" ? "active" : ""}`}
            onClick={() => setTab("keymap")}
          >
            <Keyboard size={15} /> 2×2 快捷键矩阵
          </button>
        </nav>

        <div className="sidebar-foot">
          <div style={{ color: "#e2e8f0", fontWeight: 600, marginBottom: 4 }}>
            路线 A 架构已就绪
          </div>
          原生 Metal 零拷贝渲染窗 + 48×48 透明跟随悬浮球子窗。点任意设备即可实测 120Hz 帧率、自由鼠标与 Cmd↔Ctrl 实时映射。
        </div>
      </aside>

      <main className="main-pane">
        <div className="top-header">
          <div>
            <div className="page-title">
              {tab === "devices" ? "远程设备与画质情景" : "2×2 跨系统快捷键映射"}
            </div>
            <div className="page-desc">
              {tab === "devices"
                ? "自动发现局域网 / Tailscale 节点，支持 Win↔Mac / Mac↔Mac / Win↔Win"
                : "自动识别 (本机 OS, 远端 OS)，办公模式默认保留终端 Ctrl+C"}
            </div>
          </div>
          <button className="btn" onClick={refreshDevices} disabled={loading}>
            <RefreshCw size={14} /> {loading ? "扫描中..." : "刷新设备"}
          </button>
        </div>

        {telemetry?.active && (
          <div className="live-banner">
            <div>
              <strong>串流窗运行中：</strong>
              {telemetry.host_name} · <strong>{telemetry.measured_fps.toFixed(1)} FPS</strong> (
              {telemetry.frame_time_ms.toFixed(1)} ms) · {telemetry.width}×{telemetry.height} ·{" "}
              {telemetry.last_shortcut}
            </div>
            <button className="btn btn-danger" onClick={stopStream}>
              <Square size={13} /> 关闭串流窗
            </button>
          </div>
        )}

        {tab === "devices" ? (
          <>
            <div className="preset-strip">
              {PRESETS.map((p) => (
                <button
                  key={p.id}
                  className={`preset-card ${preset === p.id ? "selected" : ""}`}
                  onClick={() => setPreset(p.id)}
                >
                  <div className="preset-name">
                    <span>{p.name}</span>
                    <span className="badge">{p.tag}</span>
                  </div>
                  <div className="preset-meta">{p.meta}</div>
                </button>
              ))}
            </div>

            <div className="toggle-bar">
              <button
                className={`chip ${virtualDisplay ? "on" : ""}`}
                onClick={() => setVirtualDisplay((v) => !v)}
              >
                <Layers size={13} /> 自适应虚拟主屏（超级屏）
              </button>
              <button
                className={`chip ${privacyScreen ? "on" : ""}`}
                onClick={() => setPrivacyScreen((v) => !v)}
              >
                <Shield size={13} /> 隐私屏
              </button>
              <button
                className={`chip ${mouseMode === "free_absolute" ? "on" : ""}`}
                onClick={() =>
                  setMouseMode((m) =>
                    m === "free_absolute" ? "locked_relative" : "free_absolute"
                  )
                }
              >
                <MousePointer2 size={13} />
                {mouseMode === "free_absolute" ? "自由鼠标（无缝移出）" : "相对锁定（游戏）"}
              </button>
              <button
                className={`chip ${keymapMode === "office_smart" ? "on" : ""}`}
                onClick={() =>
                  setKeymapMode((k) =>
                    k === "office_smart" ? "passthrough" : "office_smart"
                  )
                }
              >
                <Keyboard size={13} />
                {keymapMode === "office_smart" ? "办公智能键位 (Cmd↔Ctrl)" : "物理键位直通"}
              </button>
            </div>

            <div className="device-grid">
              {devices.map((dev) => (
                <div className="device-card" key={dev.id}>
                  <div className="device-top">
                    <div className="device-name">
                      <span className={`dot ${dev.online ? "online" : "offline"}`} />
                      {dev.os === "macos" ? <Laptop size={16} /> : <Monitor size={16} />}
                      <span>{dev.name}</span>
                    </div>
                    <span className={`badge ${dev.apollo_ready ? "" : "muted"}`}>
                      {dev.is_self
                        ? "本机"
                        : dev.apollo_ready
                        ? `Apollo :${dev.media_port}`
                        : dev.online
                        ? "在线"
                        : "离线"}
                    </span>
                  </div>

                  <div className="device-meta">
                    <div>
                      IP: {dev.ip} ({dev.transport_kind} · {dev.os.toUpperCase()})
                    </div>
                    <div style={{ color: dev.apollo_ready ? "#7dd3fc" : undefined }}>
                      {dev.codec_summary}
                    </div>
                  </div>

                  <div className="device-actions">
                    <span style={{ fontSize: 11.5, color: "#64748b" }}>
                      {dev.apollo_ready ? "4:4:4 10-bit 就绪" : "Probe 2 渲染窗可用"}
                    </span>
                    <button className="btn btn-primary" onClick={() => launchStream(dev)}>
                      <Play size={13} /> 启动原生 120Hz 窗
                    </button>
                  </div>
                </div>
              ))}
            </div>

            {statusMsg && (
              <div style={{ fontSize: 12, color: "#93c5fd", display: "flex", alignItems: "center", gap: 6 }}>
                <Sparkles size={13} /> {statusMsg}
              </div>
            )}
          </>
        ) : (
          <div className="device-card" style={{ gap: 14 }}>
            <div style={{ fontSize: 14, fontWeight: 600 }}>2×2 快捷键规则（已在 Rust `crates/input-map` 单测通过）</div>
            <div className="device-meta" style={{ gap: 10, lineHeight: 1.7 }}>
              <div>• <strong>Mac → Windows（办公智能）</strong>：Cmd+C/V/X/A/Z/S/F/T/W → 自动映射为 Ctrl+...；<strong>物理 Ctrl 原样透传给终端（Ctrl+C 绝不冲突）</strong>；Cmd+Q/H 本地保护不误关客户端。</div>
              <div>• <strong>Windows → Mac（办公智能）</strong>：Ctrl+C/V/X/A/Z/S/F/T/W → 自动映射为 Cmd+...。</div>
              <div>• <strong>Mac → Mac / Win → Win</strong>：原生键位 100% 透传，应用切换键可按需开关。</div>
              <div>• <strong>验证方法</strong>：打开任意设备的原生 Metal 窗，按 <code>Cmd+C</code>、<code>Ctrl+C</code>、<code>Cmd+Q</code>，展开顶部悬浮球即可看到实时映射结果。</div>
            </div>
          </div>
        )}
      </main>
    </div>
  );
}
