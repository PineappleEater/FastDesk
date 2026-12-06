import { useState } from "react";
import {
  ArrowRight,
  ClipboardList,
  Download,
  EyeOff,
  FolderUp,
  Monitor,
  Network,
  Play,
  ShieldCheck,
  SlidersHorizontal,
  Smartphone,
  Terminal,
  X,
} from "lucide-react";
import { primaryDownloadLabel, type PlatformKind } from "./Navbar";

interface HeroStageProps {
  detectedOs: PlatformKind;
  downloadHref: string;
}

interface DemoPeer {
  id: string;
  name: string;
  os: "Windows 11" | "macOS Sequoia";
  mode: string;
  rtt: string;
  codec: string;
}

const DEMO_PEERS: DemoPeer[] = [
  {
    id: "win5090",
    name: "RTX-5090-Studio",
    os: "Windows 11",
    mode: "局域网直连",
    rtt: "1.1ms",
    codec: "HEVC 10-bit 4:4:4 · 120Hz",
  },
  {
    id: "macm4",
    name: "MacBook-Pro-M4",
    os: "macOS Sequoia",
    mode: "校园网直连",
    rtt: "3.2ms",
    codec: "VideoToolbox 4:4:4 · 120Hz",
  },
  {
    id: "homepc",
    name: "Home-Workstation",
    os: "Windows 11",
    mode: "QUIC UDP 打洞",
    rtt: "16ms",
    codec: "HEVC 10-bit 4:4:4 · P2P",
  },
];

