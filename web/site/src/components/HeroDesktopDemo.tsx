import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  AppWindow,
  ArrowRight,
  Check,
  ChevronDown,
  ChevronRight,
  ClipboardList,
  Copy,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  Folder,
  FolderUp,
  Image,
  KeyRound,
  Laptop,
  Maximize2,
  Minimize2,
  Monitor,
  Network,
  Pin,
  PinOff,
  Play,
  QrCode,
  Shield,
  SlidersHorizontal,
  Volume2,
  VolumeX,
  Wrench,
  X,
} from "lucide-react";
import { COPY, type Lang } from "../i18n";
import { SPRING_PANEL, SPRING_PILL, TWEEN_SMOOTH } from "../lib/motion";
import { useSimulatedTelemetry } from "../hooks/useSimulatedTelemetry";
import { FastDeskMark, primaryDownloadLabel, type PlatformKind } from "./Navbar";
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

type SessionPhase = "console" | "connecting" | "entering" | "connected";
type DrawerTab = null | "files" | "clipboard" | "ports" | "workspace";
type ControlSubmenu = null | "screen" | "quality" | "window" | "security" | "tools";
type BitrateCap = "auto" | "120" | "80" | "40";
type DemoDisplayMode = "super" | "physical";
type DemoCodecKind = "hevc" | "h264" | "av1";

interface HostProfile {
  id: DemoHostId;
  hostname: string;
  os: "Windows" | "macOS";
  rttMs: number;
  resolution: DemoResolution;
  wallpaper: string;
}

const HOSTS: Record<DemoHostId, HostProfile> = {
  win_pc: {
    id: "win_pc",
    hostname: "Studio Workstation",
    os: "Windows",
    rttMs: 1,
    resolution: "2560×1600",
    wallpaper: "/wallpapers/win-studio.jpg",
  },
  macm4: {
    id: "macm4",
    hostname: "Mac Studio",
    os: "macOS",
    rttMs: 4,
    resolution: "2560×1600",
    wallpaper: "/wallpapers/mac-alpine.jpg",
  },
};

function SignalBarsIcon() {
  return (
    <svg width="13" height="11" viewBox="0 0 13 11" fill="none" aria-hidden="true">
      <rect x="0.5" y="7" width="2.2" height="3.5" rx="0.6" fill="#22c55e" />
      <rect x="3.8" y="5" width="2.2" height="5.5" rx="0.6" fill="#22c55e" />
      <rect x="7.1" y="3" width="2.2" height="7.5" rx="0.6" fill="#22c55e" />
      <rect x="10.4" y="1" width="2.2" height="9.5" rx="0.6" fill="#22c55e" />
    </svg>
  );
}

