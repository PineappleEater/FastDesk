import { useRef, useState } from "react";
import {
  ChevronDown,
  ChevronUp,
  ClipboardList,
  FolderOpen,
  Keyboard,
  SlidersHorizontal,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import type { PeerDevice, StreamOptions } from "../types";

interface StreamSimulatorViewProps {
  peer: PeerDevice;
  options: StreamOptions;
  onChangeOptions: (next: StreamOptions) => void;
  onDisconnect: () => void;
  onOpenControlCenter: () => void;
  onOpenFiles: () => void;
  onOpenClipboard: () => void;
  onShortcutAction: (name: string) => void;
  taskMgrOpen: boolean;
  startMenuOpen: boolean;
  lastEventLabel: string;
}

export function StreamSimulatorView({
  peer,
  options,
  onChangeOptions,
  onDisconnect,
  onOpenControlCenter,
  onOpenFiles,
  onOpenClipboard,
  onShortcutAction,
  taskMgrOpen,
  startMenuOpen,
  lastEventLabel,
}: StreamSimulatorViewProps) {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const [hudVisible, setHudVisible] = useState(true);
  const [kbdVisible, setKbdVisible] = useState(false);

  const [cursorPct, setCursorPct] = useState({ x: 52, y: 44 });
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [scrollLine, setScrollLine] = useState(0);
  const [telPos, setTelPos] = useState({ x: 54, y: 50 });

  const [stickyCtrl, setStickyCtrl] = useState(false);
  const [stickyAlt, setStickyAlt] = useState(false);
  const [stickyWin, setStickyWin] = useState(false);

  const dragState = useRef<{
    active: boolean;
    lastX: number;
    lastY: number;
    startX: number;
    startY: number;
    moved: boolean;
  }>({ active: false, lastX: 0, lastY: 0, startX: 0, startY: 0, moved: false });

  function clamp(v: number, lo: number, hi: number): number {
    return Math.max(lo, Math.min(hi, v));
  }

  function handlePointerDown(e: React.PointerEvent<HTMLDivElement>) {
    const rect = stageRef.current?.getBoundingClientRect();
    if (!rect) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragState.current = {
      active: true,
      lastX: e.clientX,
      lastY: e.clientY,
      startX: e.clientX,
      startY: e.clientY,
      moved: false,
    };
    if (options.touchMode === "direct") {
      const cx = rect.width / 2;
      const cy = rect.height / 2;
      const lx = e.clientX - rect.left;
      const ly = e.clientY - rect.top;
      const ux = cx + (lx - pan.x - cx) / zoom;
      const uy = cy + (ly - pan.y - cy) / zoom;
      setCursorPct({
        x: clamp((ux / rect.width) * 100, 1, 99),
        y: clamp((uy / rect.height) * 100, 1, 99),
      });
    }
  }

  function handlePointerMove(e: React.PointerEvent<HTMLDivElement>) {
    if (!dragState.current.active) return;
    const rect = stageRef.current?.getBoundingClientRect();
    if (!rect) return;
    const dx = e.clientX - dragState.current.lastX;
    const dy = e.clientY - dragState.current.lastY;
    dragState.current.lastX = e.clientX;
    dragState.current.lastY = e.clientY;
    if (Math.hypot(e.clientX - dragState.current.startX, e.clientY - dragState.current.startY) > 4) {
      dragState.current.moved = true;
    }

    if (options.touchMode === "trackpad") {
      const pctDx = ((dx * 1.45) / rect.width) * 100;
      const pctDy = ((dy * 1.45) / rect.height) * 100;
      setCursorPct((cur) => ({
        x: clamp(cur.x + pctDx, 1, 99),
        y: clamp(cur.y + pctDy, 1, 99),
      }));
      if (options.dragLock) {
        setTelPos((p) => ({
          x: clamp(p.x + pctDx, 8, 66),
          y: clamp(p.y + pctDy, 14, 72),
        }));
      }
    } else {
      if (zoom > 1.01 && e.shiftKey) {
        setPan((p) => ({
          x: clamp(p.x + dx, -180, 180),
          y: clamp(p.y + dy, -180, 180),
        }));
      } else {
        const cx = rect.width / 2;
        const cy = rect.height / 2;
        const lx = e.clientX - rect.left;
        const ly = e.clientY - rect.top;
        const ux = cx + (lx - pan.x - cx) / zoom;
        const uy = cy + (ly - pan.y - cy) / zoom;
        setCursorPct({
          x: clamp((ux / rect.width) * 100, 1, 99),
          y: clamp((uy / rect.height) * 100, 1, 99),
        });
      }
    }
  }

  function handlePointerUp(e: React.PointerEvent<HTMLDivElement>) {
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    dragState.current.active = false;
  }

  function handleWheel(e: React.WheelEvent<HTMLDivElement>) {
    if (e.ctrlKey || e.metaKey) {
      const nextZ = clamp(zoom + (e.deltaY < 0 ? 0.25 : -0.25), 1, 3);
      setZoom(nextZ);
      if (nextZ <= 1.01) setPan({ x: 0, y: 0 });
      return;
    }
    setScrollLine((s) => clamp(s + (e.deltaY > 0 ? 1 : -1), 0, 5));
  }

  const codeLines = [
    "pub const FASTDESK_ALPN: &[u8] = b\"fastdesk/tunnel/1\";",
    "let keys = WorkspaceKeys::from_passphrase(passphrase)?;",
    "let frame = keys.build_tunnel_auth_frame(&cli, &host, now);",
    "send.write_all(&frame).await?; // 42B Stream #0",
    "let tcp_hdr = [0xFD, 0x01, port_hi, port_lo];",
    "conn.send_datagram(encode_udp_frame(1, 27998, nalu))?;",
    "// HEVC 10-bit 4:4:4 · VideoToolbox / MediaCodec",
    "// Zero-Knowledge Blinded Rendezvous active",
  ];

  const [resW, resH] = options.resolution.split("×").map(Number);
  const remotePxX = Math.round(((cursorPct.x / 100) * (resW || 2560)));
  const remotePxY = Math.round(((cursorPct.y / 100) * (resH || 1600)));

  return (
    <div className="stream-root">
      {/* Top Floating HUD */}
      {hudVisible ? (
        <div className="stream-top-hud">
          <button className="hud-icon-btn" onClick={onDisconnect} title="断开连接">
            <X size={14} />
          </button>
          <div style={{ flex: 1, minWidth: 0 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 6, fontSize: 11, fontWeight: 600 }}>
              <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", minWidth: 0 }}>
                {peer.hostname}
              </span>
              <span
                className="hud-link-badge"
                style={{
                  fontSize: 9,
                  padding: "1px 6px",
                  borderRadius: 999,
                  background: peer.link_mode === "relay" ? "#d97706" : "#16a34a",
                  color: "#fff",
                  flexShrink: 0,
                }}
              >
                {peer.link_mode === "relay" ? "加密中继" : "P2P 直连"}{peer.rtt_ms != null ? ` ${peer.rtt_ms}ms` : ""}
              </span>
            </div>
            <div className="mono hud-sub-meta" style={{ fontSize: 9.5, opacity: 0.72, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
              {options.resolution} · {options.fps}Hz · {options.chroma444 ? "4:4:4 10-bit" : "4:2:0"}
            </div>
          </div>

          <button
            className="hud-icon-btn"
            title="放大画面"
            onClick={() => setZoom((z) => clamp(Number((z + 0.5).toFixed(1)), 1, 3))}
          >
            <ZoomIn size={13} />
          </button>
          {zoom > 1.02 && (
            <button
              className="hud-icon-btn"
              title="重置缩放"
              onClick={() => {
                setZoom(1);
                setPan({ x: 0, y: 0 });
              }}
            >
              <ZoomOut size={13} />
            </button>
          )}
          <button className="hud-icon-btn" onClick={onOpenFiles} title="文件传输">
            <FolderOpen size={13} />
          </button>
          <button className="hud-icon-btn" onClick={onOpenClipboard} title="剪贴板">
            <ClipboardList size={13} />
          </button>
          <button className="hud-icon-btn accent" onClick={onOpenControlCenter} title="控制中心">
            <SlidersHorizontal size={13} />
          </button>
          <button className="hud-icon-btn" onClick={() => setHudVisible(false)} title="收起 HUD">
            <ChevronUp size={13} />
          </button>
        </div>
      ) : (
        <button
          className="hud-icon-btn"
          style={{ position: "absolute", top: 10, right: 12, zIndex: 30, background: "rgba(20,22,28,0.8)" }}
          onClick={() => setHudVisible(true)}
        >
          <ChevronDown size={14} />
        </button>
      )}

      {/* Interactive Simulated Remote Desktop Canvas */}
      <div
        ref={stageRef}
        className="stream-canvas-area"
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        onWheel={handleWheel}
      >
        <div
          className="remote-desktop-stage"
          style={{
            transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
            background: "linear-gradient(180deg, #131b2b 0%, #0f141e 100%)",
          }}
        >
          {/* Simulated Remote VS Code Window */}
          <div
            style={{
              position: "absolute",
              left: "6%",
              top: "14%",
              width: "68%",
              height: "52%",
              background: "#181c24",
              border: "1px solid #2d3544",
              borderRadius: 8,
              overflow: "hidden",
              boxShadow: "0 12px 28px rgba(0,0,0,0.45)",
            }}
          >
            <div
              style={{
                height: 22,
                background: "#202530",
                borderBottom: "1px solid #2b3240",
                padding: "0 8px",
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                fontSize: 9.5,
                color: "#cbd5e1",
              }}
            >
              <span>tunnel.rs — FastDesk Mobile Core</span>
              <span className="mono" style={{ opacity: 0.6 }}>UTF-8</span>
            </div>
            <div className="mono" style={{ padding: "8px 10px", fontSize: 9.5, lineHeight: 1.65, color: "#cbd5e1" }}>
              {codeLines.slice(scrollLine, scrollLine + 6).map((line, i) => (
                <div key={i} style={{ display: "flex", gap: 8, whiteSpace: "nowrap", overflow: "hidden" }}>
                  <span style={{ color: "#64748b", width: 14, textAlign: "right" }}>{scrollLine + i + 1}</span>
                  <span style={{ color: line.startsWith("//") ? "#6ee7b7" : "#93c5fd" }}>{line}</span>
                </div>
              ))}
            </div>
          </div>

          {/* Draggable Telemetry / Sidecar Window */}
          <div
            style={{
              position: "absolute",
              left: `${telPos.x}%`,
              top: `${telPos.y}%`,
              width: "40%",
              background: "#1e222c",
              border: "1px solid #333b4d",
              borderRadius: 8,
              padding: 8,
              color: "#e2e8f0",
              boxShadow: "0 10px 24px rgba(0,0,0,0.45)",
            }}
          >
            <div style={{ fontSize: 9.5, fontWeight: 700, color: "#60a5fa", marginBottom: 4 }}>
              Sidecar Telemetry
            </div>
            <div className="mono" style={{ fontSize: 9, lineHeight: 1.5, color: "#cbd5e1" }}>
              <div>Cursor: ({remotePxX}, {remotePxY})</div>
              <div>Mode: {options.touchMode === "trackpad" ? "Trackpad Rel" : "Direct Touch"}</div>
              <div>Zoom: {zoom.toFixed(1)}× · DPI: {options.dpiPercent}%</div>
              <div>Event: {lastEventLabel}</div>
            </div>
          </div>

          {/* Task Manager Overlay (triggered by 任务管理器 or Ctrl+Alt+Del) */}
          {taskMgrOpen && (
            <div
              style={{
                position: "absolute",
                left: "18%",
                top: "22%",
                width: "64%",
                background: "#20242d",
                border: "1px solid #475569",
                borderRadius: 8,
                padding: 10,
                color: "#f1f5f9",
                boxShadow: "0 16px 36px rgba(0,0,0,0.6)",
              }}
            >
              <div style={{ display: "flex", justifyContent: "space-between", fontSize: 10, fontWeight: 700, marginBottom: 6 }}>
                <span>Windows 任务管理器</span>
                <span style={{ color: "#22c55e" }}>GPU 14% · NVENC 4:4:4</span>
              </div>
              <div className="mono" style={{ fontSize: 9, color: "#cbd5e1", lineHeight: 1.6 }}>
                <div>fastdesk-sidecar.exe · 18.2 MB</div>
                <div>apollo-stream-host.exe · 64.0 MB</div>
                <div>rust-analyzer.exe · 412.5 MB</div>
              </div>
            </div>
          )}

          {/* Start Menu Overlay (triggered by Win key) */}
          {startMenuOpen && (
            <div
              style={{
                position: "absolute",
                left: "8%",
                bottom: 34,
                width: "46%",
                background: "rgba(30, 34, 44, 0.95)",
                border: "1px solid rgba(255,255,255,0.16)",
                borderRadius: 10,
                padding: 10,
                color: "#f8fafc",
                fontSize: 10,
              }}
            >
              <div style={{ fontWeight: 600, marginBottom: 6 }}>已固定应用</div>
              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 6, opacity: 0.88 }}>
                <span>Terminal</span>
                <span>VS Code</span>
                <span>Explorer</span>
                <span>FastDesk</span>
              </div>
            </div>
          )}

          {/* Taskbar */}
          <div
            style={{
              position: "absolute",
              left: 0,
              right: 0,
              bottom: 0,
              height: 26,
              background: "rgba(15, 18, 25, 0.9)",
              borderTop: "1px solid rgba(255,255,255,0.08)",
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              padding: "0 10px",
              color: "#cbd5e1",
              fontSize: 9.5,
            }}
          >
            <span>⊞ 开始</span>
            <span className="mono">
              {options.privacyScreen ? "防窥已开启" : "物理屏"} · {options.touchMode === "trackpad" ? "滑动移动指针" : "直触点击坐标"}
            </span>
          </div>

          {options.privacyScreen && <div className="remote-privacy-veil" />}

          {/* Simulated Remote Mouse Cursor */}
          <svg
            className="remote-cursor"
            style={{ left: `${cursorPct.x}%`, top: `${cursorPct.y}%` }}
            viewBox="0 0 18 18"
          >
            <path
              d="M2 1.5L15 8.5L9 10.2L6.8 16L2 1.5Z"
              fill={options.dragLock ? "#3b82f6" : "#ffffff"}
              stroke="#111827"
              strokeWidth="1.4"
            />
          </svg>
        </div>
      </div>

      {/* Bottom Touch Mode Pill + Clickable Keyboard & Shortcut Bar */}
      <div className="stream-bottom-stack">
        <div className="touch-mode-pill">
          <button
            className={`touch-pill-btn ${kbdVisible ? "active" : ""}`}
            onClick={() => setKbdVisible((k) => !k)}
            title="点击打开/收起键盘"
          >
            <Keyboard size={12} style={{ marginRight: 4, verticalAlign: -2 }} />
            键盘
          </button>
          <button
            className={`touch-pill-btn ${options.touchMode === "trackpad" ? "active" : ""}`}
            onClick={() =>
              onChangeOptions({
                ...options,
                touchMode: options.touchMode === "direct" ? "trackpad" : "direct",
                dragLock: options.touchMode === "direct" ? options.dragLock : false,
              })
            }
          >
            {options.touchMode === "direct" ? "触摸控制" : "触控板鼠标"}
          </button>
          {options.touchMode === "trackpad" && (
            <button
              className={`touch-pill-btn ${options.dragLock ? "active" : ""}`}
              onClick={() => onChangeOptions({ ...options, dragLock: !options.dragLock })}
            >
              拖拽
            </button>
          )}
        </div>

        {kbdVisible && (
          <div className="kbd-bar">
            <button className={`kbd-chip ${stickyCtrl ? "active" : ""}`} onClick={() => setStickyCtrl((v) => !v)}>
              Ctrl
            </button>
            <button className={`kbd-chip ${stickyAlt ? "active" : ""}`} onClick={() => setStickyAlt((v) => !v)}>
              Alt
            </button>
            <button
              className={`kbd-chip ${stickyWin ? "active" : ""}`}
              onClick={() => setStickyWin((v) => !v)}
            >
              Win
            </button>
            <button className="kbd-chip" onClick={() => onShortcutAction("win")}>⊞ 开始</button>
            <button className="kbd-chip" onClick={() => onShortcutAction("esc")}>Esc</button>
            <button className="kbd-chip" onClick={() => onShortcutAction("tab")}>Tab</button>
            <button className="kbd-chip" onClick={() => onShortcutAction("del")}>Del</button>
            <button className="kbd-chip" onClick={() => onShortcutAction("copy")}>复制</button>
            <button className="kbd-chip" onClick={() => onShortcutAction("paste")}>粘贴</button>
            <button className="kbd-chip" onClick={() => onShortcutAction("taskmgr")}>任务管理器</button>
          </div>
        )}
      </div>
    </div>
  );
}
