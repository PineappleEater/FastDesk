import { useEffect, useRef, useState } from "react";
import {
  Activity,
  CheckCircle2,
  EyeOff,
  FileCode2,
  Folder,
  Monitor,
  Search,
  Terminal,
  Wifi,
  Volume2,
  X,
} from "lucide-react";
import { COPY, type Lang } from "../i18n";
import type { SimulatedTelemetry } from "../hooks/useSimulatedTelemetry";

export type DemoHostId = "win5090" | "macm4";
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
    branch: string;
    lines: { num: number; tokens: { text: string; color: string }[] }[];
    terminal: string;
  }
> = {
  win5090: {
    file: "tunnel.rs",
    branch: "crates/p2p",
    lines: [
      {
        num: 42,
        tokens: [
          { text: "pub const ", color: "#ff7b72" },
          { text: "ALPN_TUNNEL", color: "#d2a8ff" },
          { text: ": &[u8] = ", color: "#c9d1d9" },
          { text: 'b"fastdesk/tunnel/1"', color: "#a5d6ff" },
          { text: ";", color: "#c9d1d9" },
        ],
      },
      {
        num: 43,
        tokens: [
          { text: "let ", color: "#ff7b72" },
          { text: "keys", color: "#ffa657" },
          { text: " = WorkspaceKeys::from_passphrase(secret)?;", color: "#c9d1d9" },
        ],
      },
      {
        num: 44,
        tokens: [
          { text: "let ", color: "#ff7b72" },
          { text: "frame", color: "#ffa657" },
          { text: " = keys.build_auth_frame(&cli_id, &host_id, now);", color: "#c9d1d9" },
        ],
      },
      {
        num: 45,
        tokens: [
          { text: "conn.", color: "#c9d1d9" },
          { text: "send_datagram", color: "#79c0ff" },
          { text: "(encode_hevc_444(nalu_slice))?;", color: "#c9d1d9" },
        ],
      },
      {
        num: 46,
        tokens: [
          { text: "// Zero-copy D3D11 -> NVENC · Direct QUIC", color: "#7ee787" },
        ],
      },
      {
        num: 47,
        tokens: [
          { text: "assert_eq!", color: "#79c0ff" },
          { text: "(peer.rtt_ms, ", color: "#c9d1d9" },
          { text: "1", color: "#a5d6ff" },
          { text: "); // P2P direct verified", color: "#7ee787" },
        ],
      },
    ],
    terminal: "RTX 5090 · 31.4 / 32.0 GB VRAM · Direct QUIC active",
  },
  macm4: {
    file: "MetalRenderer.swift",
    branch: "apps/desktop/macos",
    lines: [
      {
        num: 18,
        tokens: [
          { text: "let ", color: "#ad3da4" },
          { text: "descriptor", color: "#272ad8" },
          { text: " = ", color: "#1f2937" },
          { text: "MTLTextureDescriptor", color: "#0b4f79" },
          { text: ".texture2D(", color: "#1f2937" },
        ],
      },
      {
        num: 19,
        tokens: [
          { text: "  pixelFormat: ", color: "#1f2937" },
          { text: ".bgr10a2Unorm", color: "#272ad8" },
          { text: ", width: w, height: h", color: "#1f2937" },
        ],
      },
      {
        num: 20,
        tokens: [
          { text: "vtSession.", color: "#1f2937" },
          { text: "decodeZeroCopy", color: "#0f68a0" },
          { text: "(sampleBuffer, to: drawable)", color: "#1f2937" },
        ],
      },
      {
        num: 21,
        tokens: [
          { text: "drawable.", color: "#1f2937" },
          { text: "present", color: "#0f68a0" },
          { text: "(afterMinimumDuration: 1.0 / 120.0)", color: "#1f2937" },
        ],
      },
      {
        num: 22,
        tokens: [
          { text: "// P3 Wide Gamut · 125-bit Ed25519 Allowlist Verified", color: "#4e7c59" },
        ],
      },
    ],
    terminal: "Apple M4 Max · VideoToolbox Decode 0.7 ms · 120.0 fps",
  },
};