export function HeroDesktopDemo({ lang, detectedOs, downloadHref }: HeroDesktopDemoProps) {
  const c = COPY[lang].hero;

  const [hostId, setHostId] = useState<DemoHostId>("win_pc");
  const [phase, setPhase] = useState<SessionPhase>("console");
  const [connectStage, setConnectStage] = useState<0 | 1 | 2>(0);
  const [sessionKey, setSessionKey] = useState(0);
  const [drawer, setDrawer] = useState<DrawerTab>(null);

  const [isFullscreen, setIsFullscreen] = useState(false);
  const [fsAutoHide, setFsAutoHide] = useState(true);
  const [fsTopHovered, setFsTopHovered] = useState(false);

  const [ccOpen, setCcOpen] = useState(false);
  const [ccSubmenu, setCcSubmenu] = useState<ControlSubmenu>(null);
  const [ccSubTop, setCcSubTop] = useState(0);

  const [chroma444, setChroma444] = useState(true);
  const [codecKind, setCodecKind] = useState<DemoCodecKind>("hevc");
  const [fecOn, setFecOn] = useState(true);
  const [vfrOn, setVfrOn] = useState(false);
  const [proCodecOpen, setProCodecOpen] = useState(false);
  const [displayMode, setDisplayMode] = useState<DemoDisplayMode>("super");
  const [activeDisplayIdx, setActiveDisplayIdx] = useState<0 | 1>(0);
  const [secondaryDisplayOn, setSecondaryDisplayOn] = useState(true);
  const [privacyScreen, setPrivacyScreen] = useState(false);
  const [fps, setFps] = useState<60 | 120>(120);
  const [bitrateCap, setBitrateCap] = useState<BitrateCap>("auto");
  const [resolution, setResolution] = useState<DemoResolution>("2560×1600");
  const [scalePct, setScalePct] = useState<DemoScale>(150);
  const [showHud, setShowHud] = useState(true);
  const [audioMuted, setAudioMuted] = useState(false);
  const [readOnly, setReadOnly] = useState(false);

  const [startMenuOpen, setStartMenuOpen] = useState(false);
  const [taskMgrOpen, setTaskMgrOpen] = useState(false);
  const [reconfiguring, setReconfiguring] = useState(false);
  const [topbarNotice, setTopbarNotice] = useState<string | null>(null);
  const [activityStamp, setActivityStamp] = useState(0);
  const [resetPosKey, setResetPosKey] = useState(0);

  const [fileFolder, setFileFolder] = useState<"desktop" | "workspace">("workspace");
  const [transferredFile, setTransferredFile] = useState<{ name: string; size: string } | null>(null);
  const [clipCopiedIdx, setClipCopiedIdx] = useState<number | null>(null);
  const [syncClip, setSyncClip] = useState(true);

  const timersRef = useRef<number[]>([]);
  const noticeTimerRef = useRef<number | null>(null);
  const reconfigTimerRef = useRef<number | null>(null);
  const subIntentRef = useRef<number | null>(null);
  const ccMenuRef = useRef<HTMLDivElement | null>(null);

  function clearTimers() {
    timersRef.current.forEach((id) => window.clearTimeout(id));
    timersRef.current = [];
  }

  useEffect(() => {
    return () => {
      clearTimers();
      if (noticeTimerRef.current) window.clearTimeout(noticeTimerRef.current);
      if (reconfigTimerRef.current) window.clearTimeout(reconfigTimerRef.current);
      if (subIntentRef.current) window.clearTimeout(subIntentRef.current);
    };
  }, []);

  const isStreamActive = phase === "entering" || phase === "connected";

  const telemetry = useSimulatedTelemetry({
    active: isStreamActive,
    hostId,
    fps,
    resolution,
    chroma444,
    codecKind,
    reconfiguring,
    sessionKey,
    activityStamp,
  });

  const activeHost = HOSTS[hostId];
  const hostOsDetail = hostId === "win_pc" ? c.hostWinOs : c.hostMacOs;
  const hostLinkLabel = hostId === "win_pc" ? c.hostWinLink : c.hostMacLink;

  function bumpActivity() {
    setActivityStamp(Date.now());
  }

  function flashNotice(text: string, durationMs = 1500) {
    if (noticeTimerRef.current) window.clearTimeout(noticeTimerRef.current);
    setTopbarNotice(text);
    noticeTimerRef.current = window.setTimeout(() => {
      setTopbarNotice(null);
    }, durationMs);
  }

  function triggerReconfigure(noticeText?: string) {
    bumpActivity();
    if (reconfigTimerRef.current) window.clearTimeout(reconfigTimerRef.current);
    setReconfiguring(true);
    flashNotice(noticeText || c.reconfiguringFlash, 1100);
    reconfigTimerRef.current = window.setTimeout(() => {
      setReconfiguring(false);
    }, 380);
  }

  function selectHost(id: DemoHostId) {
    if (isStreamActive || phase === "connecting") {
      if (id !== hostId) {
        startConnect(id, true);
      }
      return;
    }
    setHostId(id);
    setResolution(HOSTS[id].resolution);
    setStartMenuOpen(false);
    setTaskMgrOpen(false);
  }

  function startConnect(targetHost?: DemoHostId, quickSwitch = false) {
    clearTimers();
    const resolvedHost = targetHost ?? hostId;
    const hostInfo = HOSTS[resolvedHost];
    if (resolvedHost !== hostId) {
      setHostId(resolvedHost);
      setResolution(hostInfo.resolution);
    }
    setStartMenuOpen(false);
    setTaskMgrOpen(false);
    setDrawer(null);
    setCcOpen(false);
    setCcSubmenu(null);
    setReadOnly(false);
    setPhase("connecting");
    setConnectStage(0);

    const t1 = quickSwitch ? 180 : 240;
    const t2 = quickSwitch ? 360 : 520;
    const tEnter = quickSwitch ? 560 : 820;
    const tReady = quickSwitch ? 1020 : 1320;

    timersRef.current.push(
      window.setTimeout(() => setConnectStage(1), t1),
      window.setTimeout(() => setConnectStage(2), t2),
      window.setTimeout(() => {
        setSessionKey((k) => k + 1);
        setPhase("entering");
        const linkLbl = resolvedHost === "win_pc" ? c.hostWinLink : c.hostMacLink;
        const rttStr = resolvedHost === "win_pc" ? "1.2" : "3.8";
        flashNotice(
          c.connectedFlash(linkLbl, rttStr, chroma444 ? "4:4:4 10-bit" : "4:2:0"),
          1800,
        );
      }, tEnter),
      window.setTimeout(() => {
        setPhase("connected");
      }, tReady),
    );
  }

  function cancelConnect() {
    clearTimers();
    setPhase("console");
    setTopbarNotice(null);
  }

  function disconnectSession() {
    clearTimers();
    setCcOpen(false);
    setCcSubmenu(null);
    setIsFullscreen(false);
    setReconfiguring(false);
    setTopbarNotice(null);
    setStartMenuOpen(false);
    setTaskMgrOpen(false);
    setPhase("console");
  }

  function toggleControlCenter(forceOpen?: boolean, initialSub?: ControlSubmenu) {
    const next = forceOpen ?? !ccOpen;
    setCcOpen(next);
    if (!next) {
      setCcSubmenu(null);
    } else if (initialSub) {
      setCcSubmenu(initialSub);
      setCcSubTop(0);
    } else {
      setCcSubmenu(null);
      setCcSubTop(0);
    }
  }

  function openSubmenuAt(cat: Exclude<ControlSubmenu, null>, el: HTMLElement, immediate = false) {
    const rawTop = el.offsetTop - 4;
    const clampedTop = Math.max(0, Math.min(165, rawTop));
    if (subIntentRef.current) window.clearTimeout(subIntentRef.current);
    if (immediate) {
      setCcSubTop(clampedTop);
      setCcSubmenu(cat);
      return;
    }
    subIntentRef.current = window.setTimeout(() => {
      setCcSubTop(clampedTop);
      setCcSubmenu(cat);
    }, 95);
  }

  function clearSubIntent() {
    if (subIntentRef.current) window.clearTimeout(subIntentRef.current);
  }

  function switchDisplayMode(nextMode: DemoDisplayMode) {
    if (nextMode === displayMode) return;
    setDisplayMode(nextMode);
    if (nextMode === "super") {
      setActiveDisplayIdx(0);
      setScalePct(150);
      setPrivacyScreen(false);
      triggerReconfigure(`${c.displayVirtual} · 2560×1600 · 120Hz`);
    } else {
      setScalePct(125);
      triggerReconfigure(`${c.displayPhysical} · ${activeDisplayIdx === 0 ? "2560×1600" : "1920×1080"} · 120Hz`);
    }
  }

  const fullscreenBarVisible = !fsAutoHide || fsTopHovered || ccOpen;
  const linkShortBadge = lang === "zh" ? (hostId === "win_pc" ? "局域网" : "校园网") : hostId === "win_pc" ? "LAN" : "Campus";

  function renderTopbarShell(isCapsule: boolean) {
    return (
      <div className={isCapsule ? "remote-floating-topbar" : "remote-window-topbar"}>
        <div className="remote-bar-left">
          {!isCapsule && (
            <div className="window-dots interactive">
              <button
                type="button"
                className="win-dot-btn red"
                title={c.exitRemote}
                onClick={disconnectSession}
                aria-label={c.exitRemote}
              />
              <span className="win-dot-static yellow" />
              <button
                type="button"
                className="win-dot-btn green"
                title={c.enterFs}
                onClick={() => {
                  setCcOpen(false);
                  setIsFullscreen(true);
                }}
                aria-label={c.enterFs}
              />
            </div>
          )}

          <span className="topbar-host">{activeHost.hostname}</span>
          <span className="topbar-core-badge mono">Core</span>
          <div className="topbar-vdiv" />

          <button
            type="button"
            className={`topbar-display-pill ${ccOpen && ccSubmenu === "screen" ? "active" : ""}`}
            onClick={() =>
              ccOpen && ccSubmenu === "screen"
                ? toggleControlCenter(false)
                : toggleControlCenter(true, "screen")
            }
          >
            <Monitor size={11.5} />
            <span className="mono">
              {displayMode === "super" ? c.displayVirtual : c.displayPhysical} · {resolution} · {scalePct}%
            </span>
          </button>

          {displayMode === "physical" && secondaryDisplayOn && !isCapsule && (
            <div className="topbar-mon-tabs" role="tablist" aria-label={c.ccDisplaysTitle}>
              {([0, 1] as const).map((idx) => (
                <button
                  key={idx}
                  type="button"
                  role="tab"
                  aria-selected={activeDisplayIdx === idx}
                  className={`topbar-mon-tab ${activeDisplayIdx === idx ? "active" : ""}`}
                  onClick={() => {
                    if (activeDisplayIdx !== idx) {
                      setActiveDisplayIdx(idx);
                      triggerReconfigure(`${c.displayTabPrefix}${idx + 1} · 120Hz`);
                    }
                  }}
                >
                  {c.displayTabPrefix}{idx + 1}
                </button>
              ))}
              <button
                type="button"
                className="topbar-mon-popout"
                title={c.popoutMonitor}
                onClick={() => flashNotice(c.popoutFlash, 1700)}
                aria-label={c.popoutMonitor}
              >
                <ExternalLink size={10.5} />
              </button>
            </div>
          )}

          {readOnly && (
            <button
              type="button"
              className="topbar-readonly-pill"
              onClick={() => {
                setReadOnly(false);
                flashNotice(c.readOnlyLabel);
              }}
            >
              {c.readOnlyBadge}
            </button>
          )}
        </div>

        <div className="remote-bar-mid">
          <AnimatePresence mode="wait" initial={false}>
            {topbarNotice || reconfiguring ? (
              <motion.span
                key={reconfiguring ? "reconfig" : topbarNotice ?? "notice"}
                className="topbar-notice-flash"
                initial={{ opacity: 0, y: -4, scale: 0.96 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{ opacity: 0, y: 3, scale: 0.96 }}
                transition={{ duration: 0.16, ease: TWEEN_SMOOTH.ease }}
              >
                {reconfiguring ? c.reconfiguringFlash : topbarNotice}
              </motion.span>
            ) : (
              <motion.div
                key="status"
                className="topbar-status-mid"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                transition={{ duration: 0.15 }}
              >
                <SignalBarsIcon />
                <span>{linkShortBadge}</span>
                <span className="mono">{telemetry?.clockText ?? "00:00:00"}</span>
              </motion.div>
            )}
          </AnimatePresence>
        </div>

        <div className="remote-bar-actions">
          <button
            type="button"
            className={`topbar-icon-btn ${displayMode === "super" || privacyScreen ? "active" : ""}`}
            title={displayMode === "super" ? c.privacySuperBuiltIn : c.privacyBtn}
            onClick={() => {
              if (displayMode === "super") {
                flashNotice(c.privacySuperBuiltIn, 1600);
                return;
              }
              const next = !privacyScreen;
              setPrivacyScreen(next);
              flashNotice(next ? c.ccPrivacyOn : c.ccPrivacyOff);
            }}
          >
            {displayMode === "physical" && privacyScreen ? <EyeOff size={13} /> : <Shield size={13} />}
          </button>

          <button
            type="button"
            className={`topbar-icon-btn ${audioMuted ? "active" : ""}`}
            title={audioMuted ? c.unmuteAudio : c.muteAudio}
            onClick={() => {
              const next = !audioMuted;
              setAudioMuted(next);
              flashNotice(next ? c.muteAudio : c.unmuteAudio);
            }}
          >
            {audioMuted ? <VolumeX size={13} /> : <Volume2 size={13} />}
          </button>

          <button
            type="button"
            className="topbar-icon-btn"
            title={isFullscreen ? c.exitFs : c.enterFs}
            onClick={() => {
              setCcOpen(false);
              setFsTopHovered(false);
              setIsFullscreen((v) => !v);
            }}
          >
            {isFullscreen ? <Minimize2 size={13} /> : <Maximize2 size={13} />}
          </button>

          <button
            type="button"
            className={`topbar-cc-btn ${ccOpen ? "open" : ""}`}
            onClick={() => toggleControlCenter()}
          >
            <SlidersHorizontal size={12} />
            <span>{c.controlCenterBtn}</span>
          </button>

          {isCapsule && (
            <button
              type="button"
              className="topbar-icon-btn"
              title={c.exitRemote}
              onClick={disconnectSession}
              aria-label={c.exitRemote}
            >
              <X size={13} />
            </button>
          )}
        </div>
      </div>
    );
  }

  return (
    <section id="top" className="hero-section">
      <div className="site-container">
        <div className="hero-editorial">
          <div className="hero-eyebrow">{c.heroEyebrow}</div>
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
              onClick={() => {
                if (isStreamActive) {
                  toggleControlCenter(true, "quality");
                } else {
                  startConnect("win_pc");
                }
              }}
            >
              <Play size={13} />
              <span>{c.ctaDemo}</span>
            </button>
          </div>
        </div>

        <div id="demo" className="stage-16x10-wrap">
          <div className="hero-stage-plinth">
            <div className="desktop-frame-16x10">
            <AnimatePresence mode="wait" initial={false}>
            {!isStreamActive ? (
              <motion.div
                key="console-shell"
                className="app-console-shell"
                initial={{ opacity: 0, scale: 0.992 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.992 }}
                transition={{ duration: 0.2, ease: TWEEN_SMOOTH.ease }}
              >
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
                    <div className="sidebar-brand-head">
                      <FastDeskMark size={18} />
                      <span className="sidebar-brand-name">FastDesk</span>
                      <span className="sidebar-brand-ver mono">0.3.11</span>
                    </div>

                    <div>
                      <div className="sidebar-section-label">{c.myDevices}</div>
                      <div className="sidebar-list">
                        {(["win_pc", "macm4"] as const).map((id) => {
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
                      className={`console-preview-card ${phase === "connecting" ? "is-connecting" : ""}`}
                      onClick={() => startConnect()}
                      aria-label={`${c.enterDesktop} ${activeHost.hostname}`}
                    >
                      <div className="console-preview-visual">
                        <div className="console-preview-scaled">
                          <RemoteDesktopCanvas
                            lang={lang}
                            hostId={hostId}
                            chroma444={chroma444}
                            privacyScreen={false}
                            scalePct={100}
                            resolution={resolution}
                            fps={fps}
                            startMenuOpen={false}
                            taskMgrOpen={false}
                            interactive={false}
                            showHud={false}
                          />
                        </div>
                        <div className="console-preview-vignette" />
                      </div>
                      <span className="console-preview-tag">{c.livePreviewTag}</span>
                      <span className="console-preview-enter">
                        <span>{phase === "connecting" ? c.connectingTitle : c.enterDesktop}</span>
                        <ArrowRight size={18} className="console-enter-arrow" />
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
                          startConnect();
                        }}
                      >
                        <EyeOff size={13} />
                        <span>{c.toolPrivacy}</span>
                      </button>
                      <button
                        type="button"
                        className="tool-strip-btn"
                        onClick={() => startConnect()}
                      >
                        <SlidersHorizontal size={13} />
                        <span>{c.toolControlCenter}</span>
                      </button>
                    </div>

                    <AnimatePresence>
                      {drawer && (
                        <motion.div
                          key={drawer}
                          className="console-drawer"
                          initial={{ opacity: 0, x: 24 }}
                          animate={{ opacity: 1, x: 0 }}
                          exit={{ opacity: 0, x: 20 }}
                          transition={SPRING_PANEL}
                        >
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
                                    { name: "FastDesk-macOS-arm64.dmg", size: "22.0 MB" },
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
                                "fastdesk://join?data=eyJ2IjoxLCJwYXNzcGhyYXNlIjoiN0s0UVAtLi4uIn0",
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
                        </motion.div>
                      )}
                    </AnimatePresence>
                  </div>
                </div>

                <AnimatePresence>
                  {phase === "connecting" && (
                    <motion.div
                      className="demo-connect-overlay"
                      initial={{ opacity: 0 }}
                      animate={{ opacity: 1 }}
                      exit={{ opacity: 0 }}
                      transition={{ duration: 0.2, ease: TWEEN_SMOOTH.ease }}
                    >
                      <img
                        src={activeHost.wallpaper}
                        alt=""
                        className="demo-connect-bg-img"
                        draggable={false}
                      />
                      <div className="demo-connect-scrim" />

                      <motion.div
                        className="demo-connect-card"
                        initial={{ opacity: 0, scale: 0.95, y: 10 }}
                        animate={{ opacity: 1, scale: 1, y: 0 }}
                        exit={{ opacity: 0, scale: 0.96, y: 6 }}
                        transition={SPRING_PANEL}
                      >
                      <div className="demo-connect-head">
                        <div className="demo-connect-host">
                          <span className="status-dot-green" />
                          <strong>{activeHost.hostname}</strong>
                        </div>
                        <span className="demo-connect-link mono">
                          {hostLinkLabel} {activeHost.rttMs}ms
                        </span>
                      </div>

                      <div className="demo-connect-steps">
                        {c.connectStages.map((stageLabel, idx) => {
                          const done = idx < connectStage;
                          const active = idx === connectStage;
                          return (
                            <div
                              key={stageLabel}
                              className={`demo-connect-step ${done ? "done" : active ? "active" : "pending"}`}
                            >
                              {done ? (
                                <Check size={12} className="demo-step-check" />
                              ) : active ? (
                                <span className="demo-connect-pulse" />
                              ) : (
                                <span className="demo-connect-dot" />
                              )}
                              <span>{stageLabel}</span>
                            </div>
                          );
                        })}
                      </div>

                      <div className="demo-connect-rail">
                        <div
                          className="demo-connect-fill"
                          style={{
                            width: connectStage === 0 ? "34%" : connectStage === 1 ? "68%" : "96%",
                          }}
                        />
                      </div>

                      <div className="demo-connect-foot">
                        <span className="mono demo-connect-codec">
                          {chroma444 ? "HEVC 10-bit 4:4:4" : "HEVC 8-bit 4:2:0"} · {fps}Hz
                        </span>
                        <button
                          type="button"
                          className="demo-connect-cancel"
                          onClick={cancelConnect}
                        >
                          {c.connectingCancel}
                        </button>
                      </div>
                      </motion.div>
                    </motion.div>
                  )}
                </AnimatePresence>
              </motion.div>
            ) : (
              <motion.div
                key="remote-shell"
                className={`remote-session-shell ${isFullscreen ? "is-fullscreen" : "is-windowed"}`}
                initial={{ opacity: 0, scale: 0.992 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.992 }}
                transition={{ duration: 0.22, ease: TWEEN_SMOOTH.ease }}
              >
                {!isFullscreen ? (
                  renderTopbarShell(false)
                ) : (
                  <div
                    className={`remote-topbar-zone ${fullscreenBarVisible ? "visible" : ""}`}
                    onMouseEnter={() => setFsTopHovered(true)}
                    onMouseLeave={() => setFsTopHovered(false)}
                  >
                    <div className="fs-hover-sensor" />
                    {!fullscreenBarVisible && (
                      <div className="fs-edge-hint" aria-label={c.fsHintHover}>
                        <span className="fs-edge-pill" />
                      </div>
                    )}
                    {renderTopbarShell(true)}
                  </div>
                )}

                <div className="remote-canvas-stage">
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
                    onToggleStartMenu={() => {
                      bumpActivity();
                      setStartMenuOpen((s) => !s);
                    }}
                    onToggleTaskMgr={() => {
                      bumpActivity();
                      setTaskMgrOpen((t) => !t);
                    }}
                    onDismissStartMenu={() => setStartMenuOpen(false)}
                    onDisablePrivacy={() => {
                      setPrivacyScreen(false);
                      flashNotice(c.ccPrivacyOff);
                    }}
                    showHud={showHud}
                    hudTelemetry={telemetry}
                    hideSideWidget={ccOpen}
                    entering={phase === "entering"}
                    reconfiguring={reconfiguring}
                    readOnly={readOnly}
                    resetPosKey={resetPosKey}
                    onUserActivity={bumpActivity}
                    interactive
                  />
                </div>

                <AnimatePresence>
                  {ccOpen && (
                    <motion.div
                      className="demo-cc-backdrop"
                      initial={{ opacity: 0 }}
                      animate={{ opacity: 1 }}
                      exit={{ opacity: 0 }}
                      transition={{ duration: 0.16 }}
                      onClick={() => toggleControlCenter(false)}
                    >
                      <div
                        className={`demo-cc-wrap ${isFullscreen ? "fs-wrap" : ""}`}
                        onClick={(e) => e.stopPropagation()}
                      >
                        <AnimatePresence>
                          {ccSubmenu && (
                            <motion.div
                              key={ccSubmenu}
                              className="demo-cc-submenu"
                              style={{
                                ["--sub-top" as string]: `${
                                  ccSubmenu === "screen"
                                    ? Math.min(ccSubTop, 28)
                                    : ccSubmenu === "quality"
                                      ? proCodecOpen
                                        ? 0
                                        : Math.min(ccSubTop, 56)
                                      : ccSubTop
                                }px`,
                              }}
                              onMouseEnter={clearSubIntent}
                              initial={{ opacity: 0, x: 8, scale: 0.985 }}
                              animate={{ opacity: 1, x: 0, scale: 1 }}
                              exit={{ opacity: 0, x: 6, scale: 0.985 }}
                              transition={SPRING_PANEL}
                            >
                              {ccSubmenu === "screen" && (
                                <>
                                  <div className="demo-cc-section-label">{c.ccDisplayMode}</div>
                                  <div className="demo-cc-pill-row cols-2">
                                    <button
                                      type="button"
                                      className={`demo-cc-pill-btn ${displayMode === "super" ? "active" : ""}`}
                                      onClick={() => switchDisplayMode("super")}
                                    >
                                      {c.displayVirtual}
                                    </button>
                                    <button
                                      type="button"
                                      className={`demo-cc-pill-btn ${displayMode === "physical" ? "active" : ""}`}
                                      onClick={() => switchDisplayMode("physical")}
                                    >
                                      {c.displayPhysical}
                                    </button>
                                  </div>

                                  {displayMode === "physical" && (
                                    <>
                                      <div className="demo-cc-divider" />
                                      <div className="demo-cc-section-label">{c.ccDisplaysTitle}</div>
                                      <div className="demo-cc-disp-row">
                                        <span className="mono">{c.displayTabPrefix}1 · 2560×1600</span>
                                        <span className="demo-cc-disp-tag">{c.ccPrimaryBadge}</span>
                                      </div>
                                      <div className="demo-cc-disp-row">
                                        <span className="mono">{c.displayTabPrefix}2 · 1920×1080</span>
                                        <button
                                          type="button"
                                          role="switch"
                                          aria-checked={secondaryDisplayOn}
                                          className={`demo-mini-switch ${secondaryDisplayOn ? "on" : ""}`}
                                          onClick={() => {
                                            const next = !secondaryDisplayOn;
                                            setSecondaryDisplayOn(next);
                                            if (!next && activeDisplayIdx === 1) setActiveDisplayIdx(0);
                                            flashNotice(
                                              next
                                                ? `${c.displayTabPrefix}2 ON`
                                                : `${c.displayTabPrefix}2 OFF`,
                                            );
                                          }}
                                        >
                                          <span className="demo-mini-switch-thumb" />
                                        </button>
                                      </div>
                                    </>
                                  )}

                                  <div className="demo-cc-divider" />
                                  <div className="demo-cc-section-label">{c.ccResolution}</div>
                                  {(["2560×1600", "3840×2160", "1920×1200"] as const).map((r) => (
                                    <button
                                      key={r}
                                      type="button"
                                      className="demo-cc-item"
                                      onClick={() => {
                                        setResolution(r);
                                        triggerReconfigure();
                                      }}
                                    >
                                      <span className="mono">{r}</span>
                                      {resolution === r && <Check size={12.5} />}
                                    </button>
                                  ))}

                                  <div className="demo-cc-divider" />
                                  <div className="demo-cc-section-label">{c.ccScale}</div>
                                  <div className="demo-cc-pill-row">
                                    {([100, 125, 150] as const).map((s) => (
                                      <button
                                        key={s}
                                        type="button"
                                        className={`demo-cc-pill-btn mono ${scalePct === s ? "active" : ""}`}
                                        onClick={() => {
                                          setScalePct(s);
                                          triggerReconfigure();
                                        }}
                                      >
                                        {s}%
                                      </button>
                                    ))}
                                  </div>
                                </>
                              )}

                              {ccSubmenu === "quality" && (
                                <>
                                  <div className="demo-cc-section-label">{c.ccRateChroma}</div>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => {
                                      setChroma444(true);
                                      triggerReconfigure();
                                    }}
                                  >
                                    <span>{c.ccChroma444}</span>
                                    {chroma444 && <Check size={12.5} />}
                                  </button>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => {
                                      setChroma444(false);
                                      triggerReconfigure();
                                    }}
                                  >
                                    <span>{c.ccChroma420}</span>
                                    {!chroma444 && <Check size={12.5} />}
                                  </button>

                                  <div className="demo-cc-divider" />
                                  <div className="demo-cc-pill-row cols-2">
                                    {([120, 60] as const).map((hz) => (
                                      <button
                                        key={hz}
                                        type="button"
                                        className={`demo-cc-pill-btn mono ${fps === hz ? "active" : ""}`}
                                        onClick={() => {
                                          setFps(hz);
                                          triggerReconfigure();
                                        }}
                                      >
                                        {hz} Hz
                                      </button>
                                    ))}
                                  </div>

                                  <div className="demo-cc-divider" />
                                  <div className="demo-cc-section-label">{c.ccBitrateLabel}</div>
                                  {(
                                    [
                                      ["auto", c.ccBitrateAuto],
                                      ["120", "120 Mbps"],
                                      ["80", "80 Mbps"],
                                      ["40", "40 Mbps"],
                                    ] as [BitrateCap, string][]
                                  ).map(([cap, label]) => (
                                    <button
                                      key={cap}
                                      type="button"
                                      className="demo-cc-item"
                                      onClick={() => {
                                        setBitrateCap(cap);
                                        triggerReconfigure();
                                      }}
                                    >
                                      <span>{label}</span>
                                      {bitrateCap === cap && <Check size={12.5} />}
                                    </button>
                                  ))}

                                  <div className="demo-cc-divider" />
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => setProCodecOpen((v) => !v)}
                                  >
                                    <span style={{ fontWeight: 550 }}>{c.ccProCodec}</span>
                                    {proCodecOpen ? <ChevronDown size={12.5} /> : <ChevronRight size={12.5} />}
                                  </button>
                                  {proCodecOpen && (
                                    <div className="demo-cc-pro-box">
                                      <div className="demo-cc-pill-row">
                                        {(["hevc", "av1", "h264"] as const).map((ck) => (
                                          <button
                                            key={ck}
                                            type="button"
                                            className={`demo-cc-pill-btn mono ${codecKind === ck ? "active" : ""}`}
                                            onClick={() => {
                                              setCodecKind(ck);
                                              triggerReconfigure();
                                            }}
                                          >
                                            {ck.toUpperCase()}
                                          </button>
                                        ))}
                                      </div>
                                      <button
                                        type="button"
                                        className="demo-cc-item"
                                        onClick={() => setFecOn((v) => !v)}
                                      >
                                        <span>{c.ccFecLabel}</span>
                                        {fecOn && <Check size={12} />}
                                      </button>
                                      <button
                                        type="button"
                                        className="demo-cc-item"
                                        onClick={() => setVfrOn((v) => !v)}
                                      >
                                        <span>{c.ccVfrLabel}</span>
                                        {vfrOn && <Check size={12} />}
                                      </button>
                                    </div>
                                  )}
                                </>
                              )}

                              {ccSubmenu === "window" && (
                                <>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => setFsAutoHide((v) => !v)}
                                  >
                                    <span>{c.fsAutoHideLabel}</span>
                                    {fsAutoHide && <Check size={12.5} />}
                                  </button>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => setShowHud((v) => !v)}
                                  >
                                    <span>{c.hudToggleLabel}</span>
                                    {showHud && <Check size={12.5} />}
                                  </button>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => {
                                      setCcOpen(false);
                                      setIsFullscreen((v) => !v);
                                    }}
                                  >
                                    <span className="cc-item-left">
                                      {isFullscreen ? <PinOff size={12.5} /> : <Pin size={12.5} />}
                                      <span>{isFullscreen ? c.exitFs : c.enterFs}</span>
                                    </span>
                                  </button>
                                </>
                              )}

                              {ccSubmenu === "security" && (
                                <>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => setAudioMuted((v) => !v)}
                                  >
                                    <span>{c.muteAudio}</span>
                                    {audioMuted && <Check size={12.5} />}
                                  </button>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => setPrivacyScreen((v) => !v)}
                                  >
                                    <span>{c.privacyBtn}</span>
                                    {privacyScreen && <Check size={12.5} />}
                                  </button>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => setReadOnly((v) => !v)}
                                  >
                                    <span>{c.readOnlyLabel}</span>
                                    {readOnly && <Check size={12.5} />}
                                  </button>
                                </>
                              )}

                              {ccSubmenu === "tools" && (
                                <>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => {
                                      bumpActivity();
                                      setTaskMgrOpen((v) => !v);
                                      setCcOpen(false);
                                    }}
                                  >
                                    <span>{hostId === "win_pc" ? c.ccOpenTaskMgr : c.ccOpenActivityMon}</span>
                                  </button>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => {
                                      bumpActivity();
                                      setStartMenuOpen((v) => !v);
                                      setCcOpen(false);
                                    }}
                                  >
                                    <span>{c.ccOpenLauncher}</span>
                                  </button>
                                  <button
                                    type="button"
                                    className="demo-cc-item"
                                    onClick={() => {
                                      setResetPosKey((k) => k + 1);
                                      setCcOpen(false);
                                    }}
                                  >
                                    <span>{c.ccResetWindow}</span>
                                  </button>
                                </>
                              )}
                            </motion.div>
                          )}
                        </AnimatePresence>

                        <motion.div
                          className="demo-cc-menu"
                          ref={ccMenuRef}
                          initial={{ opacity: 0, y: -6, scale: 0.965 }}
                          animate={{ opacity: 1, y: 0, scale: 1 }}
                          exit={{ opacity: 0, y: -4, scale: 0.97 }}
                          transition={SPRING_PANEL}
                        >
                        <div className="demo-cc-tiles">
                          <button
                            type="button"
                            className={`demo-cc-tile ${chroma444 ? "active" : ""}`}
                            onClick={() => {
                              setChroma444((v) => !v);
                              triggerReconfigure();
                            }}
                          >
                            <span className="demo-cc-tile-k mono">4:4:4</span>
                            <span className="demo-cc-tile-v">{chroma444 ? "10-bit Full" : "4:2:0 Lite"}</span>
                          </button>
                          <button
                            type="button"
                            className={`demo-cc-tile ${fps === 120 ? "active" : ""}`}
                            onClick={() => {
                              setFps((f) => (f === 120 ? 60 : 120));
                              triggerReconfigure();
                            }}
                          >
                            <span className="demo-cc-tile-k mono">{fps}Hz</span>
                            <span className="demo-cc-tile-v">{resolution}</span>
                          </button>
                        </div>
                        <div className="demo-cc-divider" />
                        <button
                          type="button"
                          className={`demo-cc-item ${ccSubmenu === "screen" ? "active" : ""}`}
                          onMouseEnter={(e) => openSubmenuAt("screen", e.currentTarget)}
                          onClick={(e) => openSubmenuAt("screen", e.currentTarget, true)}
                        >
                          <span className="cc-item-left">
                            <Monitor size={13} />
                            <span>{c.ccCatScreen} ({scalePct}%)</span>
                          </span>
                          <ChevronRight size={13} />
                        </button>

                        <button
                          type="button"
                          className={`demo-cc-item ${ccSubmenu === "quality" ? "active" : ""}`}
                          onMouseEnter={(e) => openSubmenuAt("quality", e.currentTarget)}
                          onClick={(e) => openSubmenuAt("quality", e.currentTarget, true)}
                        >
                          <span className="cc-item-left">
                            <Image size={13} />
                            <span>{c.ccCatQuality}</span>
                          </span>
                          <ChevronRight size={13} />
                        </button>

                        <button
                          type="button"
                          className={`demo-cc-item ${ccSubmenu === "window" ? "active" : ""}`}
                          onMouseEnter={(e) => openSubmenuAt("window", e.currentTarget)}
                          onClick={(e) => openSubmenuAt("window", e.currentTarget, true)}
                        >
                          <span className="cc-item-left">
                            <AppWindow size={13} />
                            <span>{c.ccCatWindow}</span>
                          </span>
                          <ChevronRight size={13} />
                        </button>

                        <div className="demo-cc-divider" />

                        <button
                          type="button"
                          className={`demo-cc-item ${ccSubmenu === "security" ? "active" : ""}`}
                          onMouseEnter={(e) => openSubmenuAt("security", e.currentTarget)}
                          onClick={(e) => openSubmenuAt("security", e.currentTarget, true)}
                        >
                          <span className="cc-item-left">
                            <Shield size={13} />
                            <span>{c.ccCatSecurity}</span>
                          </span>
                          <ChevronRight size={13} />
                        </button>

                        <button
                          type="button"
                          className={`demo-cc-item ${ccSubmenu === "tools" ? "active" : ""}`}
                          onMouseEnter={(e) => openSubmenuAt("tools", e.currentTarget)}
                          onClick={(e) => openSubmenuAt("tools", e.currentTarget, true)}
                        >
                          <span className="cc-item-left">
                            <Wrench size={13} />
                            <span>{c.ccCatTools}</span>
                          </span>
                          <ChevronRight size={13} />
                        </button>

                        <button
                          type="button"
                          className="demo-cc-item"
                          onMouseEnter={() => setCcSubmenu(null)}
                          onClick={() => setReadOnly((v) => !v)}
                        >
                          <span className="cc-item-left">
                            <Eye size={13} />
                            <span>{c.readOnlyLabel}</span>
                          </span>
                          {readOnly && <Check size={12.5} />}
                        </button>

                        <div className="demo-cc-divider" />

                        <button
                          type="button"
                          className="demo-cc-item danger"
                          onMouseEnter={() => setCcSubmenu(null)}
                          onClick={disconnectSession}
                        >
                          <span>{c.exitRemote}</span>
                        </button>
                        </motion.div>
                      </div>
                    </motion.div>
                  )}
                </AnimatePresence>
              </motion.div>
            )}
            </AnimatePresence>
          </div>
          </div>

          <div className="stage-floating-dock">
            <div className="stage-host-tabs" role="tablist" aria-label="Host selector">
              {(["win_pc", "macm4"] as const).map((id) => {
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
                    {active && (
                      <motion.span
                        layoutId="hero-host-pill"
                        className="pill-bg-surface"
                        transition={SPRING_PILL}
                      />
                    )}
                    <span className="pill-btn-label">
                      <span className="status-dot-green" />
                      <span>{h.hostname}</span>
                      <span className="mono stage-tab-rtt">{h.rttMs}ms</span>
                    </span>
                  </button>
                );
              })}
            </div>

            <div className="stage-dock-div" aria-hidden="true" />

            <div className="stage-mode-switch" role="tablist" aria-label="Demo view mode">
              <button
                type="button"
                className={`stage-mode-btn ${!isStreamActive && phase !== "connecting" ? "active" : ""}`}
                onClick={disconnectSession}
              >
                {!isStreamActive && phase !== "connecting" && (
                  <motion.span
                    layoutId="hero-mode-pill"
                    className="pill-bg-surface"
                    transition={SPRING_PILL}
                  />
                )}
                <span className="pill-btn-label">{c.tabConsole}</span>
              </button>
              <button
                type="button"
                className={`stage-mode-btn ${isStreamActive || phase === "connecting" ? "active" : ""}`}
                onClick={() => {
                  if (!isStreamActive && phase !== "connecting") {
                    startConnect();
                  }
                }}
              >
                {(isStreamActive || phase === "connecting") && (
                  <motion.span
                    layoutId="hero-mode-pill"
                    className="pill-bg-surface"
                    transition={SPRING_PILL}
                  />
                )}
                <span className="pill-btn-label">{c.tabRemote}</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
