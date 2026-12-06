import { useState } from "react";
import {
  ArrowRight,
  Check,
  ChevronRight,
  ClipboardList,
  Copy,
  Download,
  EyeOff,
  Folder,
  FolderUp,
  KeyRound,
  Laptop,
  Monitor,
  Network,
  Pin,
  PinOff,
  Play,
  QrCode,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { COPY, type Lang } from "../i18n";
import { primaryDownloadLabel, type PlatformKind } from "./Navbar";
import {
  RemoteDesktopCanvas,
  type DemoHostId,
  type DemoResolution,
  type DemoScale,
} from "./RemoteDesktopCanvas";

interface HeroDesktopDemoProps {
  lang: Lang;
  detectedOs: PlatformKind;
  downloadHref: string;
}

type DesktopViewMode = "console" | "remote";
type DrawerTab = null | "files" | "clipboard" | "ports" | "workspace";

interface HostProfile {
  id: DemoHostId;
  hostname: string;
  os: "Windows" | "macOS";
  rttMs: number;
  resolution: DemoResolution;
  wallpaper: string;
}

const HOSTS: Record<DemoHostId, HostProfile> = {
  win5090: {
    id: "win5090",
    hostname: "RTX-5090 Workstation",
    os: "Windows",
    rttMs: 1,
    resolution: "2560×1600",
    wallpaper: "/wallpapers/win-studio.jpg",
  },
  macm4: {
    id: "macm4",
    hostname: "MacBook Pro M4",
    os: "macOS",
    rttMs: 4,
    resolution: "2560×1600",
    wallpaper: "/wallpapers/mac-alpine.jpg",
  },
};

export function HeroDesktopDemo({ lang, detectedOs, downloadHref }: HeroDesktopDemoProps) {
  const c = COPY[lang].hero;

  const [hostId, setHostId] = useState<DemoHostId>("win5090");
  const [viewMode, setViewMode] = useState<DesktopViewMode>("console");
  const [drawer, setDrawer] = useState<DrawerTab>(null);

  const [topbarPinned, setTopbarPinned] = useState(true);
  const [ccOpen, setCcOpen] = useState(false);
  const [chroma444, setChroma444] = useState(true);
  const [privacyScreen, setPrivacyScreen] = useState(false);
  const [fps, setFps] = useState<60 | 120>(120);
  const [resolution, setResolution] = useState<DemoResolution>("2560×1600");
  const [scalePct, setScalePct] = useState<DemoScale>(125);
  const [startMenuOpen, setStartMenuOpen] = useState(false);
  const [taskMgrOpen, setTaskMgrOpen] = useState(false);

  const [fileFolder, setFileFolder] = useState<"desktop" | "workspace">("workspace");
  const [transferredFile, setTransferredFile] = useState<{ name: string; size: string } | null>(null);
  const [clipCopiedIdx, setClipCopiedIdx] = useState<number | null>(null);
  const [syncClip, setSyncClip] = useState(true);

  const activeHost = HOSTS[hostId];
  const hostOsDetail = hostId === "win5090" ? c.hostWinOs : c.hostMacOs;
  const hostLinkLabel = hostId === "win5090" ? c.hostWinLink : c.hostMacLink;

  function selectHost(id: DemoHostId) {
    setHostId(id);
    setResolution(HOSTS[id].resolution);
    setStartMenuOpen(false);
    setTaskMgrOpen(false);
  }

  function enterRemoteSession(targetHost?: DemoHostId) {
    if (targetHost) selectHost(targetHost);
    setDrawer(null);
    setViewMode("remote");
    setCcOpen(false);
  }

  return (
    <section id="top" className="hero-section">
      <div className="site-container">
        <div className="hero-editorial">
          <h1 className="hero-title">{c.title}</h1>
          <p className="hero-sub">{c.sub}</p>

          <div className="hero-cta-row">
            <a className="btn-primary-ink" href={downloadHref}>
              <Download size={14} />
              <span>{primaryDownloadLabel(detectedOs, lang)}</span>
            </a>
            <button
              type="button"
              className="btn-secondary-flat"
              onClick={() => enterRemoteSession("win5090")}
            >
              <Play size={13} />
              <span>{c.ctaDemo}</span>
            </button>
          </div>

          <div className="hero-spec-line mono">
            <span>{c.specs[0]}</span>
            <span className="spec-sep" aria-hidden="true">/</span>
            <span>{c.specs[1]}</span>
            <span className="spec-sep" aria-hidden="true">/</span>
            <span>{c.specs[2]}</span>
            <span className="spec-sep" aria-hidden="true">/</span>
            <span>{c.specs[3]}</span>
          </div>
        </div>

        <div id="demo" className="stage-16x10-wrap">
          <div className="stage-controls-bar">
            <div className="stage-host-tabs" role="tablist" aria-label="Host selector">
              {(["win5090", "macm4"] as const).map((id) => {
                const h = HOSTS[id];
                const active = hostId === id;
                return (
                  <button
                    key={id}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    className={`stage-host-tab ${active ? "active" : ""}`}
                    onClick={() => selectHost(id)}
                  >
                    <span className="status-dot-green" />
                    <span>{h.hostname}</span>
                    <span className="mono stage-tab-rtt">{h.rttMs}ms</span>
                  </button>
                );
              })}
            </div>

            <div className="stage-mode-switch" role="tablist" aria-label="Demo view mode">
              <button
                type="button"
                className={`stage-mode-btn ${viewMode === "console" ? "active" : ""}`}
                onClick={() => setViewMode("console")}
              >
                {c.tabConsole}
              </button>
              <button
                type="button"
                className={`stage-mode-btn ${viewMode === "remote" ? "active" : ""}`}
                onClick={() => enterRemoteSession()}
              >
                {c.tabRemote}
              </button>
            </div>
          </div>

          <div className="desktop-frame-16x10">
            {viewMode === "console" ? (
              <div className="app-console-shell">
                <div className="app-titlebar">
                  <div className="window-dots" aria-hidden="true">
                    <span style={{ background: "#ff5f57" }} />
                    <span style={{ background: "#febc2e" }} />
                    <span style={{ background: "#28c840" }} />
                  </div>
                  <div className="app-titlebar-label">{c.windowTitle}</div>
                  <span className="app-titlebar-status mono">{c.windowMeta}</span>
                </div>

                <div className="app-console-grid">
                  <aside className="console-sidebar">
                    <div>
                      <div className="sidebar-section-label">{c.myDevices}</div>
                      <div className="sidebar-list">
                        {(["win5090", "macm4"] as const).map((id) => {
                          const h = HOSTS[id];
                          const active = hostId === id;
                          return (
                            <button
                              key={id}
                              type="button"
                              className={`sidebar-row ${active ? "active" : ""}`}
                              onClick={() => selectHost(id)}
                            >
                              <span className="status-dot-green" />
                              <span className={`os-badge ${h.os === "macOS" ? "mac" : "win"}`}>
                                {h.os === "macOS" ? <Laptop size={10} /> : <Monitor size={10} />}
                              </span>
                              <span className="sidebar-row-name">{h.hostname}</span>
                              <span className="mono sidebar-row-rtt">{h.rttMs}ms</span>
                            </button>
                          );
                        })}
                      </div>
                    </div>

                    <div>
                      <div className="sidebar-section-label">{c.allTools}</div>
                      <div className="sidebar-list">
                        {(
                          [
                            ["files", c.toolFiles, FolderUp],
                            ["clipboard", c.toolClipboard, ClipboardList],
                            ["ports", c.toolPorts, Network],
                            ["workspace", c.toolWorkspace, KeyRound],
                          ] as const
                        ).map(([key, label, Icon]) => (
                          <button
                            key={key}
                            type="button"
                            className={`sidebar-row ${drawer === key ? "active" : ""}`}
                            onClick={() => setDrawer((d) => (d === key ? null : key))}
                          >
                            <Icon size={13} color="var(--text-2)" />
                            <span className="sidebar-row-name">{label}</span>
                          </button>
                        ))}
                      </div>
                    </div>

                    <div className="sidebar-footer">
                      <span className="status-dot-green" />
                      <span>{c.sidebarFooter}</span>
                    </div>
                  </aside>

                  <div className="console-main">
                    <div className="console-host-head">
                      <div>
                        <div className="console-host-title-row">
                          <strong>{activeHost.hostname}</strong>
                          <span className="online-pill">
                            <span className="status-dot-green" />
                            <span>{hostLinkLabel} {activeHost.rttMs}ms</span>
                          </span>
                        </div>
                        <div className="mono console-host-sub">
                          {hostOsDetail} · {resolution} · {fps}Hz
                        </div>
                      </div>
                    </div>

                    <button
                      type="button"
                      className="console-preview-card"
                      onClick={() => enterRemoteSession()}
                      aria-label={`${c.enterDesktop} ${activeHost.hostname}`}
                    >
                      <div className="console-preview-visual">
                        <img
                          src={activeHost.wallpaper}
                          alt={activeHost.hostname}
                          className="console-preview-img"
                          draggable={false}
                        />
                        <div className="console-preview-vignette" />
                      </div>
                      <span className="console-preview-enter">
                        <span>{c.enterDesktop}</span>
                        <ArrowRight size={17} />
                      </span>
                    </button>

                    <div className="console-tool-strip">
                      <button type="button" className="tool-strip-btn" onClick={() => setDrawer("files")}>
                        <FolderUp size={13} />
                        <span>{c.toolFiles}</span>
                      </button>
                      <button type="button" className="tool-strip-btn" onClick={() => setDrawer("clipboard")}>
                        <ClipboardList size={13} />
                        <span>{c.toolClipboard}</span>
                      </button>
                      <button
                        type="button"
                        className="tool-strip-btn"
                        onClick={() => {
                          setPrivacyScreen(true);
                          enterRemoteSession();
                        }}
                      >
                        <EyeOff size={13} />
                        <span>{c.toolPrivacy}</span>
                      </button>
                      <button
                        type="button"
                        className="tool-strip-btn"
                        onClick={() => {
                          enterRemoteSession();
                          setCcOpen(true);
                        }}
                      >
                        <SlidersHorizontal size={13} />
                        <span>{c.toolControlCenter}</span>
                      </button>
                    </div>

                    {drawer && (
                      <div className="console-drawer">
                        <div className="console-drawer-head">
                          <strong>
                            {drawer === "files"
                              ? `${c.drawerFilesTitle} · ${activeHost.hostname}`
                              : drawer === "clipboard"
                                ? c.drawerClipboardTitle
                                : drawer === "ports"
                                  ? c.drawerPortsTitle
                                  : c.drawerWorkspaceTitle}
                          </strong>
                          <button
                            type="button"
                            className="drawer-close-btn"
                            onClick={() => setDrawer(null)}
                            aria-label="Close"
                          >
                            <X size={14} />
                          </button>
                        </div>

                        {drawer === "files" && (
                          <div className="drawer-body">
                            <div className="drawer-seg-row">
                              <button
                                type="button"
                                className={`drawer-seg ${fileFolder === "workspace" ? "active" : ""}`}
                                onClick={() => setFileFolder("workspace")}
                              >
                                D:\workspace
                              </button>
                              <button
                                type="button"
                                className={`drawer-seg ${fileFolder === "desktop" ? "active" : ""}`}
                                onClick={() => setFileFolder("desktop")}
                              >
                                Desktop
                              </button>
                            </div>
                            <div className="drawer-list">
                              {(fileFolder === "workspace"
                                ? [
                                    { name: "train_hevc_eval.py", size: "18.4 KB" },
                                    { name: "benchmark_444.csv", size: "2.1 MB" },
                                    { name: "checkpoint_epoch40.safetensors", size: "412 MB" },
                                  ]
                                : [
                                    { name: "FastDesk_0.1.0_arm64.dmg", size: "22.0 MB" },
                                    { name: "paper_figures/", size: c.folderBadge },
                                  ]
                              ).map((f) => (
                                <div key={f.name} className="drawer-item-row">
                                  <div className="drawer-item-left">
                                    <Folder size={13} color="var(--text-2)" />
                                    <span className="mono">{f.name}</span>
                                  </div>
                                  <button
                                    type="button"
                                    className="drawer-action-chip"
                                    onClick={() => setTransferredFile(f)}
                                  >
                                    {c.downloadBtnPrefix} ({f.size})
                                  </button>
                                </div>
                              ))}
                            </div>
                            {transferredFile && (
                              <div className="drawer-feedback">
                                {c.transferNote(transferredFile.name, transferredFile.size)}
                              </div>
                            )}
                          </div>
                        )}

                        {drawer === "clipboard" && (
                          <div className="drawer-body">
                            <label className="drawer-toggle-row">
                              <span>{c.clipboardSyncLabel}</span>
                              <input
                                type="checkbox"
                                checked={syncClip}
                                onChange={(e) => setSyncClip(e.target.checked)}
                              />
                            </label>
                            <div className="drawer-list">
                              {[
                                "cargo test --workspace --release",
                                "nvidia-smi --query-gpu=utilization.enc --format=csv",
                                "fastdesk://pair?room=8f2a9c4d10e3b771",
                              ].map((txt, idx) => (
                                <div key={txt} className="drawer-item-row">
                                  <span className="mono drawer-clip-text">{txt}</span>
                                  <button
                                    type="button"
                                    className="drawer-action-chip"
                                    onClick={() => setClipCopiedIdx(idx)}
                                  >
                                    {clipCopiedIdx === idx ? (
                                      <>
                                        <Check size={11} />
                                        <span>{c.copied}</span>
                                      </>
                                    ) : (
                                      <>
                                        <Copy size={11} />
                                        <span>{c.copy}</span>
                                      </>
                                    )}
                                  </button>
                                </div>
                              ))}
                            </div>
                          </div>
                        )}

                        {drawer === "ports" && (
                          <div className="drawer-body">
                            <div className="drawer-list">
                              {[
                                { label: "Jupyter Lab", local: "127.0.0.1:8888", remote: "localhost:8888" },
                                { label: "TensorBoard", local: "127.0.0.1:6006", remote: "localhost:6006" },
                              ].map((p) => (
                                <div key={p.label} className="drawer-item-row">
                                  <div>
                                    <div style={{ fontWeight: 550, fontSize: 12.5 }}>{p.label}</div>
                                    <div className="mono" style={{ fontSize: 11, color: "var(--text-3)" }}>
                                      {p.remote} → {p.local}
                                    </div>
                                  </div>
                                  <span className="online-pill">{c.portForwarded}</span>
                                </div>
                              ))}
                            </div>
                          </div>
                        )}

                        {drawer === "workspace" && (
                          <div className="drawer-body">
                            <p className="drawer-note">{c.workspaceDesc}</p>
                            <div className="drawer-qr-box">
                              <QrCode size={42} color="var(--text-1)" strokeWidth={1.5} />
                              <div>
                                <div className="mono" style={{ fontSize: 11.5, fontWeight: 600 }}>
                                  Room #fd-8f2a9c4d…e3b771
                                </div>
                                <div style={{ fontSize: 11.5, color: "var(--text-2)", marginTop: 2 }}>
                                  {c.roomVerified}
                                </div>
                              </div>
                            </div>
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                </div>
              </div>
            ) : (
              <div className="remote-session-shell">
                <div className={`remote-topbar-zone ${topbarPinned || ccOpen ? "pinned" : ""}`}>
                  <div className="remote-floating-topbar">
                    <div className="remote-tab-chip">
                      <span className="status-dot-green" />
                      <span>{activeHost.hostname}</span>
                      <ChevronRight size={12} color="var(--text-3)" />
                      <span className="mono" style={{ color: "var(--text-2)" }}>
                        {fps} fps · {activeHost.rttMs} ms · {chroma444 ? "4:4:4" : "4:2:0"}
                      </span>
                    </div>

                    <div className="remote-bar-actions">
                      <button
                        type="button"
                        className={`remote-bar-btn ${privacyScreen ? "active" : ""}`}
                        onClick={() => setPrivacyScreen((v) => !v)}
                      >
                        <EyeOff size={12} />
                        <span>{c.privacyBtn}</span>
                      </button>
                      <button
                        type="button"
                        className={`remote-bar-btn ${ccOpen ? "active" : ""}`}
                        onClick={() => setCcOpen((o) => !o)}
                      >
                        <SlidersHorizontal size={12} />
                        <span>{c.controlCenterBtn}</span>
                      </button>
                      <button
                        type="button"
                        className="remote-bar-icon-btn"
                        onClick={() => setTopbarPinned((p) => !p)}
                        title={topbarPinned ? c.unpinTopbar : c.pinTopbar}
                      >
                        {topbarPinned ? <Pin size={12} /> : <PinOff size={12} />}
                      </button>
                      <button
                        type="button"
                        className="remote-bar-exit"
                        onClick={() => {
                          setCcOpen(false);
                          setViewMode("console");
                        }}
                      >
                        {c.exitRemote}
                      </button>
                    </div>
                  </div>
                </div>

                <RemoteDesktopCanvas
                  lang={lang}
                  hostId={hostId}
                  chroma444={chroma444}
                  privacyScreen={privacyScreen}
                  scalePct={scalePct}
                  resolution={resolution}
                  fps={fps}
                  startMenuOpen={startMenuOpen}
                  taskMgrOpen={taskMgrOpen}
                  onToggleStartMenu={() => setStartMenuOpen((s) => !s)}
                  onToggleTaskMgr={() => setTaskMgrOpen((t) => !t)}
                  onDisablePrivacy={() => setPrivacyScreen(false)}
                  interactive
                />

                {ccOpen && (
                  <div className="remote-cc-popover">
                    <div className="remote-cc-head">
                      <strong>{c.ccTitle}</strong>
                      <button
                        type="button"
                        className="drawer-close-btn"
                        onClick={() => setCcOpen(false)}
                        aria-label="Close"
                      >
                        <X size={13} />
                      </button>
                    </div>

                    <div className="cc-row">
                      <span className="cc-label">{c.ccResolution}</span>
                      <div className="cc-segs">
                        {(["1920×1200", "2560×1600", "3840×2160"] as const).map((r) => (
                          <button
                            key={r}
                            type="button"
                            className={`cc-seg ${resolution === r ? "active" : ""}`}
                            onClick={() => setResolution(r)}
                          >
                            {r}
                          </button>
                        ))}
                      </div>
                    </div>

                    <div className="cc-row">
                      <span className="cc-label">{c.ccScale}</span>
                      <div className="cc-segs">
                        {([100, 125, 150] as const).map((s) => (
                          <button
                            key={s}
                            type="button"
                            className={`cc-seg ${scalePct === s ? "active" : ""}`}
                            onClick={() => setScalePct(s)}
                          >
                            {s}%
                          </button>
                        ))}
                      </div>
                    </div>

                    <div className="cc-row">
                      <span className="cc-label">{c.ccRateChroma}</span>
                      <div className="cc-segs">
                        <button
                          type="button"
                          className={`cc-seg ${fps === 120 ? "active" : ""}`}
                          onClick={() => setFps(120)}
                        >
                          120Hz
                        </button>
                        <button
                          type="button"
                          className={`cc-seg ${fps === 60 ? "active" : ""}`}
                          onClick={() => setFps(60)}
                        >
                          60Hz
                        </button>
                        <button
                          type="button"
                          className={`cc-seg ${chroma444 ? "active" : ""}`}
                          onClick={() => setChroma444(true)}
                        >
                          {c.ccChroma444}
                        </button>
                        <button
                          type="button"
                          className={`cc-seg ${!chroma444 ? "active" : ""}`}
                          onClick={() => setChroma444(false)}
                        >
                          {c.ccChroma420}
                        </button>
                      </div>
                    </div>

                    <div className="cc-toggles">
                      <button
                        type="button"
                        className={`cc-toggle-pill ${privacyScreen ? "active" : ""}`}
                        onClick={() => setPrivacyScreen((v) => !v)}
                      >
                        <EyeOff size={12} />
                        <span>{privacyScreen ? c.ccPrivacyOn : c.ccPrivacyOff}</span>
                      </button>
                      <button
                        type="button"
                        className={`cc-toggle-pill ${taskMgrOpen ? "active" : ""}`}
                        onClick={() => setTaskMgrOpen((v) => !v)}
                      >
                        <span>{hostId === "win5090" ? c.ccOpenTaskMgr : c.ccOpenActivityMon}</span>
                      </button>
                    </div>
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}
