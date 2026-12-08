import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Activity,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  EyeOff,
  FileCode2,
  Files,
  Folder,
  GitBranch,
  Monitor,
  Search,
  Terminal,
  Wifi,
  Volume2,
  X,
} from "lucide-react";
import { COPY, type Lang } from "../i18n";
import { SPRING_PANEL, TWEEN_SMOOTH } from "../lib/motion";
import type { SimulatedTelemetry } from "../hooks/useSimulatedTelemetry";

export type DemoHostId = "win_pc" | "macm4";
export type DemoResolution = "2560×1600" | "3840×2160" | "1920×1200";
export type DemoScale = 100 | 125 | 150;

export interface RemoteDesktopCanvasProps {
  lang: Lang;
  hostId: DemoHostId;
  chroma444: boolean;
  privacyScreen: boolean;
  scalePct: DemoScale;
  resolution: DemoResolution;
  fps: 60 | 120;
  startMenuOpen: boolean;
  taskMgrOpen: boolean;
  onToggleStartMenu?: () => void;
  onToggleTaskMgr?: () => void;
  onDisablePrivacy?: () => void;
  cursorPct?: { x: number; y: number };
  clickRipple?: { x: number; y: number; key: number } | null;
  interactive?: boolean;
  compact?: boolean;
  /** Hide the complementary right-side telemetry card when Control Center overlays the right side */
  hideSideWidget?: boolean;
  scrollOffset?: number;
  typedCommand?: string;
  showHud?: boolean;
  hudTelemetry?: SimulatedTelemetry | null;
  entering?: boolean;
  reconfiguring?: boolean;
  readOnly?: boolean;
  resetPosKey?: number;
  onUserActivity?: () => void;
  onDismissStartMenu?: () => void;
}

const CODE_SNIPPETS: Record<
  DemoHostId,
  {
    file: string;
    tabs: string[];
    breadcrumb: string[];
    branch: string;
    lines: { num: number; active?: boolean; added?: boolean; tokens: { text: string; color: string }[] }[];
    terminal: string;
    termLines: { prefix: string; text: string; color: string }[];
  }
