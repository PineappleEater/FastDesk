import { useEffect, useState } from "react";
import QRCode from "qrcode";
import { Check, Copy, QrCode, ScanLine, X } from "lucide-react";
import { buildQrUri, parseQrUri, parseRelayUri } from "../cryptoSim";
import type { WorkspaceConfig } from "../types";

interface QrModalProps {
  mode: "generate" | "scan";
  config: WorkspaceConfig;
  onImport: (next: WorkspaceConfig) => void;
  onClose: () => void;
}

export function QrModal({ mode, config, onImport, onClose }: QrModalProps) {
  const [qrDataUrl, setQrDataUrl] = useState("");
  const [uriInput, setUriInput] = useState("");
  const [copied, setCopied] = useState(false);
  const [err, setErr] = useState("");

  const generatedUri = config.passphrase
    ? buildQrUri({
        v: 1,
        passphrase: config.passphrase,
        rendezvous_url: config.rendezvousUrl,
        relay_url: config.relayUrl,
        invite_code: config.inviteCode,
      })
    : "";

  useEffect(() => {
    if (mode !== "generate" || !generatedUri) return;
    QRCode.toDataURL(generatedUri, {
      width: 220,
      margin: 2,
      color: { dark: "#16181d", light: "#ffffff" },
    })
      .then(setQrDataUrl)
      .catch((e) => setErr(String(e)));
  }, [mode, generatedUri]);

  function handleImport(raw: string) {
    try {
      const trimmed = raw.trim();
      if (trimmed.startsWith("fastdesk://relay?")) {
        const relay = parseRelayUri(trimmed);
        onImport({
          ...config,
          relayUrl: relay.relay_url || config.relayUrl,
          rendezvousUrl: relay.rendezvous_url || config.rendezvousUrl,
          inviteCode: relay.access_token || config.inviteCode,
        });
        onClose();
        return;
      }
      const parsed = parseQrUri(trimmed);
      onImport({
        passphrase: parsed.passphrase,
        rendezvousUrl: parsed.rendezvous_url || config.rendezvousUrl,
        relayUrl: parsed.relay_url || config.relayUrl,
        inviteCode: parsed.invite_code || config.inviteCode,
      });
      onClose();
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    }
  }

  return (
    <div className="sheet-backdrop centered" onClick={onClose}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="sheet-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8, fontWeight: 600, fontSize: 15 }}>
            {mode === "generate" ? <QrCode size={17} /> : <ScanLine size={17} />}
            <span>{mode === "generate" ? "我的端到端二维码" : "扫码 / 导入工作区"}</span>
          </div>
          <button className="icon-btn" style={{ width: 28, height: 28 }} onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        {mode === "generate" ? (
          <>
            <div
              style={{
                display: "grid",
                placeItems: "center",
                background: "#ffffff",
                borderRadius: 14,
                padding: 12,
                border: "1px solid var(--border)",
              }}
            >
              {qrDataUrl ? (
                <img src={qrDataUrl} alt="FastDesk Join QR" style={{ width: "min(196px, 42vh)", height: "min(196px, 42vh)", objectFit: "contain" }} />
              ) : (
                <span style={{ color: "#595e69", fontSize: 12 }}>请先设置工作区密语</span>
              )}
            </div>
            <div style={{ fontSize: 11, color: "var(--text-2)", textAlign: "center" }}>
              标准协议 <span className="mono">fastdesk://join?data=...</span>（仅端到端本地交换密钥）
            </div>
            {generatedUri && (
              <div
                className="mono"
                style={{
                  fontSize: 10,
                  color: "var(--text-2)",
                  background: "var(--bg-subtle)",
                  padding: "8px 10px",
                  borderRadius: 9,
                  wordBreak: "break-all",
                  maxHeight: 58,
                  overflowY: "auto",
                  flexShrink: 0,
                }}
              >
                {generatedUri}
              </div>
            )}
            <button
              className="primary-btn"
              disabled={!generatedUri}
              onClick={() => {
                navigator.clipboard?.writeText(generatedUri).catch(() => {});
                setCopied(true);
                setTimeout(() => setCopied(false), 1600);
              }}
            >
              {copied ? <Check size={15} /> : <Copy size={15} />}
              <span>{copied ? "已复制配对链接" : "复制 fastdesk://join 链接"}</span>
            </button>
          </>
        ) : (
          <>
            <div
              style={{
                height: 120,
                borderRadius: 12,
                background: "#12151b",
                color: "#e2e8f0",
                display: "flex",
                flexDirection: "column",
                alignItems: "center",
                justifyContent: "center",
                gap: 6,
                border: "1px dashed rgba(255,255,255,0.22)",
              }}
            >
              <ScanLine size={24} />
              <span style={{ fontSize: 11, opacity: 0.78 }}>
                移动端原生使用 Camera / CameraX 扫码，此处支持 URI 解析校验
              </span>
            </div>

            <div className="field-group">
              <label className="field-label">粘贴 fastdesk://join 或 fastdesk://relay 链接</label>
              <div className="field-input-wrap">
                <input
                  className="field-input mono"
                  placeholder="fastdesk://join?data=... 或 fastdesk://relay?data=..."
                  value={uriInput}
                  onChange={(e) => {
                    setUriInput(e.target.value);
                    setErr("");
                  }}
                />
              </div>
            </div>

            {err && <div style={{ color: "var(--danger)", fontSize: 11 }}>{err}</div>}

            <div className="btn-row">
              <button
                className="secondary-btn"
                onClick={() => {
                  const demoUri = buildQrUri({
                    v: 1,
                    passphrase: "7K4QP-9MZ2X-H8RTV-3NW6D-B5YFC",
                    rendezvous_url: "",
                    relay_url: "",
                    invite_code: "",
                  });
                  setUriInput(demoUri);
                  setErr("");
                }}
              >
                填入示例二维码
              </button>
              <button
                className="primary-btn"
                style={{ padding: "9px 12px", fontSize: 12 }}
                disabled={!uriInput.trim()}
                onClick={() => handleImport(uriInput)}
              >
                解析并导入
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
