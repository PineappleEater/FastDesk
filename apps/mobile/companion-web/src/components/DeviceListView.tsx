import { useState } from "react";
import {
  ClipboardList,
  FolderOpen,
  Laptop,
  Monitor,
  Moon,
  QrCode,
  RefreshCw,
  Server,
  Settings,
  Sun,
} from "lucide-react";
import type { PeerDevice, ThemeMode, WorkspaceConfig } from "../types";
import { QrModal } from "./QrModal";

interface DeviceListViewProps {
  config: WorkspaceConfig;
  namespaceFingerprint: string;
  peers: PeerDevice[];
  theme: ThemeMode;
  onToggleTheme: () => void;
  onEditWorkspace: () => void;
  onRefreshPeers: () => void;
  onConnectPeer: (peer: PeerDevice) => void;
  onOpenFiles: (peer: PeerDevice) => void;
  onOpenClipboard: (peer: PeerDevice) => void;
  onUpdateConfig: (next: WorkspaceConfig) => void;
}

function linkBadge(peer: PeerDevice): { text: string; bg: string } {
  if (!peer.online) return { text: "离线", bg: "#6b7280" };
  const rttSuffix = peer.rtt_ms != null ? ` ${peer.rtt_ms}ms` : "";
  switch (peer.link_mode) {
    case "lan":
      return { text: `局域网直连${rttSuffix}`, bg: "#16a34a" };
    case "campus":
      return { text: `校园网直连${rttSuffix}`, bg: "#16a34a" };
    case "relay":
      return { text: `加密中继${rttSuffix}`, bg: "#d97706" };
    default:
      return { text: `P2P 直连${rttSuffix}`, bg: "#2563eb" };
  }
}

function PreviewScene({ peer }: { peer: PeerDevice }) {
  if (!peer.online) {
    return (
      <div
        style={{
          width: "100%",
          height: "100%",
          display: "grid",
          placeItems: "center",
          color: "rgba(255,255,255,0.42)",
          fontSize: 11,
        }}
      >
        主机未在线
      </div>
    );
  }
  return (
    <svg width="100%" height="100%" viewBox="0 0 360 130" preserveAspectRatio="xMidYMid slice">
      <rect width="360" height="130" fill="#141821" />
      <rect x="22" y="28" width="188" height="82" rx="6" fill="#1d2330" stroke="#2f384a" />
      <rect x="22" y="28" width="188" height="16" rx="6" fill="#252c3b" />
      <circle cx="32" cy="36" r="2.5" fill="#ef4444" />
      <circle cx="40" cy="36" r="2.5" fill="#f59e0b" />
      <circle cx="48" cy="36" r="2.5" fill="#22c55e" />
      <rect x="32" y="54" width="96" height="6" rx="2" fill="#3b82f6" opacity="0.7" />
      <rect x="32" y="66" width="142" height="5" rx="2" fill="#64748b" opacity="0.55" />
      <rect x="32" y="76" width="120" height="5" rx="2" fill="#64748b" opacity="0.45" />
      <rect x="32" y="86" width="154" height="5" rx="2" fill="#64748b" opacity="0.35" />

      <rect x="220" y="38" width="118" height="72" rx="6" fill="#1b202b" stroke="#2d3546" />
      <rect x="230" y="50" width="52" height="5" rx="2" fill="#22c55e" opacity="0.75" />
      <rect x="230" y="62" width="88" height="4" rx="2" fill="#94a3b8" opacity="0.45" />
      <rect x="230" y="72" width="76" height="4" rx="2" fill="#94a3b8" opacity="0.35" />
      <rect x="230" y="82" width="94" height="4" rx="2" fill="#94a3b8" opacity="0.35" />
      <text x="22" y="121" fill="rgba(255,255,255,0.52)" fontSize="9.5" fontFamily="-apple-system, sans-serif">
        {peer.preview_note}
      </text>
    </svg>
  );
}