> = {
  win_pc: {
    file: "tunnel.rs",
    tabs: ["tunnel.rs", "crypto.rs", "sidecar.rs"],
    breadcrumb: ["crates", "p2p", "src", "tunnel.rs"],
    branch: "crates/p2p",
    lines: [
      {
        num: 38,
        tokens: [
          { text: "pub const ", color: "#ff7b72" },
          { text: "ALPN_CORE", color: "#d2a8ff" },
          { text: ": &[u8] = ", color: "#c9d1d9" },
          { text: 'b"fastdesk/core/1"', color: "#a5d6ff" },
          { text: ";", color: "#c9d1d9" },
        ],
      },
      {
        num: 39,
        tokens: [{ text: "", color: "#c9d1d9" }],
      },
      {
        num: 40,
        tokens: [
          { text: "pub async fn ", color: "#ff7b72" },
          { text: "open_stream", color: "#d2a8ff" },
          { text: "(", color: "#c9d1d9" },
          { text: "peer", color: "#ffa657" },
          { text: ": &PeerAddr, ", color: "#c9d1d9" },
          { text: "keys", color: "#ffa657" },
          { text: ": &Keys) -> Result<Session> {", color: "#c9d1d9" },
        ],
      },
      {
        num: 41,
        added: true,
        tokens: [
          { text: "    let ", color: "#ff7b72" },
          { text: "conn", color: "#e6edf3" },
          { text: " = endpoint.", color: "#c9d1d9" },
          { text: "connect", color: "#79c0ff" },
          { text: "(peer.clone(), ALPN_CORE).", color: "#c9d1d9" },
          { text: "await", color: "#ff7b72" },
          { text: "?;", color: "#c9d1d9" },
        ],
      },
      {
        num: 42,
        added: true,
        tokens: [
          { text: "    let ", color: "#ff7b72" },
          { text: "auth", color: "#e6edf3" },
          { text: " = keys.", color: "#c9d1d9" },
          { text: "build_auth_frame", color: "#79c0ff" },
          { text: "(&local_id, &peer.id, unix_secs());", color: "#c9d1d9" },
        ],
      },
      {
        num: 43,
        active: true,
        added: true,
        tokens: [
          { text: "    let ", color: "#ff7b72" },
          { text: "fmt", color: "#e6edf3" },
          { text: " = HevcRext { depth: ", color: "#c9d1d9" },
          { text: "10", color: "#79c0ff" },
          { text: ", chroma: Yuv444, range: Full };", color: "#c9d1d9" },
        ],
      },
      {
        num: 44,
        tokens: [
          { text: "    conn.", color: "#c9d1d9" },
          { text: "send_datagram", color: "#79c0ff" },
          { text: "(encode_zero_copy(nalu_slice, &profile))?;", color: "#c9d1d9" },
        ],
      },
      {
        num: 45,
        tokens: [
          { text: "    // FastDesk Core NVENC 10-bit 4:4:4 · Single-QUIC XOR-FEC", color: "#7ee787" },
        ],
      },
      {
        num: 46,
        tokens: [
          { text: "    Ok(Session::new(conn, auth, TransportMode::DirectFirst))", color: "#c9d1d9" },
        ],
      },
      {
        num: 47,
        tokens: [{ text: "}", color: "#c9d1d9" }],
      },
    ],
    terminal: "FastDesk Core NVENC 10-bit 4:4:4 · 0 dropped",
    termLines: [
      { prefix: "$", text: "cargo test -p fastdesk-core-proto --quiet", color: "#e6edf3" },
      { prefix: "✓", text: "e2e_single_quic_hot_path_switch_and_abr     1.2ms  direct_p2p", color: "#4ade80" },
      { prefix: "✓", text: "interleaved_fec_recovers_wifi_burst_drop    ok     125-bit AEAD", color: "#79c0ff" },
    ],
  },
  macm4: {
    file: "metal_window.m",
    tabs: ["metal_window.m", "moonlight_engine.m", "lib.rs"],
    breadcrumb: ["crates", "render-mac", "objc", "metal_window.m"],
    branch: "crates/render-mac",
    lines: [
      {
        num: 22,
        tokens: [
          { text: "static void ", color: "#ad3da4" },
          { text: "enqueueSampleBuffer", color: "#0b4f79" },
          { text: "(AVSampleBufferDisplayLayer *layer, CMSampleBufferRef sb) {", color: "#1f2937" },
        ],
      },
      {
        num: 23,
        added: true,
        tokens: [
          { text: "    CFArrayRef ", color: "#ad3da4" },
          { text: "att", color: "#272ad8" },
          { text: " = CMSampleBufferGetSampleAttachmentsArray(sb, YES);", color: "#1f2937" },
        ],
      },
      {
        num: 24,
        active: true,
        added: true,
        tokens: [
          { text: "    CFDictionarySetValue", color: "#0f68a0" },
          { text: "(dict, kCMSampleAttachmentKey_DisplayImmediately, kCFBooleanTrue);", color: "#1f2937" },
        ],
      },
      {
        num: 25,
        tokens: [
          { text: "    [layer ", color: "#1f2937" },
          { text: "enqueueSampleBuffer", color: "#0f68a0" },
          { text: ":sb]; ", color: "#1f2937" },
          { text: "// Zero-copy VideoToolbox -> Display", color: "#4e7c59" },
        ],
      },
      {
        num: 26,
        tokens: [
          { text: "    // Full-Range Rec.709 · HEVC 10-bit 4:4:4 · 120 Hz", color: "#4e7c59" },
        ],
      },
      {
        num: 27,
        tokens: [{ text: "}", color: "#1f2937" }],
      },
    ],
    terminal: "Apple Silicon · VideoToolbox Decode 4.8 ms · 120.0 fps",
    termLines: [
      { prefix: "$", text: "cargo test -p fastdesk-render-mac --quiet", color: "#1f2937" },
      { prefix: "✓", text: "vt_decode_hevc_main44410_full_range   4.8ms  120.0 fps", color: "#15803d" },
      { prefix: "✓", text: "av_sample_layer_zero_copy_present     ok     0 dropped", color: "#0369a1" },
    ],
  },
};

