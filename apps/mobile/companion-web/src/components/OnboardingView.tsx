import { useEffect, useState } from "react";
import {
  ArrowRight,
  Eye,
  EyeOff,
  Moon,
  QrCode,
  ScanLine,
  ShieldCheck,
  Sparkles,
  Sun,
} from "lucide-react";
import { deriveMasterFingerprint, generatePassphrase } from "../cryptoSim";
import type { ThemeMode, WorkspaceConfig } from "../types";
import { QrModal } from "./QrModal";

interface OnboardingViewProps {
  config: WorkspaceConfig;
  theme: ThemeMode;
  onToggleTheme: () => void;
  onChangeConfig: (next: WorkspaceConfig) => void;
  onEnterWorkspace: (fingerprint: string) => void;
}

export function OnboardingView({
  config,
  theme,
  onToggleTheme,
  onChangeConfig,
  onEnterWorkspace,
}: OnboardingViewProps) {
  const [reveal, setReveal] = useState(false);
  const [fingerprint, setFingerprint] = useState("");
  const [qrModal, setQrModal] = useState<null | "scan" | "generate">(null);

  useEffect(() => {
    let active = true;
    if (!config.passphrase) {
      setFingerprint("");
      return;
    }
    deriveMasterFingerprint(config.passphrase)
      .then((fp) => {
        if (active) setFingerprint(fp);
      })
      .catch(() => {
        if (active) setFingerprint("");
      });
    return () => {
      active = false;
    };
  }, [config.passphrase]);

  return (
    <>
      <div className="nav-header">
        <div className="nav-title">FastDesk</div>
        <div className="nav-actions">
          <button className="icon-btn" onClick={onToggleTheme} title="切换浅色/深色主题">
            {theme === "dark" ? <Sun size={16} /> : <Moon size={16} />}
          </button>
        </div>
      </div>

      <div className="mobile-scroll">
        <div className="card zk-banner">
          <div className="zk-badge-icon">
            <ShieldCheck size={20} />
          </div>
          <div>
            <div style={{ fontWeight: 600, fontSize: 14 }}>零知识端到端工作区</div>
            <div style={{ fontSize: 11, color: "var(--text-2)", marginTop: 2 }}>
              PBKDF2 100k + BLAKE3 + ChaCha20Poly1305，发现服务器只见盲化房间号。
            </div>
          </div>
        </div>

        <div className="card" style={{ display: "flex", flexDirection: "column", gap: 11 }}>
          <div className="field-group">
            <label className="field-label">工作区密语</label>
            <div className="field-input-wrap">
              <input
                type={reveal ? "text" : "password"}
                className="field-input mono"
                placeholder="输入或随机生成密语"
                value={config.passphrase}
                onChange={(e) => onChangeConfig({ ...config, passphrase: e.target.value })}
              />
              <button
                type="button"
                style={{ border: "none", background: "transparent", cursor: "pointer", color: "var(--text-2)" }}
                onClick={() => setReveal((r) => !r)}
              >
                {reveal ? <EyeOff size={16} /> : <Eye size={16} />}
              </button>
            </div>
          </div>

          <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
            <button
              className="secondary-btn"
              style={{ padding: "6px 10px", fontSize: 11 }}
              onClick={() => onChangeConfig({ ...config, passphrase: generatePassphrase() })}
            >
              <Sparkles size={13} />
              <span>随机生成密语</span>
            </button>
            <span className="mono" style={{ fontSize: 11, color: "var(--text-2)" }}>
              {fingerprint ? `fp ${fingerprint.slice(0, 8)}…${fingerprint.slice(-6)}` : "未派生"}
            </span>
          </div>

          <div className="field-group">
            <label className="field-label">私有中继访问令牌（仅自建中继需要，留空默认直连）</label>
            <div className="field-input-wrap">
              <input
                className="field-input"
                placeholder="留空即纯 P2P 直连"
                value={config.inviteCode}
                onChange={(e) => onChangeConfig({ ...config, inviteCode: e.target.value })}
              />
            </div>
          </div>
        </div>

        <details className="card" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <summary style={{ cursor: "pointer", fontSize: 12, fontWeight: 600, color: "var(--text-2)" }}>
            高级：可选自建信令与中继节点
          </summary>
          <div className="field-group" style={{ marginTop: 10 }}>
            <label className="field-label">Rendezvous 地址（可选）</label>
            <div className="field-input-wrap">
              <input
                className="field-input mono"
                placeholder="留空即局域网 + P2P 直连"
                value={config.rendezvousUrl}
                onChange={(e) => onChangeConfig({ ...config, rendezvousUrl: e.target.value })}
              />
            </div>
          </div>

          <div className="field-group" style={{ marginTop: 8 }}>
            <label className="field-label">私有中继 Relay 地址（可选）</label>
            <div className="field-input-wrap">
              <input
                className="field-input mono"
                placeholder="留空即纯 P2P 直连"
                value={config.relayUrl}
                onChange={(e) => onChangeConfig({ ...config, relayUrl: e.target.value })}
              />
            </div>
          </div>
        </details>

        <button
          className="primary-btn"
          disabled={!config.passphrase}
          onClick={() => onEnterWorkspace(fingerprint || "e49a102f8c31b7d0")}
        >
          <span>进入加密工作区</span>
          <ArrowRight size={16} />
        </button>

        <div className="btn-row">
          <button className="secondary-btn" onClick={() => setQrModal("scan")}>
            <ScanLine size={15} />
            <span>扫码 / 导入二维码</span>
          </button>
          <button
            className="secondary-btn"
            disabled={!config.passphrase}
            onClick={() => setQrModal("generate")}
          >
            <QrCode size={15} />
            <span>生成我的二维码</span>
          </button>
        </div>
      </div>

      {qrModal && (
        <QrModal
          mode={qrModal}
          config={config}
          onImport={(next) => onChangeConfig(next)}
          onClose={() => setQrModal(null)}
        />
      )}
    </>
  );
}