function WinLogoFour() {
  return (
    <svg width="12" height="12" viewBox="0 0 12 12" fill="currentColor" aria-hidden="true">
      <rect x="0.8" y="0.8" width="4.6" height="4.6" rx="0.5" />
      <rect x="6.6" y="0.8" width="4.6" height="4.6" rx="0.5" />
      <rect x="0.8" y="6.6" width="4.6" height="4.6" rx="0.5" />
      <rect x="6.6" y="6.6" width="4.6" height="4.6" rx="0.5" />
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
    x: hostId === "win5090" ? 10.5 : 6.5,
    y: hostId === "win5090" ? 7.5 : 10.5,
  });

  useEffect(() => {
    setWinPos({
      x: hostId === "win5090" ? 10.5 : 6.5,
      y: hostId === "win5090" ? 7.5 : 10.5,
    });
  }, [hostId, resetPosKey]);

  const dragRef = useRef<{ active: boolean; startX: number; startY: number; baseX: number; baseY: number }>({
    active: false,
    startX: 0,
    startY: 0,
    baseX: 10.5,
    baseY: 7.5,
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
      x: Math.max(2, Math.min(28, dragRef.current.baseX + dxPct)),
      y: Math.max(6, Math.min(34, dragRef.current.baseY + dyPct)),
    });
  }

  function endDrag(e: React.PointerEvent<HTMLDivElement>) {
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    dragRef.current.active = false;
  }

  const snippet = CODE_SNIPPETS[hostId];
  const scaleMultiplier = scalePct === 100 ? 0.94 : scalePct === 125 ? 1 : 1.09;
  const visibleLines = compact
    ? snippet.lines.slice(scrollOffset, scrollOffset + 4)
    : snippet.lines.slice(scrollOffset);
  const wallpaperSrc = hostId === "win5090" ? "/wallpapers/win-studio.jpg" : "/wallpapers/mac-alpine.jpg";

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
                  <span>Window</span>
                </>
              )}
            </div>
            <div className="rdc-mac-menu-right">
              <span className="mono">{resolution}</span>
              <Wifi size={compact ? 9 : 11} />
              <span>01:08</span>
            </div>
          </div>
        )}

        {!compact && (
          <div className={`rdc-desktop-icons ${hostId === "macm4" ? "right-aligned" : ""}`}>
            <button
              type="button"
              className="rdc-desk-icon"
              onClick={onToggleStartMenu}
              title={c.openAppTitle}
            >
              <span className="rdc-desk-glyph"><Folder size={14} /></span>
              <span>workspace</span>
            </button>
            <button
              type="button"
              className="rdc-desk-icon"
              onClick={onToggleTaskMgr}
              title={hostId === "win5090" ? c.openTaskMgrTitle : c.openActivityMonTitle}
            >
              <span className="rdc-desk-glyph"><Activity size={14} /></span>
              <span>{hostId === "win5090" ? "PerfMon" : "Monitor"}</span>
            </button>
          </div>
        )}

        <div
          className={`rdc-app-window ${hostId === "macm4" ? "mac-light" : "win-dark"}`}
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
                <FileCode2 size={11} color="#60a5fa" />
                {!compact && <span>Visual Studio Code</span>}
              </div>
            )}
            <span className="rdc-win-title-text mono">
              {compact ? snippet.file : `${snippet.file} — ${snippet.branch}`}
            </span>
            <span className="rdc-win-chroma-tag mono">
              {chroma444 ? "4:4:4" : "4:2:0"}
            </span>
          </div>

          <div className="rdc-win-body">
            {!compact && (
              <div className="rdc-win-explorer">
                <div className="rdc-exp-heading">WORKSPACE</div>
                <div className="rdc-exp-item active mono">{snippet.file}</div>
                <div className="rdc-exp-item mono">{hostId === "win5090" ? "crypto.rs" : "QuicBridge.swift"}</div>
                <div className="rdc-exp-item mono">{hostId === "win5090" ? "lib.rs" : "ControlSheet.swift"}</div>
              </div>
            )}

            <div className="rdc-code-pane">
              <div className="rdc-code-lines mono">
                {visibleLines.map((row) => (
                  <div key={row.num} className="rdc-code-row">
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
              <div className="rdc-terminal-bar mono">
                <Terminal size={compact ? 9 : 11} />
                <span>
                  {typedCommand
                    ? `> ${typedCommand}▌`
                    : snippet.terminal}
                </span>
              </div>
            </div>
          </div>
        </div>

        {startMenuOpen && (
          <div
            className={`rdc-overlay-panel rdc-start-panel ${hostId === "macm4" ? "mac-light" : "win-dark"}`}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="rdc-overlay-search">
              <Search size={12} />
              <span>{hostId === "win5090" ? c.searchWin : c.searchMac}</span>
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
          </div>
        )}

        {taskMgrOpen && (
          <div
            className={`rdc-overlay-panel rdc-taskmgr-panel ${hostId === "macm4" ? "mac-light" : "win-dark"}`}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="rdc-taskmgr-head">
              <strong>{hostId === "win5090" ? c.taskMgrTitle : c.activityMonTitle}</strong>
              {onToggleTaskMgr && (
                <button type="button" className="rdc-overlay-close" onClick={onToggleTaskMgr} aria-label="Close">
                  <X size={11} />
                </button>
              )}
            </div>
            <div className="rdc-taskmgr-stats mono">
              <span>{hostId === "win5090" ? "GPU RTX 5090 · 14%" : "GPU Apple M4 · 11%"}</span>
              <span style={{ color: "var(--green)" }}>{fps}Hz · P2P Direct</span>
            </div>
            <div className="rdc-taskmgr-rows mono">
              <div><span>fastdesk-sidecar</span><span>18.2 MB</span></div>
              <div><span>{hostId === "win5090" ? "apollo-host.exe" : "screencapture-host"}</span><span>54.8 MB</span></div>
              <div><span>rust-analyzer</span><span>368.0 MB</span></div>
            </div>
          </div>
        )}

        {hostId === "win5090" ? (
          <div className="rdc-win-taskbar">
            <div className="rdc-taskbar-icons">
              <button
                type="button"
                className={`rdc-tb-btn ${startMenuOpen ? "active" : ""}`}
                onClick={onToggleStartMenu}
                title={c.startMenuTooltip}
              >
                <WinLogoFour />
              </button>
              <button type="button" className="rdc-tb-btn active" title={c.editorTooltip}>
                <FileCode2 size={compact ? 10 : 12} />
              </button>
              <button
                type="button"
                className={`rdc-tb-btn ${taskMgrOpen ? "active" : ""}`}
                onClick={onToggleTaskMgr}
                title={c.openTaskMgrTitle}
              >
                <Activity size={compact ? 10 : 12} />
              </button>
            </div>
            <div className="rdc-taskbar-tray mono">
              {!compact && <span>{chroma444 ? "4:4:4 10bit" : "4:2:0 8bit"}</span>}
              <Wifi size={compact ? 9 : 11} />
              <Volume2 size={compact ? 9 : 11} />
              <span>01:08</span>
            </div>
          </div>
        ) : (
          <div className="rdc-mac-dock">
            <button type="button" className="rdc-dock-item" onClick={onToggleStartMenu} title={c.spotlightTooltip}>
              <Folder size={compact ? 10 : 13} />
            </button>
            <button type="button" className="rdc-dock-item active" title={c.editorTooltip}>
              <FileCode2 size={compact ? 10 : 13} />
            </button>
            <button type="button" className="rdc-dock-item" title={c.terminalTooltip}>
              <Terminal size={compact ? 10 : 13} />
            </button>
            <button
              type="button"
              className={`rdc-dock-item ${taskMgrOpen ? "active" : ""}`}
              onClick={onToggleTaskMgr}
              title={c.openActivityMonTitle}
            >
              <Activity size={compact ? 10 : 13} />
            </button>
          </div>
        )}
      </div>

      {privacyScreen && (
        <div className="rdc-privacy-veil">
          <div className="rdc-privacy-card">
            <EyeOff size={18} />
            <strong>{c.privacyHeading}</strong>
            <span>{c.privacySub}</span>
            {onDisablePrivacy && (
              <button type="button" className="rdc-privacy-restore" onClick={onDisablePrivacy}>
                <CheckCircle2 size={12} />
                <span>{c.privacyRestore}</span>
              </button>
            )}
          </div>
        </div>
      )}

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
