import { useState } from "react";
import {
  ArrowLeftRight,
  ClipboardList,
  EyeOff,
  FolderUp,
  Keyboard,
  Network,
  Terminal,
} from "lucide-react";

interface PairProfile {
  id: string;
  label: string;
  from: string;
  to: string;
  engine: string;
  summary: string;
}

const PAIRS: PairProfile[] = [
  {
    id: "mac-win",
    label: "Mac 控制 Windows",
    from: "MacBook Pro (VideoToolbox + Metal)",
    to: "Windows 台式机 (Apollo + Sidecar)",
    engine: "Cmd ↔ Ctrl 智能办公映射",
    summary: "在 Mac 上以 120Hz Retina 清晰度操作 Windows；网页和编辑器里用 Cmd+C 复制，终端里保留 Ctrl+C 中断信号。",
  },
  {
    id: "win-mac",
    label: "Windows 控制 Mac",
    from: "Windows PC (MediaFoundation D3D11)",
    to: "macOS 主机 (Sunshine ScreenCaptureKit + Sidecar)",
    engine: "Ctrl ↔ Cmd 映射 · 原生截屏与文件",
    summary: "桌面端默认同时作为控制端与被控端运行：Sidecar 随桌面应用自动拉起，macOS 原生提供封面预览、文件快传与锁屏控制。",
  },
  {
    id: "same-os",
    label: "Mac ↔ Mac / Win ↔ Win",
    from: "任意一台 FastDesk 桌面端",
    to: "同一工作区内的另一台电脑",
    engine: "物理键位直通 · 全分辨率匹配",
    summary: "无需区分控制版和被控版安装包，每台电脑安装同一套 FastDesk 即可互扫二维码随时互控。",
  },
  {
    id: "mobile-pc",
    label: "手机控制电脑",
    from: "iPhone / iPad / Android",
    to: "Mac 或 Windows 桌面主机",
    engine: "触控板控鼠 + Screen 直触",
    summary: "单手虚空触控板与拖拽锁定专为手机屏幕优化，随时浏览桌面文件、推送剪贴板或发送系统组合键。",
  },
];

export function BidirectionalSection() {
  const [pairId, setPairId] = useState("mac-win");
  const active = PAIRS.find((p) => p.id === pairId) ?? PAIRS[0];

  return (
    <section id="bidirectional" className="section-block">
      <div className="site-container">
        <div className="section-head">
          <h2 className="section-title">每台电脑，既是控制端也是被控端</h2>
          <p className="section-desc">
            macOS 与 Windows 桌面版均内置控制端与 Sidecar 被控服务，安装即具备对称互控能力；iOS 与 Android 端专注移动控制体验。
          </p>
        </div>

        <div className="pair-tabs">
          {PAIRS.map((p) => (
            <button
              key={p.id}
              className={`pair-btn ${pairId === p.id ? "active" : ""}`}
              onClick={() => setPairId(p.id)}
            >
              {p.label}
            </button>
          ))}
        </div>

        <div className="bi-banner">
          <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 14.5, fontWeight: 600 }}>
              <span>{active.from}</span>
              <ArrowLeftRight size={15} color="var(--text-2)" />
              <span>{active.to}</span>
            </div>
            <p style={{ fontSize: 13, color: "var(--text-2)", maxWidth: 660 }}>
              {active.summary}
            </p>
          </div>
          <span
            className="mono"
            style={{
              padding: "4px 10px",
              borderRadius: 4,
              background: "var(--bg-surface)",
              border: "1px solid var(--border-strong)",
              color: "var(--text-2)",
              fontSize: 11.5,
              fontWeight: 550,
            }}
          >
            {active.engine}
          </span>
        </div>

        <div className="hairline-grid-3">
          <div className="hairline-cell">
            <span className="hairline-icon"><ClipboardList size={16} /></span>
            <h3 style={{ fontSize: 14, fontWeight: 600 }}>双向图文剪贴板历史</h3>
            <p style={{ fontSize: 12.5, color: "var(--text-2)" }}>
              后台 450ms 自动同步纯文本与截图并保留历史记录，支持暂停同步或一键重推指定条目。
            </p>
          </div>

          <div className="hairline-cell">
            <span className="hairline-icon"><FolderUp size={16} /></span>
            <h3 style={{ fontSize: 14, fontWeight: 600 }}>拖拽文件直传</h3>
            <p style={{ fontSize: 12.5, color: "var(--text-2)" }}>
              经加密 Sidecar 隧道浏览远端桌面、下载与主目录并拖拽收发文件，不经网盘中转。
            </p>
          </div>

          <div className="hairline-cell">
            <span className="hairline-icon"><EyeOff size={16} /></span>
            <h3 style={{ fontSize: 14, fontWeight: 600 }}>虚拟屏与防窥熄屏</h3>
            <p style={{ fontSize: 12.5, color: "var(--text-2)" }}>
              无物理显示器亦可创建高刷虚拟屏，并支持一键关闭远端实体显示器的防窥隐私模式。
            </p>
          </div>

          <div className="hairline-cell">
            <span className="hairline-icon"><Terminal size={16} /></span>
            <h3 style={{ fontSize: 14, fontWeight: 600 }}>一键终端与快捷键</h3>
            <p style={{ fontSize: 12.5, color: "var(--text-2)" }}>
              直接拉起 PowerShell / WSL2 / SSH 终端；全屏可一键发送任务管理器、锁屏与组合键。
            </p>
          </div>

          <div className="hairline-cell">
            <span className="hairline-icon"><Network size={16} /></span>
            <h3 style={{ fontSize: 14, fontWeight: 600 }}>本地端口一键映射</h3>
            <p style={{ fontSize: 12.5, color: "var(--text-2)" }}>
              将远端 Jupyter、TensorBoard 或 Web 服务转发至本机 127.0.0.1 直接访问。
            </p>
          </div>

          <div className="hairline-cell">
            <span className="hairline-icon"><Keyboard size={16} /></span>
            <h3 style={{ fontSize: 14, fontWeight: 600 }}>分辨率与 DPI 实时调节</h3>
            <p style={{ fontSize: 12.5, color: "var(--text-2)" }}>
              控制中心支持在线切换分辨率、远端缩放百分比、鼠标锁定与码率预设，瞬时生效。
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