export function DeviceListView({
  config,
  namespaceFingerprint,
  peers,
  theme,
  onToggleTheme,
  onEditWorkspace,
  onRefreshPeers,
  onConnectPeer,
  onOpenFiles,
  onOpenClipboard,
  onUpdateConfig,
}: DeviceListViewProps) {
  const [spinning, setSpinning] = useState(false);
  const [showQr, setShowQr] = useState(false);

  return (
    <>
      <div className="nav-header">
        <div className="nav-title">我的桌面</div>
        <div className="nav-actions">
          <button className="icon-btn" onClick={() => setShowQr(true)} title="查看端到端二维码">
            <QrCode size={15} />
          </button>
          <button className="icon-btn" onClick={onToggleTheme} title="切换浅色/深色">
            {theme === "dark" ? <Sun size={15} /> : <Moon size={15} />}
          </button>
          <button
            className="icon-btn"
            onClick={() => {
              setSpinning(true);
              onRefreshPeers();
              setTimeout(() => setSpinning(false), 380);
            }}
            title="刷新设备"
          >
            <RefreshCw size={15} style={{ transform: spinning ? "rotate(180deg)" : undefined, transition: "transform 280ms" }} />
          </button>
          <button className="icon-btn" onClick={onEditWorkspace} title="工作区设置">
            <Settings size={15} />
          </button>
        </div>
      </div>

      <div className="mobile-scroll">
        <div className="room-bar">
          <div className="dot-green" />
          <div style={{ flex: 1, minWidth: 0 }}>
            <div className="mono" style={{ fontSize: 12, fontWeight: 600 }}>
              房间 {namespaceFingerprint.slice(0, 8)}…{namespaceFingerprint.slice(-6)}
            </div>
            <div style={{ fontSize: 11, color: "var(--text-2)", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
              {config.relayUrl || "iroh 默认中继"}
            </div>
          </div>
          <span style={{ fontSize: 11, color: "var(--text-2)" }}>
            {peers.filter((p) => p.online).length}/{peers.length} 在线
          </span>
        </div>

        {peers.map((peer) => {
          const badge = linkBadge(peer);
          return (
            <div key={peer.device_id} className="card">
              <div className="device-preview-box">
                <div className="device-badges">
                  <span className="pill-glass">
                    <span
                      style={{
                        width: 6,
                        height: 6,
                        borderRadius: 999,
                        background: peer.online ? "#22c55e" : "#9ca3af",
                      }}
                    />
                    {peer.online ? "在线" : "离线"}
                  </span>
                  <span className="pill-link" style={{ background: badge.bg }}>
                    {badge.text}
                  </span>
                </div>
                <PreviewScene peer={peer} />
              </div>

              <div className="device-meta-row">
                <div style={{ minWidth: 0 }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 6, fontWeight: 600, fontSize: 14 }}>
                    {peer.os === "MacOS" ? (
                      <Laptop size={15} />
                    ) : peer.os === "Linux" ? (
                      <Server size={15} />
                    ) : (
                      <Monitor size={15} />
                    )}
                    <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                      {peer.hostname}
                    </span>
                  </div>
                  <div style={{ fontSize: 11, color: "var(--text-2)", marginTop: 2 }}>
                    {peer.os} · {peer.codec_summary}
                  </div>
                </div>
                <button
                  className="primary-btn"
                  style={{ width: "auto", padding: "8px 14px", fontSize: 12 }}
                  disabled={!peer.online}
                  onClick={() => onConnectPeer(peer)}
                >
                  连接桌面
                </button>
              </div>

              <div className="device-actions-row">
                <button
                  className="secondary-btn"
                  disabled={!peer.online}
                  onClick={() => onOpenFiles(peer)}
                >
                  <FolderOpen size={13} />
                  <span>文件传输</span>
                </button>
                <button
                  className="secondary-btn"
                  disabled={!peer.online}
                  onClick={() => onOpenClipboard(peer)}
                >
                  <ClipboardList size={13} />
                  <span>剪贴板同步</span>
                </button>
              </div>
            </div>
          );
        })}
      </div>

      {showQr && (
        <QrModal
          mode="generate"
          config={config}
          onImport={onUpdateConfig}
          onClose={() => setShowQr(false)}
        />
      )}
    </>
  );
}
