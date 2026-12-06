import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Shield,
  Monitor,
  X,
  Plus,
  MicOff,
  Mic,
  SlidersHorizontal,
  ChevronRight,
  ArrowLeftRight,
  Image,
  AppWindow,
  Volume2,
  Gamepad2,
  Wrench,
  LayoutGrid,
  Maximize2,
  LogOut,
  Check,
} from "lucide-react";
import type { KeymapMode, MouseMode, StreamTelemetry } from "./types";

type SubmenuKey =
  | null
  | "screen"
  | "quality"
  | "window"
  | "audio"
  | "security"
  | "peripheral"
  | "tools"
  | "more";

function formatDuration(totalSecs: number): string {
  const h = Math.floor(totalSecs / 3600);
  const m = Math.floor((totalSecs % 3600) / 60);
  const s = totalSecs % 60;
  return [h, m, s].map((v) => String(v).padStart(2, "0")).join(":");
}

function SignalBarsIcon() {
  return (
    <svg width="14" height="12" viewBox="0 0 14 12" fill="#22c55e">
      <rect x="1" y="8" width="2.2" height="3.5" rx="0.8" />
      <rect x="4.5" y="5.8" width="2.2" height="5.7" rx="0.8" />
      <rect x="8" y="3.5" width="2.2" height="8" rx="0.8" />
      <rect x="11.5" y="1" width="2.2" height="10.5" rx="0.8" />
    </svg>
  );
}

