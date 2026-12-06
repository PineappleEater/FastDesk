import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Monitor,
  Laptop,
  ChevronUp,
  MoreVertical,
  Copy,
  Bell,
  User,
  Menu,
  ArrowRight,
  FolderSync,
  PlaySquare,
  Terminal,
  Cable,
  LayoutGrid,
  Plus,
  Bookmark,
  Headphones,
  Grid,
  X,
} from "lucide-react";
import type {
  KeymapMode,
  MouseMode,
  PeerDevice,
  QualityPreset,
  StreamConfig,
  StreamTelemetry,
} from "./types";

interface QuickPreset {
  id: string;
  title: string;
  subtitle: string;
  preset: QualityPreset;
  fps: number;
  bitrate: number;
  virtualDisplay: boolean;
  privacy: boolean;
}

const DEFAULT_QUICK_ITEMS: QuickPreset[] = [
  {
    id: "office444",
    title: "真彩办公 4:4:4",
    subtitle: "HEVC 10-bit · 120Hz",
    preset: "true_color_office",
    fps: 120,
    bitrate: 80000,
    virtualDisplay: true,
    privacy: false,
  },
  {
    id: "privacy-office",
    title: "隐私超级屏",
    subtitle: "熄灭物理屏 · 4:4:4",
    preset: "true_color_office",
    fps: 120,
    bitrate: 80000,
    virtualDisplay: true,
    privacy: true,
  },
];

function WindowsFourPaneIcon() {
  return (
    <svg width="11" height="11" viewBox="0 0 12 12" fill="currentColor">
      <rect x="0.8" y="0.8" width="4.6" height="4.6" rx="0.6" />
      <rect x="6.6" y="0.8" width="4.6" height="4.6" rx="0.6" />
      <rect x="0.8" y="6.6" width="4.6" height="4.6" rx="0.6" />
      <rect x="6.6" y="6.6" width="4.6" height="4.6" rx="0.6" />
    </svg>
  );
}

/** Restrained monochrome architectural nightscape SVG — zero neon AI glow */
function HeroPreviewArtwork() {
  return (
    <svg
      className="uu-hero-art"
      viewBox="0 0 800 320"
      preserveAspectRatio="xMidYMid slice"
      aria-hidden="true"
    >
      <defs>
        <linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="#12141a" />
          <stop offset="58%" stopColor="#181b22" />
          <stop offset="100%" stopColor="#0c0d11" />
        </linearGradient>
        <radialGradient id="haze" cx="50%" cy="54%" r="48%">
          <stop offset="0%" stopColor="#2c313c" stopOpacity="0.55" />
          <stop offset="100%" stopColor="#12141a" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="bldg" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="#22262f" />
          <stop offset="100%" stopColor="#0d0f14" />
        </linearGradient>
      </defs>
      <rect width="800" height="320" fill="url(#sky)" />
      <rect width="800" height="320" fill="url(#haze)" />
      {/* Subtle architectural perspective lines */}
      <g stroke="rgba(255,255,255,0.045)" strokeWidth="1" fill="none">
        <line x1="0" y1="210" x2="800" y2="210" />
        <line x1="120" y1="0" x2="340" y2="320" />
        <line x1="680" y1="0" x2="460" y2="320" />
      </g>
      {/* Clean dark skyline silhouettes */}
      <g fill="url(#bldg)" opacity="0.88">
        <rect x="42" y="138" width="58" height="182" />
        <rect x="112" y="96" width="44" height="224" />
        <rect x="168" y="152" width="76" height="168" />
        <rect x="266" y="74" width="52" height="246" />
        <rect x="330" y="120" width="66" height="200" />
        <rect x="414" y="62" width="58" height="258" />
        <rect x="486" y="110" width="72" height="210" />
        <rect x="574" y="88" width="48" height="232" />
        <rect x="636" y="136" width="64" height="184" />
        <rect x="712" y="114" width="54" height="206" />
      </g>
      {/* Subtle architectural window flecks (warm ivory, low opacity) */}
      <g fill="rgba(232,236,244,0.16)">
        <rect x="122" y="112" width="10" height="2" />
        <rect x="122" y="122" width="16" height="2" />
        <rect x="278" y="92" width="14" height="2" />
        <rect x="278" y="108" width="22" height="2" />
        <rect x="278" y="132" width="12" height="2" />
        <rect x="428" y="80" width="18" height="2" />
        <rect x="428" y="96" width="26" height="2" />
        <rect x="428" y="118" width="14" height="2" />
        <rect x="502" y="130" width="22" height="2" />
        <rect x="586" y="106" width="16" height="2" />
        <rect x="586" y="126" width="12" height="2" />
        <rect x="652" y="154" width="18" height="2" />
      </g>
    </svg>
  );
}

