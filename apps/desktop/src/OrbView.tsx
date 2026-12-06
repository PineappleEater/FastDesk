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
  Maximize2,
  Minimize2,
  LogOut,
  Check,
  Eye,
  Camera,
  Lock,
} from "lucide-react";
import type { KeymapMode, MouseMode, ScaleMode, StreamTelemetry } from "./types";

type SubmenuKey =
  | null
  | "screen"
  | "quality"
  | "window"
  | "audio"
  | "security"
  | "peripheral"
  | "tools";

const SUBMENU_HEIGHT: Record<Exclude<SubmenuKey, null>, number> = {
  screen: 256,
  quality: 420,
  window: 340,
  audio: 112,
  security: 146,
  peripheral: 204,
  tools: 208,
};

function formatDuration(totalSecs: number): string {
  const h = Math.floor(totalSecs / 3600);
  const m = Math.floor((totalSecs % 3600) / 60);
  const s = totalSecs % 60;
  return [h, m, s].map((v) => String(v).padStart(2, "0")).join(":");
}

function SignalBarsIcon() {
  return (
    <svg width="13" height="11" viewBox="0 0 14 12" fill="var(--green)">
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
  const [submenuTop, setSubmenuTop] = useState(0);
  const [tel, setTel] = useState<StreamTelemetry | null>(null);
  const [notice, setNotice] = useState("");
  const [reconfiguring, setReconfiguring] = useState(false);

  const [screenLabel, setScreenLabel] = useState("虚拟屏 1");
  const [resKey, setResKey] = useState<string>("2560x1600");
  const [fps, setFps] = useState<number>(120);
  const [bitrateKbps, setBitrateKbps] = useState<number>(0); // 0 = auto
  const [chroma444, setChroma444] = useState(true);
  const [virtualDisplay, setVirtualDisplay] = useState(true);

  const [scaleMode, setScaleMode] = useState<ScaleMode>("fit");
  const [fsPinTopbar, setFsPinTopbar] = useState(false);
  const [alwaysOnTop, setAlwaysOnTop] = useState(false);
  const [miniMode, setMiniMode] = useState(false);
  const [showHud, setShowHud] = useState(true);

  const [muted, setMuted] = useState(false);
  const [hostMuted, setHostMuted] = useState(false);
  const [privacyScreen, setPrivacyScreen] = useState(true);
  const [autoLock, setAutoLock] = useState(false);
  const [readOnly, setReadOnly] = useState(false);

  const [mouseMode, setMouseMode] = useState<MouseMode>("free_absolute");
  const [keymapMode, setKeymapMode] = useState<KeymapMode>("office_smart");

  const dragOrigin = useRef<{ x: number; y: number } | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);

  function flashNotice(msg: string) {
    setNotice(msg);
    setTimeout(() => setNotice((cur) => (cur === msg ? "" : cur)), 2000);
  }

  useEffect(() => {
    const t = setInterval(async () => {
      try {
        const res = await invoke<StreamTelemetry>("get_stream_telemetry");
        setTel(res);
        if (res.active) {
          setPrivacyScreen(res.privacy_screen);
          setVirtualDisplay(res.virtual_display);
          setShowHud(res.show_hud);
          setAlwaysOnTop(res.always_on_top);
          setMiniMode(res.mini_mode);
          setReadOnly(res.read_only);
          setFsPinTopbar(res.fs_pin_topbar);
          if (
            res.scale_mode === "fit" ||
            res.scale_mode === "actual" ||
            res.scale_mode === "fill"
          ) {
            setScaleMode(res.scale_mode);
          }
          if (res.target_fps > 0) setFps(res.target_fps);
        }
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
      height: open ? 600 : 40,
    });
  }

  function openSubmenuAt(key: Exclude<SubmenuKey, null>, el: HTMLElement) {
    const maxBottom = 550;
    const h = SUBMENU_HEIGHT[key];
    const desired = Math.max(0, el.offsetTop - 4);
    const clamped = Math.max(0, Math.min(desired, maxBottom - h));
    setSubmenuTop(clamped);
    setSubmenu(key);
  }

  async function pushStreamOptions(patch: {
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

  async function pushWindowOptions(patch: {
    scaleMode?: ScaleMode;
    alwaysOnTop?: boolean;
    miniMode?: boolean;
    readOnly?: boolean;
    fsPinTopbar?: boolean;
    hostMuted?: boolean;
    autoLock?: boolean;
  }) {
    const nextScale = patch.scaleMode ?? scaleMode;
    const nextTop = patch.alwaysOnTop ?? alwaysOnTop;
    const nextMini = patch.miniMode ?? miniMode;
    const nextRO = patch.readOnly ?? readOnly;
    const nextPin = patch.fsPinTopbar ?? fsPinTopbar;
    const nextHM = patch.hostMuted ?? hostMuted;
    const nextAL = patch.autoLock ?? autoLock;
    setScaleMode(nextScale);
    setAlwaysOnTop(nextTop);
    setMiniMode(nextMini);
    setReadOnly(nextRO);
    setFsPinTopbar(nextPin);
    setHostMuted(nextHM);
    setAutoLock(nextAL);
    await invoke("update_window_options", {
      scaleMode: nextScale,
      alwaysOnTop: nextTop,
      miniMode: nextMini,
      readOnly: nextRO,
      fsPinTopbar: nextPin,
      hostMuted: patch.hostMuted !== undefined ? nextHM : null,
      autoLockOnDisconnect: patch.autoLock !== undefined ? nextAL : null,
    });
  }

  async function applyStreamReconfigure(patch: {
    res?: string;
    fpsVal?: number;
    bitrateVal?: number;
    chroma?: boolean;
    virt?: boolean;
  }) {
    if (reconfiguring) return;
    const targetRes = patch.res ?? resKey;
    const targetFps = patch.fpsVal ?? fps;
    const targetBitrate = patch.bitrateVal ?? bitrateKbps;
    const targetChroma = patch.chroma ?? chroma444;
    const targetVirt = patch.virt ?? virtualDisplay;

    setResKey(targetRes);
    setFps(targetFps);
    setBitrateKbps(targetBitrate);
    setChroma444(targetChroma);
    setVirtualDisplay(targetVirt);
    setReconfiguring(true);

    let w = 0;
    let h = 0;
    if (targetRes !== "match") {
      const parts = targetRes.split("x").map(Number);
      w = parts[0] || 2560;
      h = parts[1] || 1600;
    }

    try {
      await invoke("reconfigure_stream", {
        width: w,
        height: h,
        fps: targetFps,
        bitrateKbps: targetBitrate,
        chroma444: targetChroma,
        virtualDisplay: targetVirt,
      });
      flashNotice(`已切换 ${targetRes === "match" ? "本机原生" : targetRes} · ${targetFps}Hz`);
    } catch (e) {
      flashNotice(`切换失败: ${String(e)}`);
    } finally {
      setReconfiguring(false);
    }
  }

  function cycleScreen() {
    const order = ["虚拟屏 1", "物理屏 1"];
    const next = order[(order.indexOf(screenLabel) + 1) % order.length];
    setScreenLabel(next);
    applyStreamReconfigure({ virt: next.startsWith("虚拟屏") });
  }

  async function disconnect() {
    setMenuOpen(false);
    setSubmenu(null);
    await invoke("close_stream_window");
  }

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

  const activeResDisplay =
    tel?.width && tel?.height ? `${tel.width}×${tel.height}` : resKey;
  const linkBadge =
    tel?.link_mode === "relay"
      ? "SG中继"
      : tel?.link_mode === "lan"
      ? "LAN"
      : "直连";

  return (
    <div className="stream-overlay-root">
      {/* Top 40px Integrated Tabbed Bar (Auto-hides in Fullscreen until mouse touches top edge) */}
      <div
        className="stream-topbar"
        onMouseEnter={() => invoke("set_topbar_hover", { hovered: true }).catch(() => {})}
        onMouseLeave={() => invoke("set_topbar_hover", { hovered: false }).catch(() => {})}
      >
        <div className="topbar-left">
          <span className="topbar-host">{tel?.host_name || "LAPTOP"}</span>

          <span
            className={`topbar-link-pill ${
              tel?.link_mode === "relay" ? "relay" : ""
            }`}
          >
            {linkBadge}
          </span>

          <button
            className={`topbar-shield ${privacyScreen ? "active" : ""}`}
            title={privacyScreen ? "防窥隐私屏已开启" : "开启防窥隐私屏"}
            onClick={() => pushStreamOptions({ privacyScreen: !privacyScreen })}
          >
            <Shield size={14} strokeWidth={1.8} />
          </button>

          <div className="topbar-tab">
            <span className="topbar-tab-label">
              <Monitor size={13} strokeWidth={1.8} />
              <span>{screenLabel}</span>
              <span className="fd-mono" style={{ fontSize: 11, color: "var(--text-3)" }}>
                {activeResDisplay}
              </span>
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
            title="切换虚拟屏 / 物理屏"
            onClick={cycleScreen}
          >
            <Plus size={14.5} />
          </button>

          {readOnly && (
            <button
              className="topbar-link-pill readonly"
              style={{ border: "none", cursor: "pointer" }}
              title="当前为只读观看模式（点击解除）"
              onClick={() => pushWindowOptions({ readOnly: false })}
            >
              只读防误触
            </button>
          )}

          <div className="topbar-timer">
            <SignalBarsIcon />
            <span className="fd-mono">{formatDuration(tel?.elapsed_secs ?? 0)}</span>
          </div>
        </div>

        <div className="topbar-drag-fill" onMouseDown={onDragStart}>
          {(notice || reconfiguring || tel?.last_shortcut) && (
            <span className="topbar-shortcut-flash">
              {reconfiguring
                ? "正在切换画面参数..."
                : notice || tel?.last_shortcut}
            </span>
          )}
        </div>

        <div className="topbar-right">
          <button
            className="topbar-icon-btn"
            title={muted ? "取消本地声音静音" : "静音远端回传声音"}
            onClick={() => pushStreamOptions({ audioMuted: !muted })}
          >
            {muted ? <MicOff size={14.5} /> : <Mic size={14.5} />}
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

      {/* Frosted Glass Dropdown Control Center with Item-Aligned Submenus */}
      {menuOpen && (
        <div className="cc-backdrop" onClick={() => setControlCenter(false)}>
          <div className="cc-menu-wrap" onClick={(e) => e.stopPropagation()}>
            {/* Left Cascading Submenu anchored accurately to hovered item Y */}
            {submenu === "screen" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="screen"
              >
                <div className="cc-section-label">显示输出</div>
                <button
                  className="cc-item"
                  onClick={() => {
                    setScreenLabel("虚拟屏 1");
                    applyStreamReconfigure({ virt: true });
                  }}
                >
                  <span>虚拟超级屏（独立独占）</span>
                  {virtualDisplay && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => {
                    setScreenLabel("物理屏 1");
                    applyStreamReconfigure({ virt: false });
                  }}
                >
                  <span>远端物理主屏</span>
                  {!virtualDisplay && <Check size={13.5} />}
                </button>
                <div className="cc-divider" />
                <div className="cc-section-label">远端分辨率</div>
                {[
                  ["match", "匹配本机屏幕比例"],
                  ["3840x2160", "3840×2160 (4K UHD)"],
                  ["2560x1600", "2560×1600 (16:10)"],
                  ["2560x1440", "2560×1440 (2K QHD)"],
                  ["1920x1080", "1920×1080 (1080P)"],
                ].map(([val, label]) => (
                  <button
                    key={val}
                    className="cc-item"
                    onClick={() => {
                      applyStreamReconfigure({ res: val });
                      setControlCenter(false);
                    }}
                  >
                    <span>{label}</span>
                    {resKey === val && <Check size={13.5} />}
                  </button>
                ))}
              </div>
            )}

            {submenu === "quality" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="quality"
              >
                <div className="cc-section-label">色彩采样</div>
                <button
                  className="cc-item"
                  onClick={() => applyStreamReconfigure({ chroma: true })}
                >
                  <span>真彩 4:4:4 (10-bit · 文字无发虚)</span>
                  {chroma444 && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => applyStreamReconfigure({ chroma: false })}
                >
                  <span>流畅 4:2:0 (低带宽省流)</span>
                  {!chroma444 && <Check size={13.5} />}
                </button>

                <div className="cc-divider" />
                <div className="cc-section-label">刷新率</div>
                {[120, 60, 30].map((hz) => (
                  <button
                    key={hz}
                    className="cc-item"
                    onClick={() => applyStreamReconfigure({ fpsVal: hz })}
                  >
                    <span>{hz} Hz{hz === 120 ? " (推荐)" : ""}</span>
                    {fps === hz && <Check size={13.5} />}
                  </button>
                ))}

                <div className="cc-divider" />
                <div className="cc-section-label">目标码率上限</div>
                {[
                  [0, "自动（直连 80M / 中继 20M）"],
                  [120000, "120 Mbps (极清)"],
                  [80000, "80 Mbps (真彩)"],
                  [40000, "40 Mbps (均衡)"],
                  [20000, "20 Mbps (省流)"],
                ].map(([kbps, lbl]) => (
                  <button
                    key={String(kbps)}
                    className="cc-item"
                    onClick={() =>
                      applyStreamReconfigure({ bitrateVal: Number(kbps) })
                    }
                  >
                    <span>{lbl}</span>
                    {bitrateKbps === Number(kbps) && <Check size={13.5} />}
                  </button>
                ))}
              </div>
            )}

            {submenu === "window" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="window"
              >
                <div className="cc-section-label">画面比例</div>
                {(
                  [
                    ["fit", "等比完整适应窗口"],
                    ["actual", "1:1 原始像素不缩放"],
                    ["fill", "铺满窗口裁剪黑边"],
                  ] as [ScaleMode, string][]
                ).map(([m, label]) => (
                  <button
                    key={m}
                    className="cc-item"
                    onClick={() => pushWindowOptions({ scaleMode: m })}
                  >
                    <span>{label}</span>
                    {scaleMode === m && <Check size={13.5} />}
                  </button>
                ))}

                <div className="cc-divider" />
                <div className="cc-section-label">全屏与悬浮行为</div>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushWindowOptions({ fsPinTopbar: !fsPinTopbar })
                  }
                >
                  <span>全屏时顶栏触顶自动显示</span>
                  {!fsPinTopbar && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushWindowOptions({ alwaysOnTop: !alwaysOnTop })
                  }
                >
                  <span>窗口始终置顶</span>
                  {alwaysOnTop && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ miniMode: !miniMode })}
                >
                  <span>小窗监控模式 (520×340)</span>
                  {miniMode && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushStreamOptions({ showHud: !showHud })}
                >
                  <span>右下角实时性能浮窗 (HUD)</span>
                  {showHud && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "audio" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="audio"
              >
                <button
                  className="cc-item"
                  onClick={() => pushStreamOptions({ audioMuted: !muted })}
                >
                  <span>本地播放静音</span>
                  {muted && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ hostMuted: !hostMuted })}
                >
                  <span>被控端外放静音（不吵旁人）</span>
                  {hostMuted && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "security" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="security"
              >
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ privacyScreen: !privacyScreen })
                  }
                >
                  <span>防窥隐私屏（熄灭物理屏）</span>
                  {privacyScreen && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ autoLock: !autoLock })}
                >
                  <span>退出远控后自动锁屏</span>
                  {autoLock && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ readOnly: !readOnly })}
                >
                  <span>只读观看模式（防误触）</span>
                  {readOnly && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "peripheral" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="peripheral"
              >
                <div className="cc-section-label">鼠标模式</div>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ mouseMode: "free_absolute" })
                  }
                >
                  <span>自由绝对鼠标（不锁定光标）</span>
                  {mouseMode === "free_absolute" && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ mouseMode: "locked_relative" })
                  }
                >
                  <span>相对锁定（3D 视角）</span>
                  {mouseMode === "locked_relative" && <Check size={13.5} />}
                </button>

                <div className="cc-divider" />
                <div className="cc-section-label">跨系统快捷键</div>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ keymapMode: "office_smart" })
                  }
                >
                  <span>办公智能 (Cmd↔Ctrl · 终端直通)</span>
                  {keymapMode === "office_smart" && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ keymapMode: "passthrough" })
                  }
                >
                  <span>物理键位直通</span>
                  {keymapMode === "passthrough" && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "tools" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="tools"
              >
                <button
                  className="cc-item"
                  onClick={async () => {
                    await invoke("send_special_combo", { combo: "cad" });
                    setControlCenter(false);
                    flashNotice("已发送 Ctrl+Alt+Del");
                  }}
                >
                  <span className="cc-item-left">
                    <Shield size={13.5} />
                    <span>发送 Ctrl+Alt+Del</span>
                  </span>
                </button>
                <button
                  className="cc-item"
                  onClick={async () => {
                    await invoke("send_special_combo", { combo: "taskmgr" });
                    setControlCenter(false);
                    flashNotice("已打开远端任务管理器");
                  }}
                >
                  <span className="cc-item-left">
                    <SlidersHorizontal size={13.5} />
                    <span>打开任务管理器</span>
                  </span>
                </button>
                <button
                  className="cc-item"
                  onClick={async () => {
                    await invoke("send_special_combo", { combo: "show_desktop" });
                    setControlCenter(false);
                  }}
                >
                  <span className="cc-item-left">
                    <Monitor size={13.5} />
                    <span>返回远端桌面 (Win+D)</span>
                  </span>
                </button>
                <div className="cc-divider" />
                <button
                  className="cc-item"
                  onClick={async () => {
                    setControlCenter(false);
                    try {
                      const path = await invoke<string>("capture_remote_screenshot");
                      flashNotice(`已截屏并复制：${path.split("/").pop()}`);
                    } catch (e) {
                      flashNotice(`截屏失败: ${String(e)}`);
                    }
                  }}
                >
                  <span className="cc-item-left">
                    <Camera size={13.5} />
                    <span>截取高清画面到桌面</span>
                  </span>
                </button>
                <button
                  className="cc-item"
                  onClick={async () => {
                    await invoke("send_special_combo", { combo: "lock" });
                    setControlCenter(false);
                    flashNotice("已锁定远端系统");
                  }}
                >
                  <span className="cc-item-left">
                    <Lock size={13.5} />
                    <span>立即锁定远端电脑</span>
                  </span>
                </button>
              </div>
            )}

            {/* Main Frosted Glass Control Center Menu */}
            <div className="cc-menu" ref={menuRef}>
              <button
                className={`cc-item ${submenu === "screen" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("screen", e.currentTarget)}
                onClick={(e) => openSubmenuAt("screen", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Monitor size={14.5} strokeWidth={1.7} />
                  <span>屏幕与分辨率</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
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
                  <span>切换虚拟/物理屏</span>
                </span>
                <span className="cc-hint">⌥⌘N</span>
              </button>

              <div className="cc-divider" />

              <button
                className={`cc-item ${submenu === "quality" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("quality", e.currentTarget)}
                onClick={(e) => openSubmenuAt("quality", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Image size={14.5} strokeWidth={1.7} />
                  <span>画质 · 帧率 · 码率</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item ${submenu === "window" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("window", e.currentTarget)}
                onClick={(e) => openSubmenuAt("window", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <AppWindow size={14.5} strokeWidth={1.7} />
                  <span>窗口与缩放</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item ${submenu === "audio" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("audio", e.currentTarget)}
                onClick={(e) => openSubmenuAt("audio", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Volume2 size={14.5} strokeWidth={1.7} />
                  <span>声音控制</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item ${submenu === "security" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("security", e.currentTarget)}
                onClick={(e) => openSubmenuAt("security", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Shield size={14.5} strokeWidth={1.7} />
                  <span>安全与防窥</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item ${submenu === "peripheral" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("peripheral", e.currentTarget)}
                onClick={(e) => openSubmenuAt("peripheral", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Gamepad2 size={14.5} strokeWidth={1.7} />
                  <span>键鼠与外设</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item ${submenu === "tools" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("tools", e.currentTarget)}
                onClick={(e) => openSubmenuAt("tools", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Wrench size={14.5} strokeWidth={1.7} />
                  <span>快捷工具</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className="cc-item"
                onMouseEnter={() => setSubmenu(null)}
                onClick={() => pushWindowOptions({ readOnly: !readOnly })}
              >
                <span className="cc-item-left">
                  <Eye size={14.5} strokeWidth={1.7} />
                  <span>{readOnly ? "关闭只读模式" : "开启只读观看"}</span>
                </span>
                {readOnly && <Check size={13.5} />}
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
                  {tel?.is_fullscreen ? (
                    <Minimize2 size={14.5} strokeWidth={1.7} />
                  ) : (
                    <Maximize2 size={14.5} strokeWidth={1.7} />
                  )}
                  <span>{tel?.is_fullscreen ? "退出全屏" : "进入全屏"}</span>
                </span>
                <span className="cc-hint">⌃⌘F</span>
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