export default function OrbView() {
  const [menuOpen, setMenuOpen] = useState(false);
  const [submenu, setSubmenu] = useState<SubmenuKey>(null);
  const [tel, setTel] = useState<StreamTelemetry | null>(null);

  const [screenLabel, setScreenLabel] = useState("虚拟屏 1");
  const [chroma444, setChroma444] = useState(true);
  const [virtualDisplay, setVirtualDisplay] = useState(true);
  const [privacyScreen, setPrivacyScreen] = useState(false);
  const [showHud, setShowHud] = useState(true);
  const [muted, setMuted] = useState(false);
  const [mouseMode, setMouseMode] = useState<MouseMode>("free_absolute");
  const [keymapMode, setKeymapMode] = useState<KeymapMode>("office_smart");

  const dragOrigin = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    const t = setInterval(async () => {
      try {
        const res = await invoke<StreamTelemetry>("get_stream_telemetry");
        setTel(res);
      } catch {
        // ignore
      }
    }, 250);
    return () => clearInterval(t);
  }, []);

  async function setControlCenter(open: boolean) {
    setMenuOpen(open);
    if (!open) setSubmenu(null);
    await invoke("set_orb_expanded", {
      expanded: open,
      width: 0,
      height: open ? 470 : 40,
    });
  }

  async function pushOptions(patch: {
    chroma444?: boolean;
    virtualDisplay?: boolean;
    privacyScreen?: boolean;
    showHud?: boolean;
    audioMuted?: boolean;
    mouseMode?: MouseMode;
    keymapMode?: KeymapMode;
  }) {
    const nextChroma = patch.chroma444 ?? chroma444;
    const nextV = patch.virtualDisplay ?? virtualDisplay;
    const nextP = patch.privacyScreen ?? privacyScreen;
    const nextHud = patch.showHud ?? showHud;
    const nextMuted = patch.audioMuted ?? muted;
    const nextM = patch.mouseMode ?? mouseMode;
    const nextK = patch.keymapMode ?? keymapMode;
    setChroma444(nextChroma);
    setVirtualDisplay(nextV);
    setPrivacyScreen(nextP);
    setShowHud(nextHud);
    setMuted(nextMuted);
    setMouseMode(nextM);
    setKeymapMode(nextK);
    await invoke("update_stream_options", {
      keymapMode: nextK,
      mouseMode: nextM,
      privacyScreen: nextP,
      virtualDisplay: nextV,
      chroma444: nextChroma,
      showHud: nextHud,
      audioMuted: nextMuted,
    });
  }

  function cycleScreen() {
    const order = ["虚拟屏 1", "物理屏 1", "物理屏 2"];
    const next = order[(order.indexOf(screenLabel) + 1) % order.length];
    setScreenLabel(next);
    pushOptions({ virtualDisplay: next.startsWith("虚拟屏") });
  }

  async function disconnect() {
    setMenuOpen(false);
    setSubmenu(null);
    await invoke("close_stream_window");
  }

  // Native window drag via the empty region of the 40px top bar
  function onDragStart(e: React.MouseEvent) {
    if (e.button !== 0) return;
    dragOrigin.current = { x: e.screenX, y: e.screenY };
    const onMove = (ev: MouseEvent) => {
      if (!dragOrigin.current) return;
      const dx = ev.screenX - dragOrigin.current.x;
      const dy = ev.screenY - dragOrigin.current.y;
      if (dx !== 0 || dy !== 0) {
        dragOrigin.current = { x: ev.screenX, y: ev.screenY };
        invoke("move_stream_window", { dx, dy });
      }
    };
    const onUp = () => {
      dragOrigin.current = null;
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  return (
    <div className="stream-overlay-root">
      {/* Top 40px Chrome Bar (Screenshot 2 exact structure) */}
      <div className="stream-topbar">
        <div className="topbar-left">
          <span className="topbar-host">{tel?.host_name || "LAPTOP-ROG"}</span>
          <button
            className={`topbar-shield ${privacyScreen ? "active" : ""}`}
            title={privacyScreen ? "隐私屏已开启" : "开启隐私屏"}
            onClick={() => pushOptions({ privacyScreen: !privacyScreen })}
          >
            <Shield size={14} strokeWidth={1.8} />
          </button>

          <div className="topbar-tab">
            <span className="topbar-tab-label">
              <Monitor size={13.5} strokeWidth={1.8} />
              <span>{screenLabel}</span>
            </span>
            <button
              className="topbar-icon-btn"
              style={{ width: 18, height: 18 }}
              title="退出远控"
              onClick={disconnect}
            >
              <X size={12} />
            </button>
          </div>

          <button
            className="topbar-icon-btn"
            title="切换屏幕"
            onClick={cycleScreen}
          >
            <Plus size={15} />
          </button>

          <div className="topbar-timer">
            <SignalBarsIcon />
            <span>{formatDuration(tel?.elapsed_secs ?? 0)}</span>
          </div>
        </div>

        <div className="topbar-drag-fill" onMouseDown={onDragStart}>
          {tel?.last_shortcut && (
            <span className="topbar-shortcut-flash">{tel.last_shortcut}</span>
          )}
        </div>

        <div className="topbar-right">
          <button
            className="topbar-icon-btn"
            title={muted ? "取消远端声音静音" : "静音远端声音"}
            onClick={() => pushOptions({ audioMuted: !muted })}
          >
            {muted ? <MicOff size={15} /> : <Mic size={15} />}
          </button>

          <button
            className={`topbar-cc-btn ${menuOpen ? "open" : ""}`}
            onClick={() => setControlCenter(!menuOpen)}
          >
            <SlidersHorizontal size={13.5} />
            <span>控制中心</span>
          </button>
        </div>
      </div>

      {/* Frosted Glass Dropdown Control Center Menu */}
      {menuOpen && (
        <div className="cc-backdrop" onClick={() => setControlCenter(false)}>
          <div className="cc-menu-wrap" onClick={(e) => e.stopPropagation()}>
            {/* Left Cascading Submenu */}
            {submenu === "screen" && (
              <div className="cc-submenu" key="screen">
                {["虚拟屏 1", "物理屏 1", "物理屏 2"].map((s) => (
                  <button
                    key={s}
                    className="cc-item"
                    onClick={() => {
                      setScreenLabel(s);
                      pushOptions({ virtualDisplay: s.startsWith("虚拟屏") });
                      setControlCenter(false);
                    }}
                  >
                    <span>{s === "虚拟屏 1" ? "虚拟屏 1 (自适应超级屏)" : s}</span>
                    {screenLabel === s && <Check size={13.5} color="#1a1b1e" />}
                  </button>
                ))}
              </div>
            )}

            {submenu === "quality" && (
              <div className="cc-submenu" key="quality">
                <button
                  className="cc-item"
                  onClick={() => pushOptions({ chroma444: true })}
                >
                  <span>真彩 4:4:4 (10-bit · 120Hz)</span>
                  {chroma444 && <Check size={13.5} color="#1a1b1e" />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushOptions({ chroma444: false })}
                >
                  <span>流畅 4:2:0 (低带宽)</span>
                  {!chroma444 && <Check size={13.5} color="#1a1b1e" />}
                </button>
              </div>
            )}

            {submenu === "window" && (
              <div className="cc-submenu" key="window">
                <button
                  className="cc-item"
                  onClick={() => pushOptions({ mouseMode: "free_absolute" })}
                >
                  <span>自由鼠标（移出不锁死）</span>
                  {mouseMode === "free_absolute" && <Check size={13.5} color="#1a1b1e" />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushOptions({ mouseMode: "locked_relative" })}
                >
                  <span>相对锁定（3D 游戏）</span>
                  {mouseMode === "locked_relative" && <Check size={13.5} color="#1a1b1e" />}
                </button>
              </div>
            )}

            {submenu === "audio" && (
              <div className="cc-submenu" key="audio">
                <button className="cc-item" onClick={() => pushOptions({ audioMuted: !muted })}>
                  <span>远端声音静音</span>
                  {muted && <Check size={13.5} color="#1a1b1e" />}
                </button>
              </div>
            )}

            {submenu === "security" && (
              <div className="cc-submenu" key="security">
                <button
                  className="cc-item"
                  onClick={() => pushOptions({ privacyScreen: !privacyScreen })}
                >
                  <span>隐私屏（熄灭被控物理屏）</span>
                  {privacyScreen && <Check size={13.5} color="#1a1b1e" />}
                </button>
              </div>
            )}

            {submenu === "peripheral" && (
              <div className="cc-submenu" key="peripheral">
                <button
                  className="cc-item"
                  onClick={() => pushOptions({ keymapMode: "office_smart" })}
                >
                  <span>办公键位 (Cmd↔Ctrl)</span>
                  {keymapMode === "office_smart" && <Check size={13.5} color="#1a1b1e" />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushOptions({ keymapMode: "passthrough" })}
                >
                  <span>物理键位直通</span>
                  {keymapMode === "passthrough" && <Check size={13.5} color="#1a1b1e" />}
                </button>
              </div>
            )}

            {submenu === "tools" && (
              <div className="cc-submenu" key="tools">
                <button
                  className="cc-item"
                  onClick={() => pushOptions({ showHud: !showHud })}
                >
                  <span>右下角性能浮窗 (HUD)</span>
                  {showHud && <Check size={13.5} color="#1a1b1e" />}
                </button>
              </div>
            )}

            {submenu === "more" && (
              <div className="cc-submenu" key="more">
                <button className="cc-item" onClick={() => setControlCenter(false)}>
                  <span>双向图文剪贴板</span>
                  <Check size={13.5} color="#1a1b1e" />
                </button>
              </div>
            )}

            {/* Main Frosted Glass Control Center Menu (exact Screenshot 2 items) */}
            <div className="cc-menu">
              <button
                className={`cc-item ${submenu === "screen" ? "active" : ""}`}
                onMouseEnter={() => setSubmenu("screen")}
                onClick={() => setSubmenu("screen")}
              >
                <span className="cc-item-left">
                  <Monitor size={14.5} strokeWidth={1.7} />
                  <span>{screenLabel}</span>
                </span>
                <ChevronRight size={14} color="#71717a" />
              </button>

              <button
                className="cc-item"
                onMouseEnter={() => setSubmenu(null)}
                onClick={() => {
                  cycleScreen();
                  setControlCenter(false);
                }}
              >
                <span className="cc-item-left">
                  <ArrowLeftRight size={14.5} strokeWidth={1.7} />
                  <span>切换下一个屏幕</span>
                </span>
                <span className="cc-hint">⌥⌘N</span>
              </button>

              <div className="cc-divider" />

              <button
                className={`cc-item ${submenu === "quality" ? "active" : ""}`}
                onMouseEnter={() => setSubmenu("quality")}
                onClick={() => setSubmenu("quality")}
              >
                <span className="cc-item-left">
                  <Image size={14.5} strokeWidth={1.7} />
                  <span>画质</span>
                </span>
                <ChevronRight size={14} color="#71717a" />
              </button>

              <button
                className={`cc-item ${submenu === "window" ? "active" : ""}`}
                onMouseEnter={() => setSubmenu("window")}
                onClick={() => setSubmenu("window")}
              >
                <span className="cc-item-left">
                  <AppWindow size={14.5} strokeWidth={1.7} />
                  <span>窗口</span>
                </span>
                <ChevronRight size={14} color="#71717a" />
              </button>

              <button
                className={`cc-item ${submenu === "audio" ? "active" : ""}`}
                onMouseEnter={() => setSubmenu("audio")}
                onClick={() => setSubmenu("audio")}
              >
                <span className="cc-item-left">
                  <Volume2 size={14.5} strokeWidth={1.7} />
                  <span>声音</span>
                </span>
                <ChevronRight size={14} color="#71717a" />
              </button>

              <button
                className={`cc-item ${submenu === "security" ? "active" : ""}`}
                onMouseEnter={() => setSubmenu("security")}
                onClick={() => setSubmenu("security")}
              >
                <span className="cc-item-left">
                  <Shield size={14.5} strokeWidth={1.7} />
                  <span>安全</span>
                </span>
                <ChevronRight size={14} color="#71717a" />
              </button>

              <button
                className={`cc-item ${submenu === "peripheral" ? "active" : ""}`}
                onMouseEnter={() => setSubmenu("peripheral")}
                onClick={() => setSubmenu("peripheral")}
              >
                <span className="cc-item-left">
                  <Gamepad2 size={14.5} strokeWidth={1.7} />
                  <span>外设</span>
                </span>
                <ChevronRight size={14} color="#71717a" />
              </button>

              <button
                className={`cc-item ${submenu === "tools" ? "active" : ""}`}
                onMouseEnter={() => setSubmenu("tools")}
                onClick={() => setSubmenu("tools")}
              >
                <span className="cc-item-left">
                  <Wrench size={14.5} strokeWidth={1.7} />
                  <span>工具</span>
                </span>
                <ChevronRight size={14} color="#71717a" />
              </button>

              <button
                className={`cc-item ${submenu === "more" ? "active" : ""}`}
                onMouseEnter={() => setSubmenu("more")}
                onClick={() => setSubmenu("more")}
              >
                <span className="cc-item-left">
                  <LayoutGrid size={14.5} strokeWidth={1.7} />
                  <span>更多</span>
                </span>
                <ChevronRight size={14} color="#71717a" />
              </button>

              <div className="cc-divider" />

              <button
                className="cc-item"
                onMouseEnter={() => setSubmenu(null)}
                onClick={async () => {
                  await setControlCenter(false);
                  await invoke("toggle_fullscreen");
                }}
              >
                <span className="cc-item-left">
                  <Maximize2 size={14.5} strokeWidth={1.7} />
                  <span>进入全屏</span>
                </span>
                <span className="cc-hint">🌐F</span>
              </button>

              <div className="cc-divider" />

              <button
                className="cc-item danger"
                onMouseEnter={() => setSubmenu(null)}
                onClick={disconnect}
              >
                <span className="cc-item-left">
                  <LogOut size={14.5} strokeWidth={1.8} />
                  <span>退出远控</span>
                </span>
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