export default function ConsoleView() {
  const [devices, setDevices] = useState<PeerDevice[]>([]);
  const [selectedId, setSelectedId] = useState<string>("");
  const [navSection, setNavSection] = useState<"device" | "all" | "assist" | "fav">("device");
  const [myDevOpen, setMyDevOpen] = useState(true);
  const [assistOpen, setAssistOpen] = useState(true);
  const [drawerOpen, setDrawerOpen] = useState(false);

  const [preset, setPreset] = useState<QualityPreset>("true_color_office");
  const [mouseMode, setMouseMode] = useState<MouseMode>("free_absolute");
  const [keymapMode, setKeymapMode] = useState<KeymapMode>("office_smart");
  const [virtualDisplay, setVirtualDisplay] = useState(true);
  const [privacyScreen, setPrivacyScreen] = useState(false);
  const [quickItems, setQuickItems] = useState<QuickPreset[]>([]);
  const [telemetry, setTelemetry] = useState<StreamTelemetry | null>(null);
  const [toast, setToast] = useState("");
  const [connecting, setConnecting] = useState(false);
  const [pairModal, setPairModal] = useState<{
    dev: PeerDevice;
    pin: string;
    webUrl: string;
    status: string;
  } | null>(null);

  function showToast(msg: string) {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? "" : cur)), 2000);
  }

  async function refreshDevices() {
    try {
      const list = await invoke<PeerDevice[]>("discover_devices");
      setDevices(list);
      if (!selectedId && list.length > 0) {
        setSelectedId(list[0].id);
      }
    } catch (e) {
      showToast(`设备扫描失败: ${String(e)}`);
    }
  }

  useEffect(() => {
    refreshDevices();
    const t = setInterval(async () => {
      try {
        const res = await invoke<StreamTelemetry>("get_stream_telemetry");
        setTelemetry(res);
      } catch {
        // ignore outside tauri
      }
    }, 500);
    return () => clearInterval(t);
  }, []);

  const currentDevice =
    devices.find((d) => d.id === selectedId) ?? devices[0] ?? null;

  async function launchDesktop(dev: PeerDevice, override?: Partial<QuickPreset>) {
    if (connecting) return;
    setConnecting(true);
    const usePreset = override?.preset ?? preset;
    const cfg: StreamConfig = {
      host_name: dev.name,
      host_ip: dev.ip,
      host_os: dev.os,
      media_port: dev.media_port,
      width: 2560,
      height: 1600,
      fps: override?.fps ?? (usePreset === "smooth_low_bandwidth" ? 60 : 120),
      bitrate_kbps: override?.bitrate ?? (usePreset === "smooth_low_bandwidth" ? 20000 : 80000),
      preset: usePreset,
      mouse_mode: mouseMode,
      keymap_mode: keymapMode,
      virtual_display: override?.virtualDisplay ?? virtualDisplay,
      privacy_screen: override?.privacy ?? privacyScreen,
    };
    try {
      const mode = await invoke<string>("open_stream_window", { config: cfg });
      if (mode === "live_stream") {
        showToast(`已连接 ${dev.name} · 120Hz 4:4:4`);
      }
    } catch (e) {
      const err = String(e);
      if (err.includes("NOT_PAIRED")) {
        const pin = await invoke<string>("generate_pair_pin");
        const webUrl = `https://${dev.ip}:${dev.media_port + 1}/pin`;
        setPairModal({
          dev,
          pin,
          webUrl,
          status: "等待在被控端 Apollo 网页输入下方 4 位 PIN...",
        });
        invoke<string>("pair_host", {
          ip: dev.ip,
          mediaPort: dev.media_port,
          pin,
        })
          .then(async () => {
            setPairModal(null);
            showToast("配对成功，正在进入桌面...");
            await invoke("open_stream_window", { config: cfg });
          })
          .catch((pe) => {
            setPairModal((cur) =>
              cur ? { ...cur, status: `配对失败：${String(pe)}` } : null
            );
          });
      } else {
        showToast(`连接失败: ${err}`);
      }
    } finally {
      setConnecting(false);
    }
  }

  function addQuickPresets() {
    if (quickItems.length === 0) {
      setQuickItems(DEFAULT_QUICK_ITEMS);
    } else {
      setDrawerOpen(true);
    }
  }

  return (
    <div className="uu-shell">
      {/* Left macOS Sidebar */}
      <aside className="uu-sidebar">
        <div className="uu-drag-spacer" data-tauri-drag-region />
        <div className="uu-sidebar-scroll">
          <div>
            <button className="uu-group-header" onClick={() => setMyDevOpen((v) => !v)}>
              <span className="uu-group-left">
                <Monitor size={15} strokeWidth={1.65} />
                <span>我的设备</span>
              </span>
              <span className={`uu-chevron ${myDevOpen ? "" : "collapsed"}`}>
                <ChevronUp size={13.5} />
              </span>
            </button>

            <div className={`uu-collapse ${myDevOpen ? "" : "closed"}`}>
              <div className="uu-collapse-inner">
                <div className="uu-nav-items">
                  {devices.map((dev) => (
                    <button
                      key={dev.id}
                      className={`uu-nav-row ${navSection === "device" && selectedId === dev.id ? "active" : ""}`}
                      onClick={() => {
                        setSelectedId(dev.id);
                        setNavSection("device");
                      }}
                    >
                      <span className={`uu-status-dot ${dev.online ? "online" : "offline"}`} />
                      <span className={`uu-os-badge ${dev.os === "macos" ? "mac" : ""}`}>
                        {dev.os === "macos" ? <Laptop size={11} /> : <WindowsFourPaneIcon />}
                      </span>
                      <span className="uu-device-label">{dev.name}</span>
                    </button>
                  ))}

                  <button
                    className={`uu-nav-row ${navSection === "all" ? "active" : ""}`}
                    onClick={() => setNavSection("all")}
                  >
                    <span className="uu-blue-icon">
                      <Grid size={15} />
                    </span>
                    <span>全部设备</span>
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div>
            <button className="uu-group-header" onClick={() => setAssistOpen((v) => !v)}>
              <span className="uu-group-left">
                <Headphones size={15} strokeWidth={1.65} />
                <span>远程协助</span>
              </span>
              <span className={`uu-chevron ${assistOpen ? "" : "collapsed"}`}>
                <ChevronUp size={13.5} />
              </span>
            </button>

            <div className={`uu-collapse ${assistOpen ? "" : "closed"}`}>
              <div className="uu-collapse-inner">
                <div className="uu-nav-items">
                  <button
                    className={`uu-nav-row ${navSection === "assist" ? "active" : ""}`}
                    onClick={() => setNavSection("assist")}
                  >
                    <span className="uu-blue-icon">
                      <Monitor size={15} />
                    </span>
                    <span>开始协助</span>
                  </button>
                  <button
                    className={`uu-nav-row ${navSection === "fav" ? "active" : ""}`}
                    onClick={() => setNavSection("fav")}
                  >
                    <span className="uu-blue-icon">
                      <Bookmark size={15} />
                    </span>
                    <span>收藏设备</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </aside>

      {/* Right Main Pane */}
      <main className="uu-main">
        <header className="uu-header" data-tauri-drag-region>
          <div className="uu-header-left">
            {navSection === "device" && currentDevice ? (
              <>
                <span className={`uu-online-pill ${currentDevice.online ? "" : "offline"}`}>
                  <span
                    className={`uu-status-dot ${currentDevice.online ? "online" : "offline"}`}
                  />
                  {currentDevice.online ? "在线" : "离线"}
                </span>
                <span className="uu-header-title">{currentDevice.name}</span>
                <button
                  className="uu-dots-btn"
                  title="节点信息"
                  onClick={() =>
                    showToast(
                      `${currentDevice.ip}:${currentDevice.media_port} · ${currentDevice.codec_summary}`
                    )
                  }
                >
                  <MoreVertical size={15} />
                </button>
              </>
            ) : (
              <span className="uu-header-title">
                {navSection === "all"
                  ? "全部设备"
                  : navSection === "assist"
                  ? "远程协助"
                  : "收藏设备"}
              </span>
            )}
          </div>

          {/* Exact 4 circular icon buttons matching Screenshot 1 */}
          <div className="uu-header-actions">
            <button
              className="uu-circle-btn"
              title="刷新并复制设备地址"
              onClick={() => {
                refreshDevices();
                if (currentDevice) {
                  navigator.clipboard?.writeText(`${currentDevice.ip}:${currentDevice.media_port}`);
                  showToast(`已刷新 · ${currentDevice.ip}:${currentDevice.media_port}`);
                }
              }}
            >
              <Copy size={14.5} strokeWidth={1.65} />
            </button>
            <button
              className="uu-circle-btn"
              title="连接状态"
              onClick={() =>
                showToast(
                  telemetry?.active
                    ? `会话运行中 · ${telemetry.measured_fps.toFixed(0)} fps`
                    : currentDevice
                    ? `${currentDevice.codec_summary}`
                    : "就绪"
                )
              }
            >
              <Bell size={14.5} strokeWidth={1.65} />
            </button>
            <button
              className="uu-circle-btn"
              title="本机设备"
              onClick={() => showToast("FastDesk · 本地节点就绪")}
            >
              <User size={14.5} strokeWidth={1.65} />
            </button>
            <button
              className={`uu-circle-btn ${drawerOpen ? "active" : ""}`}
              title="设置"
              onClick={() => setDrawerOpen((v) => !v)}
            >
              <Menu size={15} strokeWidth={1.65} />
            </button>
          </div>
        </header>

        <div className="uu-content">
          {navSection === "device" && currentDevice ? (
            <div className="uu-content-stage" key={currentDevice.id}>
              {/* Hero Preview Card — clean 8px corners, zero badges/clutter */}
              <section className="uu-hero-card">
                <div className="uu-hero-banner" onClick={() => launchDesktop(currentDevice)}>
                  <HeroPreviewArtwork />
                  <div className="uu-hero-vignette" />
                  <div className="uu-enter-cta">
                    <span>进入桌面</span>
                    <span className="uu-enter-arrow">
                      <ArrowRight size={16} strokeWidth={1.75} />
                    </span>
                  </div>
                </div>

                <div className="uu-action-strip">
                  <button
                    className="uu-action-btn"
                    onClick={() => showToast("文件传输将在 Stage 1 Sidecar 接入")}
                  >
                    <FolderSync size={14.5} strokeWidth={1.65} />
                    <span>文件传输</span>
                  </button>
                  <button
                    className={`uu-action-btn ${preset === "true_color_office" ? "active" : ""}`}
                    onClick={() => {
                      const next =
                        preset === "true_color_office"
                          ? "smooth_low_bandwidth"
                          : "true_color_office";
                      setPreset(next);
                      showToast(
                        next === "true_color_office" ? "已切换真彩 4:4:4" : "已切换流畅 4:2:0"
                      );
                    }}
                  >
                    <PlaySquare size={14.5} strokeWidth={1.65} />
                    <span>真彩模式</span>
                    <span className="uu-mini-tag">4:4:4</span>
                  </button>
                  <button
                    className={`uu-action-btn ${virtualDisplay ? "active" : ""}`}
                    onClick={() => {
                      setVirtualDisplay((v) => !v);
                      showToast(!virtualDisplay ? "已开启超级屏" : "已关闭超级屏");
                    }}
                  >
                    <Terminal size={14.5} strokeWidth={1.65} />
                    <span>超级屏</span>
                    <span className="uu-action-dot" />
                  </button>
                  <button
                    className={`uu-action-btn ${privacyScreen ? "active" : ""}`}
                    onClick={() => {
                      setPrivacyScreen((v) => !v);
                      showToast(!privacyScreen ? "已开启隐私屏" : "已关闭隐私屏");
                    }}
                  >
                    <Cable size={14.5} strokeWidth={1.65} />
                    <span>隐私屏</span>
                    <span className="uu-action-dot" />
                  </button>
                  <button
                    className="uu-action-btn"
                    title="偏好设置"
                    onClick={() => setDrawerOpen(true)}
                  >
                    <LayoutGrid size={15} strokeWidth={1.65} />
                  </button>
                </div>
              </section>

              {/* Quick Launch Section */}
              <section>
                <div className="uu-section-title">快速启动</div>
                {quickItems.length === 0 ? (
                  <div className="uu-quick-box" onClick={addQuickPresets}>
                    <div className="uu-quick-plus">
                      <Plus size={20} strokeWidth={1.7} />
                    </div>
                    <span style={{ fontSize: 13, color: "#3f434a" }}>添加</span>
                  </div>
                ) : (
                  <div className="uu-quick-grid">
                    {quickItems.map((q) => (
                      <button
                        key={q.id}
                        className="uu-quick-item"
                        onClick={() => launchDesktop(currentDevice, q)}
                      >
                        <div style={{ fontSize: 13.5, fontWeight: 550, color: "#1a1b1e" }}>
                          {q.title}
                        </div>
                        <div style={{ fontSize: 11.5, color: "#7c818c" }}>{q.subtitle}</div>
                      </button>
                    ))}
                    <button
                      className="uu-quick-item"
                      style={{
                        borderStyle: "dashed",
                        alignItems: "center",
                        justifyContent: "center",
                        color: "#7c818c",
                      }}
                      onClick={() => setDrawerOpen(true)}
                    >
                      <Plus size={16} />
                      <span style={{ fontSize: 12 }}>更多情景</span>
                    </button>
                  </div>
                )}
              </section>
            </div>
          ) : (
            <section className="uu-all-grid uu-content-stage" key={navSection}>
              {devices.map((dev) => (
                <div
                  key={dev.id}
                  className="uu-all-card"
                  onClick={() => {
                    setSelectedId(dev.id);
                    setNavSection("device");
                  }}
                >
                  <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                      <span className={`uu-os-badge ${dev.os === "macos" ? "mac" : ""}`}>
                        {dev.os === "macos" ? <Laptop size={11} /> : <WindowsFourPaneIcon />}
                      </span>
                      <span style={{ fontWeight: 550, fontSize: 14 }}>{dev.name}</span>
                    </div>
                    <span className={`uu-online-pill ${dev.online ? "" : "offline"}`}>
                      <span className={`uu-status-dot ${dev.online ? "online" : "offline"}`} />
                      {dev.online ? "在线" : "离线"}
                    </span>
                  </div>
                  <div style={{ fontSize: 12, color: "#7c818c" }}>
                    {dev.ip}:{dev.media_port} · {dev.codec_summary}
                  </div>
                </div>
              ))}
            </section>
          )}
        </div>

        {/* Always-mounted drawer for smooth open/close slide transition */}
        <div
          className={`uu-drawer-mask ${drawerOpen ? "open" : ""}`}
          onClick={() => setDrawerOpen(false)}
        >
          <div className="uu-drawer" onClick={(e) => e.stopPropagation()}>
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: 4 }}>
              <span style={{ fontSize: 14.5, fontWeight: 600 }}>设置</span>
              <button className="uu-dots-btn" onClick={() => setDrawerOpen(false)}>
                <X size={15} />
              </button>
            </div>

            <div className="uu-setting-row">
              <span>真彩 4:4:4 (10-bit · 120Hz)</span>
              <button
                className={`uu-switch ${preset === "true_color_office" ? "on" : ""}`}
                onClick={() =>
                  setPreset((p) =>
                    p === "true_color_office" ? "smooth_low_bandwidth" : "true_color_office"
                  )
                }
              />
            </div>

            <div className="uu-setting-row">
              <span>自适应虚拟主屏</span>
              <button
                className={`uu-switch ${virtualDisplay ? "on" : ""}`}
                onClick={() => setVirtualDisplay((v) => !v)}
              />
            </div>

            <div className="uu-setting-row">
              <span>隐私屏</span>
              <button
                className={`uu-switch ${privacyScreen ? "on" : ""}`}
                onClick={() => setPrivacyScreen((v) => !v)}
              />
            </div>

            <div className="uu-setting-row">
              <span>自由鼠标</span>
              <button
                className={`uu-switch ${mouseMode === "free_absolute" ? "on" : ""}`}
                onClick={() =>
                  setMouseMode((m) =>
                    m === "free_absolute" ? "locked_relative" : "free_absolute"
                  )
                }
              />
            </div>

            <div className="uu-setting-row">
              <span>办公键位 (Cmd↔Ctrl)</span>
              <button
                className={`uu-switch ${keymapMode === "office_smart" ? "on" : ""}`}
                onClick={() =>
                  setKeymapMode((k) =>
                    k === "office_smart" ? "passthrough" : "office_smart"
                  )
                }
              />
            </div>
          </div>
        </div>

        {pairModal && (
          <div className="uu-modal-mask" onClick={() => setPairModal(null)}>
            <div className="uu-modal" onClick={(e) => e.stopPropagation()}>
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                <span style={{ fontSize: 15, fontWeight: 600 }}>首次配对 {pairModal.dev.name}</span>
                <button className="uu-dots-btn" onClick={() => setPairModal(null)}>
                  <X size={15} />
                </button>
              </div>
              <div className="uu-pin-code">{pairModal.pin}</div>
              <div style={{ fontSize: 12.5, color: "#5c606a", lineHeight: 1.6 }}>
                请在浏览器打开 <code style={{ userSelect: "text", color: "#1a1b1e" }}>{pairModal.webUrl}</code>，填入上方 4 位 PIN 并提交，完成后将自动进入桌面。
              </div>
              <div style={{ fontSize: 12, color: "#7c818c" }}>{pairModal.status}</div>
            </div>
          </div>
        )}

        {toast && <div className="uu-toast">{toast}</div>}
      </main>
    </div>
  );
}