export function HeroStage({ detectedOs, downloadHref }: HeroStageProps) {
  const [selectedPeerId, setSelectedPeerId] = useState("win5090");
  const [viewMode, setViewMode] = useState<"console" | "stream">("console");
  const [ccOpen, setCcOpen] = useState(false);
  const [chroma444, setChroma444] = useState(true);
  const [resolution, setResolution] = useState("2560×1600");
  const [privacyScreen, setPrivacyScreen] = useState(false);
  const [mobileTrackpad, setMobileTrackpad] = useState(false);
  const [barPinned, setBarPinned] = useState(false);
  const [cursorCoords, setCursorCoords] = useState({ x: 52, y: 48 });

  const peer = DEMO_PEERS.find((p) => p.id === selectedPeerId) ?? DEMO_PEERS[0];

  return (
    <section id="top" className="hero-section">
      <div className="site-container">
        <div className="hero-header">
          <div className="hero-meta-line mono">
            macOS · Windows · iOS · Android · HEVC 10-bit 4:4:4 · 120Hz
          </div>

          <h1 className="hero-title">
            像本地屏幕一样清晰，
            <br />
            两台电脑装上就能直连。
          </h1>

          <p className="hero-sub">
            FastDesk 通过硬件级 10-bit 4:4:4 传输保持文字与代码锐利无色差。同局域网与校园网自动发现直连，跨网原生 QUIC 打洞，Mac 与 Windows 桌面版均同时作为控制端和被控端运行。
          </p>

          <div className="hero-cta-row">
            <a href={downloadHref} className="btn-primary-ink">
              <Download size={15} />
              <span>{primaryDownloadLabel(detectedOs)}</span>
            </a>
            <a
              href="#demo"
              className="btn-secondary-flat"
              onClick={() => setViewMode("stream")}
            >
              <Play size={14} />
              <span>进入交互演示</span>
            </a>
          </div>

          <div className="hero-specs-row">
            <span>默认 P2P 直连（免中继）</span>
            <span>·</span>
            <span>125-bit 本地密钥派生</span>
            <span>·</span>
            <span>桌面端双向互控</span>
          </div>
        </div>

        {/* Authentic 1:1 FastDesk App Stage */}
        <div id="demo" className="demo-window-wrap">
          <div className="demo-caption-bar">
            <span>悬停桌面卡片可预览平滑放大虚化，点击「进入桌面 →」直接试用悬浮控制栏与控制中心</span>
            <span className="mono">{peer.codec}</span>
          </div>

          <div className="app-frame">
            <div className="app-chrome-bar">
              <div className="window-dots" aria-hidden="true">
                <span className="w-dot" />
                <span className="w-dot" />
                <span className="w-dot" />
              </div>

              <div className="chrome-mode-tabs">
                <button
                  className={`chrome-tab ${viewMode === "console" ? "active" : ""}`}
                  onClick={() => {
                    setViewMode("console");
                    setCcOpen(false);
                  }}
                >
                  <Monitor size={12} />
                  <span>设备列表</span>
                </button>
                <button
                  className={`chrome-tab ${viewMode === "stream" ? "active" : ""}`}
                  onClick={() => setViewMode("stream")}
                >
                  <Play size={12} />
                  <span>远控会话</span>
                </button>
              </div>

              <div className="mono" style={{ fontSize: 11, color: "var(--text-3)" }}>
                FastDesk v0.1.0
              </div>
            </div>

            <div className="app-body-grid">
              <aside className="app-sidebar">
                <div>
                  <div className="app-side-label">我的设备</div>
                  {DEMO_PEERS.map((item) => (
                    <button
                      key={item.id}
                      className={`app-peer-btn ${selectedPeerId === item.id ? "active" : ""}`}
                      onClick={() => setSelectedPeerId(item.id)}
                    >
                      <div className="peer-row-top">
                        <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                          <span className="peer-dot" />
                          <span>{item.name}</span>
                        </span>
                        <span className="peer-rtt mono">{item.rtt}</span>
                      </div>
                      <span className="peer-sub">
                        {item.os} · {item.mode}
                      </span>
                    </button>
                  ))}
                </div>

                <div className="app-side-footer">
                  <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
                    <span className="peer-dot" />
                    <span>P2P 直连（免中继）</span>
                  </span>
                  <span className="mono" style={{ color: "var(--text-3)" }}>双向</span>
                </div>
              </aside>

              <div className="app-stage-pane">
                <div className="demo-header-line">
                  <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                    <span className="peer-dot" />
                    <strong style={{ fontSize: 14 }}>{peer.name}</strong>
                    <span
                      style={{
                        fontSize: 11,
                        padding: "1px 7px",
                        borderRadius: 4,
                        border: "1px solid var(--border)",
                        background: "var(--bg-subtle)",
                        color: "var(--text-2)",
                      }}
                    >
                      {peer.mode} {peer.rtt}
                    </span>
                  </div>
                  <span className="mono" style={{ fontSize: 11, color: "var(--text-3)" }}>
                    {resolution} · 120Hz
                  </span>
                </div>

                {viewMode === "console" ? (
                  <div className="demo-hero-card">
                    <div
                      className="demo-hero-banner"
                      onClick={() => setViewMode("stream")}
                      role="button"
                      tabIndex={0}
                      onKeyDown={(e) => e.key === "Enter" && setViewMode("stream")}
                    >
                      <svg
                        className="demo-wallpaper-svg"
                        viewBox="0 0 800 320"
                        preserveAspectRatio="xMidYMid slice"
                        aria-hidden="true"
                      >
                        <defs>
                          <linearGradient id="deskBg" x1="0" y1="0" x2="0" y2="1">
                            <stop offset="0%" stopColor="#1c2028" />
                            <stop offset="100%" stopColor="#101217" />
                          </linearGradient>
                        </defs>
                        <rect width="800" height="320" fill="url(#deskBg)" />
                        {/* Restrained monochrome/slate desktop window preview */}
                        <rect
                          x="70"
                          y="38"
                          width="420"
                          height="208"
                          rx="5"
                          fill="#181b22"
                          stroke="rgba(255,255,255,0.12)"
                        />
                        <line x1="70" y1="62" x2="490" y2="62" stroke="rgba(255,255,255,0.08)" />
                        <text x="86" y="54" fill="#8c929e" fontSize="10.5" fontFamily="monospace">
                          {peer.name} — crates/render-mac/src/lib.rs
                        </text>
                        <text x="86" y="88" fill="#cbd5e1" fontSize="11.5" fontFamily="monospace">
                          VideoToolbox · P010 10-bit 4:4:4 -&gt; CAMetalLayer
                        </text>
                        <text x="86" y="112" fill="#8c929e" fontSize="11.5" fontFamily="monospace">
                          p2p route: {peer.mode} (rtt {peer.rtt})
                        </text>
                        <text x="86" y="136" fill="#64748b" fontSize="11.5" fontFamily="monospace">
                          sidecar :27995 clipboard + files + display-scale ready
                        </text>

                        <rect
                          x="512"
                          y="56"
                          width="218"
                          height="166"
                          rx="5"
                          fill="#15171d"
                          stroke="rgba(255,255,255,0.1)"
                        />
                        <text x="528" y="80" fill="#a0a6b3" fontSize="10.5" fontFamily="monospace">
                          Frame pacing · 120.0 Hz
                        </text>
                        <polyline
                          fill="none"
                          stroke="rgba(255,255,255,0.45)"
                          strokeWidth="1.6"
                          points="528,176 558,174 588,175 618,172 648,173 678,171 710,172"
                        />
                      </svg>

                      <div className="demo-hero-vignette" />
                      <div className="demo-preview-meta">
                        <span className="demo-meta-chip">实时桌面</span>
                        <span className="demo-meta-chip mono">{peer.rtt}</span>
                      </div>

                      <div className="demo-frameless-cta">
                        <span>进入桌面</span>
                        <span className="demo-frameless-arrow">
                          <ArrowRight size={19} strokeWidth={1.6} />
                        </span>
                      </div>
                    </div>

                    <div className="demo-tool-strip">
                      <div className="demo-tool-item">
                        <FolderUp size={14} />
                        <span>文件快传</span>
                      </div>
                      <div className="demo-tool-item">
                        <Terminal size={14} />
                        <span>一键终端</span>
                      </div>
                      <div className="demo-tool-item">
                        <ClipboardList size={14} />
                        <span>剪贴板历史</span>
                      </div>
                      <div className="demo-tool-item">
                        <Network size={14} />
                        <span>端口映射</span>
                      </div>
                    </div>
                  </div>
                ) : (
                  <div className="sim-stream-canvas">
                    <div className="sim-topbar-trigger">
                      <div className={`sim-floating-bar ${ccOpen || barPinned ? "visible" : ""}`}>
                        <span className="sim-bar-stat mono">
                          <span className="peer-dot" />
                          <span>{peer.name}</span>
                          <span>· 120.0 fps · {peer.rtt}</span>
                          <span>· {chroma444 ? "4:4:4" : "4:2:0"}</span>
                        </span>

                        <button
                          className="sim-bar-btn"
                          onClick={() => setMobileTrackpad((v) => !v)}
                        >
                          <Smartphone size={11.5} />
                          <span>{mobileTrackpad ? "关闭手机触控" : "手机触控"}</span>
                        </button>

                        <button
                          className="sim-bar-btn"
                          onClick={() => setCcOpen((v) => !v)}
                        >
                          <SlidersHorizontal size={11.5} />
                          <span>控制中心</span>
                        </button>

                        <button
                          className="sim-bar-btn danger"
                          onClick={() => {
                            setCcOpen(false);
                            setViewMode("console");
                          }}
                        >
                          <X size={11.5} />
                          <span>退出</span>
                        </button>
                      </div>
                    </div>

                    {ccOpen && (
                      <div className="sim-cc-menu">
                        <div style={{ display: "flex", justifyContent: "space-between", fontWeight: 600 }}>
                          <span>控制中心</span>
                          <button
                            style={{ background: "none", border: "none", color: "var(--text-3)", cursor: "pointer" }}
                            onClick={() => setCcOpen(false)}
                          >
                            <X size={13} />
                          </button>
                        </div>

                        <div className="sim-cc-row">
                          <span style={{ color: "var(--text-2)" }}>画质色彩</span>
                          <div className="sim-pill-group">
                            <button
                              className={`sim-pill ${chroma444 ? "active" : ""}`}
                              onClick={() => setChroma444(true)}
                            >
                              4:4:4 真彩
                            </button>
                            <button
                              className={`sim-pill ${!chroma444 ? "active" : ""}`}
                              onClick={() => setChroma444(false)}
                            >
                              4:2:0 流畅
                            </button>
                          </div>
                        </div>

                        <div className="sim-cc-row">
                          <span style={{ color: "var(--text-2)" }}>分辨率</span>
                          <div className="sim-pill-group">
                            {["2560×1600", "3840×2160"].map((r) => (
                              <button
                                key={r}
                                className={`sim-pill ${resolution === r ? "active" : ""}`}
                                onClick={() => setResolution(r)}
                              >
                                {r === "3840×2160" ? "4K" : "2.5K"}
                              </button>
                            ))}
                          </div>
                        </div>

                        <div className="sim-cc-row">
                          <span style={{ color: "var(--text-2)" }}>防窥隐私屏</span>
                          <button
                            className={`sim-pill ${privacyScreen ? "active" : ""}`}
                            onClick={() => setPrivacyScreen((v) => !v)}
                          >
                            {privacyScreen ? "已熄屏" : "开启"}
                          </button>
                        </div>

                        <div className="sim-cc-row">
                          <span style={{ color: "var(--text-2)" }}>固定顶部栏</span>
                          <button
                            className={`sim-pill ${barPinned ? "active" : ""}`}
                            onClick={() => setBarPinned((v) => !v)}
                          >
                            {barPinned ? "已固定" : "自动隐藏"}
                          </button>
                        </div>
                      </div>
                    )}

                    <div
                      style={{
                        position: "absolute",
                        top: 8,
                        left: 12,
                        fontSize: 11,
                        color: "rgba(160,166,179,0.75)",
                        zIndex: 4,
                      }}
                    >
                      将鼠标移至顶部边缘呼出控制栏
                    </div>

                    <div className="sim-desktop-workspace">
                      <div className={`sim-ide-pane mono ${chroma444 ? "" : "chroma-420"}`}>
                        <div style={{ color: "#8c929e", marginBottom: 8 }}>
                          fastdesk · {peer.name} · {resolution} ·{" "}
                          <span>{chroma444 ? "10-bit 4:4:4" : "4:2:0"}</span>
                        </div>
                        <div>
                          <span style={{ color: "#f43f5e" }}>pub async fn</span>{" "}
                          <span style={{ color: "#38bdf8" }}>connect_direct_first</span>(peer: &amp;EndpointId) {"{"}
                        </div>
                        <div style={{ paddingLeft: 14 }}>
                          <span style={{ color: "#cbd5e1" }}>let route = race!(lan_mdns(), campus(), quic_p2p());</span>
                        </div>
                        <div style={{ paddingLeft: 14 }}>
                          <span style={{ color: "#8c929e" }}>// pointer: ({cursorCoords.x}%, {cursorCoords.y}%)</span>
                        </div>
                        <div>{"}"}</div>
                      </div>

                      <div className="sim-terminal-pane mono">
                        <div>
                          <div style={{ color: "#e2e8f0", marginBottom: 6 }}>
                            $ fastdesk status
                          </div>
                          <div style={{ color: "#8c929e" }}>route: {peer.mode}</div>
                          <div style={{ color: "#8c929e" }}>video: HEVC {chroma444 ? "4:4:4" : "4:2:0"} 120Hz</div>
                          <div style={{ color: "#8c929e" }}>privacy: {privacyScreen ? "screen off" : "normal"}</div>
                        </div>
                        <button
                          className="sim-bar-btn"
                          style={{ alignSelf: "flex-start" }}
                          onClick={() => setCcOpen(true)}
                        >
                          <ShieldCheck size={11.5} />
                          <span>打开控制中心</span>
                        </button>
                      </div>

                      {privacyScreen && (
                        <div className="sim-privacy-curtain">
                          <EyeOff size={22} color="#eef0f4" />
                          <strong style={{ fontSize: 14 }}>远端物理屏幕已进入防窥黑屏</strong>
                          <span style={{ fontSize: 12, color: "#a0a6b3", maxWidth: 340 }}>
                            被控主机实体显示器关闭并屏蔽本地输入，主控画面保持正常显示。
                          </span>
                          <button
                            className="sim-bar-btn"
                            onClick={() => setPrivacyScreen(false)}
                          >
                            退出防窥演示
                          </button>
                        </div>
                      )}
                    </div>

                    {mobileTrackpad && (
                      <div className="sim-mobile-overlay">
                        <div style={{ display: "flex", justifyContent: "space-between", fontSize: 11.5, marginBottom: 6 }}>
                          <span style={{ fontWeight: 600 }}>手机触控板</span>
                          <button
                            style={{ background: "none", border: "none", color: "var(--text-3)", cursor: "pointer" }}
                            onClick={() => setMobileTrackpad(false)}
                          >
                            <X size={13} />
                          </button>
                        </div>
                        <div
                          className="sim-trackpad-area"
                          onMouseMove={(e) => {
                            const rect = e.currentTarget.getBoundingClientRect();
                            setCursorCoords({
                              x: Math.round(((e.clientX - rect.left) / rect.width) * 100),
                              y: Math.round(((e.clientY - rect.top) / rect.height) * 100),
                            });
                          }}
                        >
                          <span>滑动区域控制光标</span>
                          <span className="mono">X:{cursorCoords.x}% Y:{cursorCoords.y}%</span>
                        </div>
                        <div className="sim-pill-group" style={{ justifyContent: "space-between" }}>
                          <span className="sim-pill">Esc</span>
                          <span className="sim-pill">Cmd+C</span>
                          <span className="sim-pill">Win</span>
                          <span className="sim-pill">TaskMgr</span>
                        </div>
                      </div>
                    )}
                  </div>
                )}
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
