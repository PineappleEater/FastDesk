import { useState } from "react";
import { Check, Copy, RefreshCw } from "lucide-react";

function generate125BitKey(): string {
  const alphabet = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
  const bytes = new Uint8Array(25);
  crypto.getRandomValues(bytes);
  let out = "";
  for (let i = 0; i < bytes.length; i++) {
    if (i > 0 && i % 5 === 0) out += "-";
    out += alphabet[bytes[i] % alphabet.length];
  }
  return out;
}

export function SecurityAndSkillSection() {
  const [sampleKey, setSampleKey] = useState<string>(() => generate125BitKey());
  const [copiedKey, setCopiedKey] = useState(false);
  const [copiedSkill, setCopiedSkill] = useState(false);

  const skillCmd =
    "bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host user@YOUR_VPS_IP --port-relay 3340 --port-rv 3341";

  return (
    <section id="security" className="section-block">
      <div className="site-container">
        <div className="section-head">
          <h2 className="section-title">口令防撞车与私有中继部署</h2>
          <p className="section-desc">
            若使用“123456”等人工短口令自然可能撞车，因此 FastDesk 默认在本地生成 125-bit 高熵工作区密钥，并可叠加 Ed25519 设备公钥白名单。私有中继仅作为复杂防火墙下的可选配置，通过内置 Skill 即可部署到你的个人 Linux 服务器。
          </p>
        </div>

        <div className="sec-grid">
          <div className="sec-card">
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10 }}>
              <strong style={{ fontSize: 15 }}>125-bit 本地随机密钥防撞车</strong>
              <span className="mono" style={{ fontSize: 11.5, color: "var(--text-3)" }}>
                32²⁵ ≈ 4.25 × 10³⁷
              </span>
            </div>

            <div className="key-display mono">
              <span>{sampleKey}</span>
              <div style={{ display: "flex", gap: 5, flexShrink: 0 }}>
                <button
                  className="icon-square-btn"
                  title="重新随机生成 125-bit 密钥"
                  onClick={() => setSampleKey(generate125BitKey())}
                >
                  <RefreshCw size={13} />
                </button>
                <button
                  className="icon-square-btn"
                  title="复制示例密钥"
                  onClick={async () => {
                    await navigator.clipboard.writeText(sampleKey);
                    setCopiedKey(true);
                    setTimeout(() => setCopiedKey(false), 1600);
                  }}
                >
                  {copiedKey ? <Check size={13} color="var(--green)" /> : <Copy size={13} />}
                </button>
              </div>
            </div>

            <div style={{ display: "flex", flexDirection: "column", gap: 8, fontSize: 13, color: "var(--text-2)" }}>
              <div>
                <strong style={{ color: "var(--text-1)" }}>不会随机撞车：</strong>
                默认生成的 25 位字母数字组合具备 125-bit 熵，即使全局海量生成碰撞概率仍低于 10⁻²⁴；若手动输入过短的弱口令，软件会直接给出拦截预警。
              </div>
              <div>
                <strong style={{ color: "var(--text-1)" }}>Ed25519 设备白名单：</strong>
                开启严格白名单后，即使口令意外外泄，未扫码或未经人工放行的陌生设备公钥仍会被零知识隧道直接拒之门外。
              </div>
              <div>
                <strong style={{ color: "var(--text-1)" }}>本地派生不上传：</strong>
                PBKDF2 100k + BLAKE3 在本地生成房间指纹与 ChaCha20-Poly1305 密钥，原口令与主机名明文从不离开你的设备。
              </div>
            </div>
          </div>

          <div className="sec-card">
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10 }}>
              <strong style={{ fontSize: 15 }}>可选：用 Agent Skill 一键把任意 VPS 设为私有中继</strong>
            </div>

            <p style={{ fontSize: 13, color: "var(--text-2)" }}>
              日常直连无需自备服务器。若你希望给自己的团队或朋友在严格防火墙下保留一条私人备用中继，运行仓库内置的 <span className="mono">fastdesk-relay-setup</span> Skill 即可完成端口检测与 systemd 限流部署，并输出可一键粘贴导入的链接：
            </p>

            <pre className="code-block-box mono">{skillCmd}</pre>

            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10, marginTop: "auto" }}>
              <span className="mono" style={{ fontSize: 11.5, color: "var(--text-3)" }}>
                MemoryMax=128M · 生成 fastdesk://relay?data=...
              </span>
              <button
                className="btn-primary-ink"
                style={{ height: 30, padding: "0 11px", fontSize: 12 }}
                onClick={async () => {
                  await navigator.clipboard.writeText(skillCmd);
                  setCopiedSkill(true);
                  setTimeout(() => setCopiedSkill(false), 1800);
                }}
              >
                {copiedSkill ? <Check size={12.5} /> : <Copy size={12.5} />}
                <span>{copiedSkill ? "已复制命令" : "复制脚本命令"}</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