function WinLogoColor() {
  return (
    <svg width="13" height="13" viewBox="0 0 14 14" fill="none" aria-hidden="true">
      <rect x="0.8" y="0.8" width="5.6" height="5.6" rx="1" fill="#38bdf8" />
      <rect x="7.6" y="0.8" width="5.6" height="5.6" rx="1" fill="#60a5fa" />
      <rect x="0.8" y="7.6" width="5.6" height="5.6" rx="1" fill="#0ea5e9" />
      <rect x="7.6" y="7.6" width="5.6" height="5.6" rx="1" fill="#2563eb" />
    </svg>
  );
}

export function RemoteDesktopCanvas({
  lang,
  hostId,
  chroma444,
  privacyScreen,
  scalePct,
  resolution,
  fps,
  startMenuOpen,
  taskMgrOpen,
  onToggleStartMenu,
  onToggleTaskMgr,
  onDisablePrivacy,
  cursorPct,
  clickRipple,
  interactive = false,
  compact = false,
  hideSideWidget = false,
  scrollOffset = 0,
  typedCommand = "",
  showHud = true,
  hudTelemetry = null,
  entering = false,
  reconfiguring = false,
  readOnly = false,
  resetPosKey = 0,
  onUserActivity,
  onDismissStartMenu,
}: RemoteDesktopCanvasProps) {
  const c = COPY[lang].canvas;
  const rootRef = useRef<HTMLDivElement | null>(null);
  const [winPos, setWinPos] = useState<{ x: number; y: number }>({
    x: hostId === "win_pc" ? 3.4 : 4.5,
    y: hostId === "win_pc" ? 5.2 : 9.2,
  });

  useEffect(() => {
    setWinPos({
      x: hostId === "win_pc" ? 3.4 : 4.5,
      y: hostId === "win_pc" ? 5.2 : 9.2,
    });
  }, [hostId, resetPosKey]);

  const dragRef = useRef<{ active: boolean; startX: number; startY: number; baseX: number; baseY: number }>({
    active: false,
    startX: 0,
    startY: 0,
    baseX: 3.4,
    baseY: 5.2,
  });

  function beginDrag(e: React.PointerEvent<HTMLDivElement>) {
    if (!interactive || readOnly || !rootRef.current) return;
    e.stopPropagation();
    onUserActivity?.();
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = {
      active: true,
      startX: e.clientX,
      startY: e.clientY,
      baseX: winPos.x,
      baseY: winPos.y,
    };
  }

  function moveDrag(e: React.PointerEvent<HTMLDivElement>) {
    if (!dragRef.current.active || !rootRef.current) return;
    const rect = rootRef.current.getBoundingClientRect();
    const dxPct = ((e.clientX - dragRef.current.startX) / rect.width) * 100;
    const dyPct = ((e.clientY - dragRef.current.startY) / rect.height) * 100;
    setWinPos({
      x: Math.max(1.5, Math.min(22, dragRef.current.baseX + dxPct)),
      y: Math.max(4, Math.min(24, dragRef.current.baseY + dyPct)),
    });
  }

  function endDrag(e: React.PointerEvent<HTMLDivElement>) {
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    dragRef.current.active = false;
  }

  const snippet = CODE_SNIPPETS[hostId];
  const scaleMultiplier = scalePct === 100 ? 0.96 : scalePct === 125 ? 1 : 1.06;
  const visibleLines = compact
    ? snippet.lines.slice(scrollOffset, scrollOffset + 5)
    : snippet.lines.slice(scrollOffset);
  const wallpaperSrc = hostId === "win_pc" ? "/wallpapers/win-studio.jpg" : "/wallpapers/mac-alpine.jpg";

  return (
    <div
      ref={rootRef}
      className={`rdc-root ${compact ? "is-compact" : ""} ${hostId === "macm4" ? "is-mac" : "is-win"} ${readOnly ? "is-readonly" : ""}`}
      onPointerDown={() => {
        if (interactive && !readOnly) {
          onUserActivity?.();
          if (startMenuOpen) onDismissStartMenu?.();
        }
      }}
    >
      <img src={wallpaperSrc} alt="" className="rdc-wallpaper" draggable={false} />
      <div className="rdc-wallpaper-scrim" />

      <div
        className={`rdc-desktop-layer ${chroma444 ? "chroma-444" : "chroma-420"} ${entering ? "is-entering" : ""} ${reconfiguring ? "is-reconfiguring" : ""}`}
        style={{ "--rdc-scale": scaleMultiplier } as React.CSSProperties}
      >
        {hostId === "macm4" && (
          <div className="rdc-mac-menubar">
            <div className="rdc-mac-menu-left">
              <span className="rdc-mac-apple" aria-hidden="true">⌘</span>
              <strong>Xcode</strong>
              {!compact && (
                <>
                  <span>File</span>
                  <span>Edit</span>
                  <span>View</span>
                  <span>Product</span>
                  <span>Window</span>
                </>
              )}
            </div>
            <div className="rdc-mac-menu-right">
              <span className="mono">{resolution}</span>
              <Wifi size={compact ? 9 : 11} />
              <span>12:48</span>
            </div>
          </div>
        )}

        {/* Primary Full-Density Multi-Pane IDE Window */}
        <div
          className={`rdc-app-window rdc-ide-pro ${hostId === "macm4" ? "mac-light" : "win-dark"}`}
          style={{
            left: `${winPos.x}%`,
            top: `${winPos.y}%`,
          }}
        >
          <div
            className="rdc-win-titlebar"
            onPointerDown={beginDrag}
            onPointerMove={moveDrag}
            onPointerUp={endDrag}
            style={{ cursor: interactive && !readOnly ? "grab" : "default" }}
          >
            {hostId === "macm4" ? (
              <div className="rdc-mac-lights">
                <span style={{ background: "#ff5f57" }} />
                <span style={{ background: "#febc2e" }} />
                <span style={{ background: "#28c840" }} />
              </div>
            ) : (
              <div className="rdc-win-file-badge">
                <span className="rdc-vscode-pill" aria-hidden="true">
                  <FileCode2 size={10} color="#ffffff" />
                </span>
                {!compact && <span>Visual Studio Code</span>}
              </div>
            )}
            <span className="rdc-win-title-text mono">
              {compact ? snippet.file : `fastdesk — ${snippet.file}`}
            </span>
            <div className="rdc-win-title-right">
              <span className="rdc-win-chroma-tag mono">
                {chroma444 ? "4:4:4 10-bit" : "4:2:0 8-bit"}
              </span>
              {!compact && hostId === "win_pc" && (
                <div className="rdc-win-caption-btns" aria-hidden="true">
                  <span />
                  <span />
                  <span className="close" />
                </div>
              )}
            </div>
          </div>

          <div className="rdc-win-body rdc-ide-grid">
            {!compact && (
              <div className="rdc-activity-bar" aria-hidden="true">
                <span className="rdc-act-icon active"><Files size={13} /></span>
                <span className="rdc-act-icon"><Search size={13} /></span>
                <span className="rdc-act-icon">
                  <GitBranch size={13} />
                  <i className="rdc-act-badge">2</i>
                </span>
                <span className="rdc-act-icon"><Terminal size={13} /></span>
              </div>
            )}

            {!compact && (
              <div className="rdc-win-explorer">
                <div className="rdc-exp-heading">EXPLORER · FASTDESK</div>
                <div className="rdc-exp-folder mono">
                  <ChevronDown size={10} />
                  <span>crates</span>
                </div>
                <div className="rdc-exp-folder indent mono">
                  <ChevronDown size={10} />
                  <span>{hostId === "win_pc" ? "p2p" : "render-mac"}</span>
                </div>
                <div className="rdc-exp-item indent-2 active mono">{snippet.file}</div>
                <div className="rdc-exp-item indent-2 mono">{snippet.tabs[1]}</div>
                <div className="rdc-exp-item indent-2 mono">{hostId === "win_pc" ? "lan.rs" : "lib.rs"}</div>
                <div className="rdc-exp-folder indent mono muted">
                  <ChevronRight size={10} />
                  <span>sidecar</span>
                </div>
                <div className="rdc-exp-folder indent mono muted">
                  <ChevronRight size={10} />
                  <span>relay-server</span>
                </div>
                <div className="rdc-exp-item mono muted">Cargo.toml</div>
              </div>
            )}

            <div className="rdc-editor-column">
              {!compact && (
                <>
                  <div className="rdc-editor-tabs mono">
                    {snippet.tabs.map((tab, idx) => (
                      <div key={tab} className={`rdc-tab ${idx === 0 ? "active" : ""}`}>
                        <span className="rdc-tab-dot" />
                        <span>{tab}</span>
                      </div>
                    ))}
                  </div>
                  <div className="rdc-breadcrumbs mono">
                    {snippet.breadcrumb.join(" › ")}
                  </div>
                </>
              )}

              <div className="rdc-code-stage">
                <div className="rdc-code-lines mono">
                  {visibleLines.map((row) => (
                    <div
                      key={row.num}
                      className={`rdc-code-row ${row.active ? "is-active-line" : ""} ${row.added ? "is-git-added" : ""}`}
                    >
                      <span className="rdc-lnum">{row.num}</span>
                      <span className="rdc-ltext">
                        {row.tokens.map((tok, i) => (
                          <span key={i} style={{ color: tok.color }}>
                            {tok.text}
                          </span>
                        ))}
                      </span>
                    </div>
                  ))}
                </div>

                {!compact && (
                  <div className="rdc-minimap" aria-hidden="true">
                    <span style={{ width: "74%", background: "rgba(121,192,255,0.34)" }} />
                    <span style={{ width: "42%", background: "rgba(255,123,114,0.28)" }} />
                    <span style={{ width: "86%", background: "rgba(201,209,217,0.24)" }} />
                    <span style={{ width: "68%", background: "rgba(126,231,135,0.34)" }} />
                    <span style={{ width: "92%", background: "rgba(121,192,255,0.40)" }} />
                    <span style={{ width: "78%", background: "rgba(210,168,255,0.32)" }} />
                    <span style={{ width: "58%", background: "rgba(201,209,217,0.22)" }} />
                    <span style={{ width: "64%", background: "rgba(126,231,135,0.30)" }} />
                    <span style={{ width: "30%", background: "rgba(201,209,217,0.18)" }} />
                  </div>
                )}
              </div>

              {!compact ? (
                <div className="rdc-integrated-term mono">
                  <div className="rdc-term-tabs">
                    <span className="active">TERMINAL</span>
                    <span>PROBLEMS 0</span>
                    <span>OUTPUT</span>
                  </div>
                  <div className="rdc-term-body">
                    {typedCommand ? (
                      <div className="rdc-term-line">
                        <span className="rdc-term-pfx">$</span>
                        <span>{typedCommand}▌</span>
                      </div>
                    ) : (
                      snippet.termLines.map((tl, idx) => (
                        <div key={idx} className="rdc-term-line" style={{ color: tl.color }}>
                          <span className="rdc-term-pfx">{tl.prefix}</span>
                          <span>{tl.text}</span>
                        </div>
                      ))
                    )}
                  </div>
                </div>
              ) : (
                <div className="rdc-terminal-bar mono">
                  <Terminal size={9} />
                  <span>{typedCommand ? `> ${typedCommand}▌` : snippet.terminal}</span>
                </div>
              )}
            </div>
          </div>

          {!compact && (
            <div className="rdc-ide-statusbar mono">
              <div className="rdc-sb-left">
                <span className="rdc-sb-branch"><GitBranch size={9.5} /> main</span>
                <span>0 ✕ · 0 ⚠</span>
              </div>
              <div className="rdc-sb-right">
                <span>Rust</span>
                <span>UTF-8</span>
                <span>{chroma444 ? "4:4:4 Full" : "4:2:0"}</span>
              </div>
            </div>
          )}
        </div>

        <AnimatePresence>
          {!compact && !hideSideWidget && (
            <motion.div
              className={`rdc-pacing-card ${hostId === "macm4" ? "mac-light" : "win-dark"}`}
              initial={{ opacity: 0, y: 6, scale: 0.97 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: 4, scale: 0.97 }}
              transition={TWEEN_SMOOTH}
            >
              <div className="rdc-pacing-head">
                <span className="rdc-pacing-title">
                  <Activity size={11} />
                  <span>GPU Frame Pacing</span>
                </span>
                <span className="rdc-pacing-live mono">{fps}.0 fps</span>
              </div>
              <svg className="rdc-sparkline" viewBox="0 0 180 42" fill="none" aria-hidden="true">
                <defs>
                  <linearGradient id="sparkFill" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stopColor="#38bdf8" stopOpacity="0.32" />
                    <stop offset="100%" stopColor="#38bdf8" stopOpacity="0.02" />
                  </linearGradient>
                </defs>
                <line x1="0" y1="12" x2="180" y2="12" stroke="currentColor" strokeOpacity="0.1" strokeDasharray="3 3" />
                <line x1="0" y1="28" x2="180" y2="28" stroke="currentColor" strokeOpacity="0.08" strokeDasharray="3 3" />
                <path
                  d="M 0 18 L 16 17.5 L 32 18.2 L 48 17.8 L 64 17.6 L 80 18.4 L 96 17.7 L 112 17.9 L 128 17.5 L 144 18.1 L 160 17.6 L 180 17.8 L 180 42 L 0 42 Z"
                  fill="url(#sparkFill)"
                />
                <path
                  d="M 0 18 L 16 17.5 L 32 18.2 L 48 17.8 L 64 17.6 L 80 18.4 L 96 17.7 L 112 17.9 L 128 17.5 L 144 18.1 L 160 17.6 L 180 17.8"
                  stroke="#38bdf8"
                  strokeWidth="1.6"
                  strokeLinecap="round"
                />
              </svg>
              <div className="rdc-pacing-metrics mono">
                <div><span>Frame</span><strong>{(1000 / fps).toFixed(1)} ms</strong></div>
                <div><span>Decode</span><strong>6.2 ms</strong></div>
                <div><span>Drop</span><strong style={{ color: "#4ade80" }}>0.0%</strong></div>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        <AnimatePresence>
          {startMenuOpen && (
            <motion.div
              className={`rdc-overlay-panel rdc-start-panel ${hostId === "macm4" ? "mac-light" : "win-dark"}`}
              onClick={(e) => e.stopPropagation()}
              initial={{ opacity: 0, y: 8, scale: 0.97 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: 6, scale: 0.97 }}
              transition={SPRING_PANEL}
            >
              <div className="rdc-overlay-search">
                <Search size={12} />
                <span>{hostId === "win_pc" ? c.searchWin : c.searchMac}</span>
              </div>
              <div className="rdc-start-apps">
                {c.startApps.map((item, idx) => (
                  <button
                    key={item}
                    type="button"
                    className="rdc-start-app-item"
                    onClick={() => {
                      onToggleStartMenu?.();
                      if (idx === 3 && !taskMgrOpen) onToggleTaskMgr?.();
                    }}
                  >
                    <Monitor size={12} />
                    <span>{item}</span>
                  </button>
                ))}
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        <AnimatePresence>
          {taskMgrOpen && (
            <motion.div
              className={`rdc-overlay-panel rdc-taskmgr-panel ${hostId === "macm4" ? "mac-light" : "win-dark"}`}
              onClick={(e) => e.stopPropagation()}
              initial={{ opacity: 0, y: 6, scale: 0.97 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: 4, scale: 0.97 }}
              transition={SPRING_PANEL}
            >
              <div className="rdc-taskmgr-head">
                <strong>{hostId === "win_pc" ? c.taskMgrTitle : c.activityMonTitle}</strong>
                {onToggleTaskMgr && (
                  <button type="button" className="rdc-overlay-close" onClick={onToggleTaskMgr} aria-label="Close">
                    <X size={11} />
                  </button>
                )}
              </div>
              <div className="rdc-taskmgr-stats mono">
                <span>{hostId === "win_pc" ? "GPU NVENC · 14%" : "Apple Silicon · 11%"}</span>
                <span style={{ color: "var(--green)" }}>{fps}Hz · P2P Direct</span>
              </div>
              <div className="rdc-taskmgr-rows mono">
                <div><span>fastdesk-sidecar</span><span>18.2 MB</span></div>
                <div><span>{hostId === "win_pc" ? "apollo-host.exe" : "video-host"}</span><span>54.8 MB</span></div>
                <div><span>rust-analyzer</span><span>368.0 MB</span></div>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        {hostId === "win_pc" ? (
          <div className="rdc-win-taskbar rdc-win11-bar">
            {!compact && (
              <div className="rdc-tb-weather mono" aria-hidden="true">
                <span className="rdc-weather-dot" />
                <span>22°C</span>
              </div>
            )}

            <div className="rdc-taskbar-center">
              <button
                type="button"
                className={`rdc-tb-btn ${startMenuOpen ? "active" : ""}`}
                onClick={onToggleStartMenu}
                title={c.startMenuTooltip}
              >
                <WinLogoColor />
              </button>
              {!compact && (
                <div className="rdc-tb-search-pill" aria-hidden="true">
                  <Search size={10} />
                  <span>Search</span>
                </div>
              )}
              <button type="button" className="rdc-tb-btn" title="Explorer">
                <span className="rdc-tb-app amber"><Folder size={compact ? 9 : 11} /></span>
              </button>
              <button type="button" className="rdc-tb-btn active is-running" title={c.editorTooltip}>
                <span className="rdc-tb-app blue"><FileCode2 size={compact ? 9 : 11} /></span>
              </button>
              <button type="button" className="rdc-tb-btn is-running" title="Terminal">
                <span className="rdc-tb-app slate"><Terminal size={compact ? 9 : 11} /></span>
              </button>
              <button
                type="button"
                className={`rdc-tb-btn ${taskMgrOpen ? "active" : ""}`}
                onClick={onToggleTaskMgr}
                title={c.openTaskMgrTitle}
              >
                <span className="rdc-tb-app emerald"><Activity size={compact ? 9 : 11} /></span>
              </button>
            </div>

            <div className="rdc-taskbar-tray mono">
              {!compact && <span>{chroma444 ? "4:4:4 10bit" : "4:2:0 8bit"}</span>}
              <Wifi size={compact ? 9 : 11} />
              <Volume2 size={compact ? 9 : 11} />
              <span>12:48</span>
            </div>
          </div>
        ) : (
          <div className="rdc-mac-dock">
            <button type="button" className="rdc-dock-item mac-blue" onClick={onToggleStartMenu} title={c.spotlightTooltip}>
              <Folder size={compact ? 10 : 13} />
            </button>
            <button type="button" className="rdc-dock-item mac-indigo active" title={c.editorTooltip}>
              <FileCode2 size={compact ? 10 : 13} />
            </button>
            <button type="button" className="rdc-dock-item mac-dark" title={c.terminalTooltip}>
              <Terminal size={compact ? 10 : 13} />
            </button>
            <button
              type="button"
              className={`rdc-dock-item mac-emerald ${taskMgrOpen ? "active" : ""}`}
              onClick={onToggleTaskMgr}
              title={c.openActivityMonTitle}
            >
              <Activity size={compact ? 10 : 13} />
            </button>
          </div>
        )}
      </div>

      <AnimatePresence>
        {privacyScreen && (
          <motion.div
            className="rdc-privacy-veil"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={TWEEN_SMOOTH}
          >
            <motion.div
              className="rdc-privacy-card"
              initial={{ opacity: 0, scale: 0.96, y: 6 }}
              animate={{ opacity: 1, scale: 1, y: 0 }}
              exit={{ opacity: 0, scale: 0.96, y: 4 }}
              transition={SPRING_PANEL}
            >
              <EyeOff size={18} />
              <strong>{c.privacyHeading}</strong>
              <span>{c.privacySub}</span>
              {onDisablePrivacy && (
                <button type="button" className="rdc-privacy-restore" onClick={onDisablePrivacy}>
                  <CheckCircle2 size={12} />
                  <span>{c.privacyRestore}</span>
                </button>
              )}
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Real-App Bottom-Right Click-Through Performance HUD */}
      {showHud && hudTelemetry && !privacyScreen && (
        <div
          className={`rdc-perf-hud mono ${compact ? "compact" : ""} ${hostId === "macm4" ? "is-mac" : "is-win"}`}
          aria-live="off"
        >
          {compact ? (
            <>
              <div className="rdc-hud-head">
                <span className="rdc-hud-dot" />
                <span>{hudTelemetry.clockText} · {hudTelemetry.transportShort}</span>
              </div>
              <div>{hudTelemetry.fps} fps · {hudTelemetry.rttMs.toFixed(1)}{c.hudRttSuffix}</div>
              <div>{hudTelemetry.bitrateMbps.toFixed(1)} Mbps · {hudTelemetry.decodeMs.toFixed(1)}ms</div>
              <div>{hudTelemetry.codecShort}</div>
            </>
          ) : (
            <>
              <div className="rdc-hud-head">
                <span className="rdc-hud-dot" />
                <span>{hudTelemetry.clockText}</span>
              </div>
              <div>{hudTelemetry.transport}</div>
              <div>{hudTelemetry.fps} fps · {hudTelemetry.frameMs.toFixed(1)} {c.hudFrmSuffix}</div>
              <div>{hudTelemetry.bitrateMbps.toFixed(1)} Mbps · {hudTelemetry.lossPct}</div>
              <div>{hudTelemetry.rttMs.toFixed(1)} {c.hudRttSuffix} · {hudTelemetry.decodeMs.toFixed(1)} {c.hudDecSuffix}</div>
              <div>{hudTelemetry.codecLabel}</div>
              <div>{hudTelemetry.resolution}</div>
            </>
          )}
        </div>
      )}

      {clickRipple && (
        <span
          key={clickRipple.key}
          className="rdc-click-ripple"
          style={{ left: `${clickRipple.x}%`, top: `${clickRipple.y}%` }}
        />
      )}
      {cursorPct && (
        <svg
          className="rdc-remote-cursor"
          style={{ left: `${cursorPct.x}%`, top: `${cursorPct.y}%` }}
          viewBox="0 0 18 18"
          aria-hidden="true"
        >
          <path
            d="M2 1.5L15 8.5L9 10.2L6.8 16L2 1.5Z"
            fill="#ffffff"
            stroke="#111827"
            strokeWidth="1.4"
          />
        </svg>
      )}
    </div>
  );
}
