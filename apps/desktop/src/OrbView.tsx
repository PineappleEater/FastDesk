import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Zap,
  Shield,
  Layers,
  MousePointer2,
  Keyboard,
  Minimize2,
  Power,
  Sparkles,
} from "lucide-react";
import type { KeymapMode, MouseMode, StreamTelemetry } from "./types";

export default function OrbView() {
  const [expanded, setExpanded] = useState(false);
  const [tel, setTel] = useState<StreamTelemetry | null>(null);
  const [chroma444, setChroma444] = useState(true);
  const [virtualDisplay, setVirtualDisplay] = useState(true);
  const [privacyScreen, setPrivacyScreen] = useState(false);
  const [mouseMode, setMouseMode] = useState<MouseMode>("free_absolute");
  const [keymapMode, setKeymapMode] = useState<KeymapMode>("office_smart");

  useEffect(() => {
    const t = setInterval(async () => {
      try {
        const res = await invoke<StreamTelemetry>("get_stream_telemetry");
        setTel(res);
        setPrivacyScreen(res.privacy_screen);
        setVirtualDisplay(res.virtual_display);
      } catch {
        // ignore
      }
    }, 200);
    return () => clearInterval(t);
  }, []);

  async function toggleExpand(next: boolean) {
    setExpanded(next);
    await invoke("set_orb_expanded", {
      expanded: next,
      width: next ? 760 : 52,
      height: next ? 54 : 52,
    });
  }

  async function pushOptions(patch: {
    chroma444?: boolean;
    virtualDisplay?: boolean;
    privacyScreen?: boolean;
    mouseMode?: MouseMode;
    keymapMode?: KeymapMode;
  }) {
    const nextChroma = patch.chroma444 ?? chroma444;
    const nextV = patch.virtualDisplay ?? virtualDisplay;
    const nextP = patch.privacyScreen ?? privacyScreen;
    const nextM = patch.mouseMode ?? mouseMode;
    const nextK = patch.keymapMode ?? keymapMode;
    setChroma444(nextChroma);
    setVirtualDisplay(nextV);
    setPrivacyScreen(nextP);
    setMouseMode(nextM);
    setKeymapMode(nextK);
    await invoke("update_stream_options", {
      keymapMode: nextK,
      mouseMode: nextM,
      privacyScreen: nextP,
      virtualDisplay: nextV,
      chroma444: nextChroma,
    });
  }

  async function disconnect() {
    setExpanded(false);
    await invoke("close_stream_window");
  }

  if (!expanded) {
    return (
      <div className="orb-root">
        <button
          className="orb-ball"
          onClick={() => toggleExpand(true)}
          title="展开 FastDesk 悬浮工具条"
        >
          <Zap size={15} />
          <span className="orb-fps-mini">
            {tel?.measured_fps ? Math.round(tel.measured_fps) : "120"}
          </span>
        </button>
      </div>
    );
  }

  return (
    <div className="orb-root">
      <div className="orb-bar">
        <div className="orb-metrics">
          <span style={{ color: "#38bdf8", fontWeight: 700 }}>
            {tel ? `${tel.measured_fps.toFixed(0)} FPS` : "120 FPS"}
          </span>
          <span style={{ color: "#94a3b8" }}>
            {tel ? `${tel.frame_time_ms.toFixed(1)}ms` : "8.3ms"}
          </span>
          <span className="orb-shortcut" title={tel?.last_shortcut || ""}>
            {tel?.mouse_inside
              ? `鼠标 ${tel.mouse_norm_x.toFixed(2)},${tel.mouse_norm_y.toFixed(2)}`
              : tel?.last_shortcut || "自由鼠标就绪"}
          </span>
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
          <button
            className={`orb-pill ${chroma444 ? "on" : ""}`}
            onClick={() => pushOptions({ chroma444: !chroma444 })}
          >
            <Sparkles size={12} /> {chroma444 ? "4:4:4" : "4:2:0"}
          </button>

          <button
            className={`orb-pill ${virtualDisplay ? "on" : ""}`}
            onClick={() => pushOptions({ virtualDisplay: !virtualDisplay })}
          >
            <Layers size={12} /> 超级屏
          </button>

          <button
            className={`orb-pill ${privacyScreen ? "purple" : ""}`}
            onClick={() => pushOptions({ privacyScreen: !privacyScreen })}
          >
            <Shield size={12} /> 隐私屏
          </button>

          <button
            className={`orb-pill ${mouseMode === "free_absolute" ? "on" : ""}`}
            onClick={() =>
              pushOptions({
                mouseMode:
                  mouseMode === "free_absolute" ? "locked_relative" : "free_absolute",
              })
            }
          >
            <MousePointer2 size={12} />
            {mouseMode === "free_absolute" ? "自由" : "锁定"}
          </button>

          <button
            className={`orb-pill ${keymapMode === "office_smart" ? "on" : ""}`}
            onClick={() =>
              pushOptions({
                keymapMode:
                  keymapMode === "office_smart" ? "passthrough" : "office_smart",
              })
            }
          >
            <Keyboard size={12} />
            {keymapMode === "office_smart" ? "Cmd↔Ctrl" : "直通"}
          </button>

          <button
            className="orb-pill"
            onClick={() => toggleExpand(false)}
            title="收起为悬浮球"
          >
            <Minimize2 size={12} />
          </button>

          <button
            className="orb-pill close"
            onClick={disconnect}
            title="断开并关闭串流窗"
          >
            <Power size={12} /> 断开
          </button>
        </div>
      </div>
    </div>
  );
}
