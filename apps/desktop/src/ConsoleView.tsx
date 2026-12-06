import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Monitor,
  Laptop,
  ChevronUp,
  ChevronDown,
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
  RefreshCw,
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
    subtitle: "HEVC 10-bit 4:4:4 · 120Hz",
    preset: "true_color_office",
    fps: 120,
    bitrate: 80000,
    virtualDisplay: true,
    privacy: false,
  },
  {
    id: "privacy-office",
    title: "隐私超级屏",
    subtitle: "自动熄灭物理屏 · 4:4:4",
    preset: "true_color_office",
    fps: 120,
    bitrate: 80000,
    virtualDisplay: true,
    privacy: true,
  },
];

function WindowsFourPaneIcon() {
  return (
    <svg width="12" height="12" viewBox="0 0 12 12" fill="currentColor">
      <rect x="0.8" y="0.8" width="4.6" height="4.6" rx="0.8" />
      <rect x="6.6" y="0.8" width="4.6" height="4.6" rx="0.8" />
      <rect x="0.8" y="6.6" width="4.6" height="4.6" rx="0.8" />
      <rect x="6.6" y="6.6" width="4.6" height="4.6" rx="0.8" />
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

  function showToast(msg: string) {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? "" : cur)), 2400);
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
      await invoke("open_stream_window", { config: cfg });
      showToast(`已进入 ${dev.name} 虚拟屏 1 (120Hz 原生 Metal 窗)`);
    } catch (e) {
      showToast(`连接失败: ${String(e)}`);
    }
  }

  function addQuickPresets() {
    if (quickItems.length === 0) {
      setQuickItems(DEFAULT_QUICK_ITEMS);
      showToast("已添加常用情景到快速启动");
    } else {
      showToast("已在快速启动中配置好情景");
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
                <Monitor size={15} strokeWidth={1.8} />
                <span>我的设备</span>
              </span>
              {myDevOpen ? <ChevronUp size={14} color="#71717a" /> : <ChevronDown size={14} color="#71717a" />}
            </button>

            {myDevOpen && (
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
                      {dev.os === "macos" ? <Laptop size={12} /> : <WindowsFourPaneIcon />}
                    </span>
                    <span className="uu-device-label">{dev.name}</span>
                  </button>
                ))}

                <button
                  className={`uu-nav-row ${navSection === "all" ? "active" : ""}`}
                  onClick={() => setNavSection("all")}
                >
                  <span className="uu-blue-icon">
                    <Grid size={16} />
                  </span>
                  <span>全部设备</span>
                </button>
              </div>
            )}
          </div>

          <div>
            <button className="uu-group-header" onClick={() => setAssistOpen((v) => !v)}>
              <span className="uu-group-left">
                <Headphones size={15} strokeWidth={1.8} />
                <span>远程协助</span>
              </span>
              {assistOpen ? <ChevronUp size={14} color="#71717a" /> : <ChevronDown size={14} color="#71717a" />}
            </button>

            {assistOpen && (
              <div className="uu-nav-items">
                <button
                  className={`uu-nav-row ${navSection === "assist" ? "active" : ""}`}
                  onClick={() => setNavSection("assist")}
                >
                  <span className="uu-blue-icon">
                    <Monitor size={16} />
                  </span>
                  <span>开始协助</span>
                </button>
                <button
                  className={`uu-nav-row ${navSection === "fav" ? "active" : ""}`}
                  onClick={() => setNavSection("fav")}
                >
                  <span className="uu-blue-icon">
                    <Bookmark size={16} />
                  </span>
                  <span>收藏设备</span>
                </button>
              </div>
            )}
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
                  title="查看节点详情"
                  onClick={() =>
                    showToast(
                      `${currentDevice.ip}:${currentDevice.media_port} · ${currentDevice.codec_summary}`
                    )
                  }
                >
                  <MoreVertical size={16} />
                </button>
              </>
            ) : (
              <span className="uu-header-title">
                {navSection === "all"
                  ? "全部设备"
                  : navSection === "assist"
                  ? "直连与远程协助"
                  : "收藏设备"}
              </span>
            )}
          </div>

          <div className="uu-header-actions">
            <button
              className="uu-circle-btn"
              title="刷新 Tailscale 设备"
              onClick={() => {
                refreshDevices();
                showToast("已刷新在线设备");
              }}
            >
              <RefreshCw size={15} />
            </button>
            <button
              className="uu-circle-btn"
              title="复制设备地址"
              onClick={() => {
                if (currentDevice) {
                  navigator.clipboard?.writeText(`${currentDevice.ip}:${currentDevice.media_port}`);
                  showToast(`已复制 ${currentDevice.ip}:${currentDevice.media_port}`);
                }
              }}
            >
              <Copy size={15} />
            </button>
            <button
              className="uu-circle-btn"
              title="连接状态"
              onClick={() =>
                showToast(
                  telemetry?.active
                    ? `串流运行中 · ${telemetry.measured_fps.toFixed(0)} fps`
                    : "当前无活跃串流会话"
                )
              }
            >
              <Bell size={15} />
            </button>
            <button
              className="uu-circle-btn"
              title="本机信息"
              onClick={() => showToast("FastDesk · Mac↔Win / Mac↔Mac / Win↔Win")}
            >
              <User size={15} />
            </button>
            <button
              className={`uu-circle-btn ${drawerOpen ? "active" : ""}`}
              title="画质、超级屏与键位设置"
              onClick={() => setDrawerOpen((v) => !v)}
            >
              <Menu size={16} />
            </button>
          </div>
        </header>

        <div className="uu-content">
          {navSection === "device" && currentDevice ? (
            <>
              {/* Hero Desktop Card (exact Screenshot 1 geometry) */}
              <section className="uu-hero-card">
                <div className="uu-hero-banner" onClick={() => launchDesktop(currentDevice)}>
                  <div className="uu-hero-grid" />
                  <div className="uu-hero-glow" />
                  <div className="uu-hero-badge">
                    <span className="uu-status-dot online" />
                    <span>
                      {currentDevice.apollo_ready
                        ? `${currentDevice.codec_summary} · 120Hz`
                        : `${currentDevice.ip} · 原生 Metal 120Hz`}
                    </span>
                  </div>
                  <div className="uu-enter-cta">
                    <span>进入桌面</span>
                    <ArrowRight size={17} />
                  </div>
                </div>

                <div className="uu-action-strip">
                  <button
                    className="uu-action-btn"
                    onClick={() => showToast("文件传输与双向图文剪贴板将在 Stage 1 Sidecar 接入")}
                  >
                    <FolderSync size={15} strokeWidth={1.7} />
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
                        next === "true_color_office"
                          ? "已切换真彩模式 (HEVC 10-bit 4:4:4)"
                          : "已切换流畅省流 (4:2:0)"
                      );
                    }}
                  >
                    <PlaySquare size={15} strokeWidth={1.7} />
                    <span>真彩模式</span>
                    <span className="uu-mini-tag">4:4:4</span>
                  </button>
                  <button
                    className={`uu-action-btn ${virtualDisplay ? "active" : ""}`}
                    onClick={() => {
                      setVirtualDisplay((v) => !v);
                      showToast(!virtualDisplay ? "已启用自适应虚拟主屏" : "已关闭虚拟主屏");
                    }}
                  >
                    <Terminal size={15} strokeWidth={1.7} />
                    <span>超级屏</span>
                  </button>
                  <button
                    className={`uu-action-btn ${privacyScreen ? "active" : ""}`}
                    onClick={() => {
                      setPrivacyScreen((v) => !v);
                      showToast(!privacyScreen ? "连入时将开启隐私屏" : "已关闭隐私屏");
                    }}
                  >
                    <Cable size={15} strokeWidth={1.7} />
                    <span>隐私屏</span>
                  </button>
                  <button
                    className="uu-action-btn"
                    title="更多设置"
                    onClick={() => setDrawerOpen(true)}
                  >
                    <LayoutGrid size={16} strokeWidth={1.7} />
                  </button>
                </div>
              </section>

              {/* Quick Launch Section */}
              <section>
                <div className="uu-section-title">快速启动</div>
                {quickItems.length === 0 ? (
                  <div className="uu-quick-box" onClick={addQuickPresets}>
                    <div className="uu-quick-plus">
                      <Plus size={22} strokeWidth={1.8} />
                    </div>
                    <span style={{ fontSize: 13.5, color: "#3f3f46" }}>添加</span>
                  </div>
                ) : (
                  <div className="uu-quick-grid">
                    {quickItems.map((q) => (
                      <button
                        key={q.id}
                        className="uu-quick-item"
                        onClick={() => launchDesktop(currentDevice, q)}
                      >
                        <div style={{ fontSize: 13.5, fontWeight: 600, color: "#18181b" }}>
                          {q.title}
                        </div>
                        <div style={{ fontSize: 11.5, color: "#71717a" }}>{q.subtitle}</div>
                      </button>
                    ))}
                    <button
                      className="uu-quick-item"
                      style={{
                        borderStyle: "dashed",
                        alignItems: "center",
                        justifyContent: "center",
                        color: "#71717a",
                      }}
                      onClick={() => setDrawerOpen(true)}
                    >
                      <Plus size={18} />
                      <span style={{ fontSize: 12 }}>自定义情景</span>
                    </button>
                  </div>
                )}
              </section>
            </>
          ) : (
            <section className="uu-all-grid">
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
                        {dev.os === "macos" ? <Laptop size={12} /> : <WindowsFourPaneIcon />}
                      </span>
                      <span style={{ fontWeight: 600, fontSize: 14 }}>{dev.name}</span>
                    </div>
                    <span className={`uu-online-pill ${dev.online ? "" : "offline"}`}>
                      <span className={`uu-status-dot ${dev.online ? "online" : "offline"}`} />
                      {dev.online ? "在线" : "离线"}
                    </span>
                  </div>
                  <div style={{ fontSize: 12, color: "#71717a" }}>
                    {dev.ip}:{dev.media_port} · {dev.codec_summary}
                  </div>
                </div>
              ))}
            </section>
          )}
        </div>

        {/* Settings Slide-Over Drawer */}
        {drawerOpen && (
          <div className="uu-drawer-mask" onClick={() => setDrawerOpen(false)}>
            <div className="uu-drawer" onClick={(e) => e.stopPropagation()}>
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                <span style={{ fontSize: 15, fontWeight: 600 }}>偏好与连接设置</span>
                <button className="uu-dots-btn" onClick={() => setDrawerOpen(false)}>
                  <X size={16} />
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
                <span>自适应虚拟主屏（超级屏）</span>
                <button
                  className={`uu-switch ${virtualDisplay ? "on" : ""}`}
                  onClick={() => setVirtualDisplay((v) => !v)}
                />
              </div>

              <div className="uu-setting-row">
                <span>隐私屏（自动遮蔽物理屏）</span>
                <button
                  className={`uu-switch ${privacyScreen ? "on" : ""}`}
                  onClick={() => setPrivacyScreen((v) => !v)}
                />
              </div>

              <div className="uu-setting-row">
                <span>自由鼠标（移出窗口不锁死）</span>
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
                <span>2×2 办公键位 (Cmd↔Ctrl 保留 Ctrl+C)</span>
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
        )}

        {toast && <div className="uu-toast">{toast}</div>}
      </main>
    </div>
  );
}
