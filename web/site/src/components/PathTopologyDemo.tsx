import { useState } from "react";

interface TierInfo {
  id: string;
  label: string;
  subtitle: string;
  rtt: string;
  bandwidth: string;
  serverUsage: string;
  description: string;
  mode: "lan" | "campus" | "direct" | "relay";
}

const TIERS: TierInfo[] = [
  {
    id: "lan",
    label: "1. 同局域网 Wi-Fi",
    subtitle: "mDNS 加密发现 · 无外网可用",
    rtt: "0.8 - 1.5 ms",
    bandwidth: "不限速 · 120 Mbps 满血",
    serverUsage: "0 台服务器",
    description: "通过本地多播自动发现同一工作区密钥下的主机，广播条目全部由本地 AEAD 密文封装，断外网仍可内网直连。",
    mode: "lan",
  },
  {
    id: "campus",
    label: "2. 校园网 / 跨子网",
    subtitle: "三层内网直达 · 零额外组网软件",
    rtt: "2 - 5 ms",
    bandwidth: "不限速 · 80-120 Mbps",
    serverUsage: "0 台服务器",
    description: "在教学楼、实验室与宿舍跨 VLAN 环境下直接建立内网 QUIC 会话，不需要安装任何第三方虚拟网卡。",
    mode: "campus",
  },
  {
    id: "direct",
    label: "3. 跨城家庭 / 5G 移动网",
    subtitle: "QUIC UDP NAT 打洞直连",
    rtt: "12 - 26 ms",
    bandwidth: "直连满速 · 60-80 Mbps",
    serverUsage: "免自建中继（默认模式）",
    description: "两台电脑安装 FastDesk 后默认直接尝试点对点 UDP 打洞，连接建立后视频、输入与文件传输均点对点直传。",
    mode: "direct",
  },
  {
    id: "relay",
    label: "4. 严苛对称 NAT（可选）",
    subtitle: "自建私有中继兜底",
    rtt: "25 - 45 ms",
    bandwidth: "可设配额 · 20 Mbps 流畅档",
    serverUsage: "你自己的轻量化 Linux VPS",
    description: "默认关闭中继。仅当身处严格企业防火墙无法打洞时，可在高级设置导入你通过 fastdesk-relay-setup 搭建的私有中继。",
    mode: "relay",
  },
];

export function PathTopologyDemo() {
  const [activeId, setActiveId] = useState("direct");
  const tier = TIERS.find((t) => t.id === activeId) ?? TIERS[2];
  const isRelay = tier.mode === "relay";

  return (
    <section id="topology" className="section-block">
      <div className="site-container">
        <div className="section-head">
          <h2 className="section-title">默认直连优先，无需自己准备中继服务器</h2>
          <p className="section-desc">
            常规家庭宽带、校园网与局域网下，两台电脑直接点对点建立 QUIC 加密隧道，不绕行任何私有中继。确遇对称型企业防火墙时，也支持用附带的一键 Skill 脚本将任意 VPS 设为私人中继。
          </p>
        </div>

        <div className="tier-tabs">
          {TIERS.map((t) => (
            <button
              key={t.id}
              className={`tier-tab-btn ${activeId === t.id ? "active" : ""}`}
              onClick={() => setActiveId(t.id)}
            >
              <strong style={{ fontSize: 13 }}>{t.label}</strong>
              <span style={{ fontSize: 11.5, color: "var(--text-3)" }}>{t.subtitle}</span>
            </button>
          ))}
        </div>

        <div className="topo-card">
          <div>
            <svg className="topo-svg" viewBox="0 0 640 232" aria-label="FastDesk Network Path Topology">
              {/* Optional Relay Box */}
              <g opacity={isRelay ? 1 : 0.42}>
                <rect x="225" y="14" width="190" height="48" rx="5" className="topo-node-box" />
                <text x="320" y="34" textAnchor="middle" fill="var(--text-1)" fontSize="11.5" fontWeight="600">
                  可选私有中继 (fastdesk-server)
                </text>
                <text x="320" y="50" textAnchor="middle" fill="var(--text-3)" fontSize="10.5">
                  {isRelay ? "仅转发密文流量 · 服务端零明文" : "默认闲置（直连模式不经过）"}
                </text>
              </g>

              {/* Relay hops */}
              <path
                d="M 155 144 Q 205 68 225 40"
                fill="none"
                stroke={isRelay ? "var(--amber)" : "var(--border-strong)"}
                strokeWidth={isRelay ? 2 : 1}
                className={isRelay ? "pulse-line" : ""}
              />
              <path
                d="M 415 40 Q 435 68 485 144"
                fill="none"
                stroke={isRelay ? "var(--amber)" : "var(--border-strong)"}
                strokeWidth={isRelay ? 2 : 1}
                className={isRelay ? "pulse-line" : ""}
              />

              {/* Direct P2P Path */}
              <line
                x1="172"
                y1="170"
                x2="468"
                y2="170"
                stroke={!isRelay ? "var(--green)" : "var(--border-strong)"}
                strokeWidth={!isRelay ? 2.4 : 1}
                className={!isRelay ? "pulse-line" : ""}
              />
              <rect
                x="212"
                y="156"
                width="216"
                height="28"
                rx="4"
                className="topo-pill-bg"
                stroke={!isRelay ? "var(--green)" : "var(--border-strong)"}
                strokeWidth="1.1"
              />
              <text
                x="320"
                y="174"
                textAnchor="middle"
                fill={!isRelay ? "var(--green)" : "var(--text-3)"}
                fontSize="11.5"
                fontWeight="550"
              >
                {!isRelay ? `P2P 直连隧道 · ${tier.rtt}` : "直连打洞受限，自动切至私有中继"}
              </text>

              {/* Left Node */}
              <rect x="22" y="138" width="150" height="66" rx="5" className="topo-node-box" />
              <text x="97" y="166" textAnchor="middle" fill="var(--text-1)" fontSize="12.5" fontWeight="600">
                Mac / 手机 / PC
              </text>
              <text x="97" y="185" textAnchor="middle" fill="var(--text-3)" fontSize="11">
                主控端 · 双向就绪
              </text>

              {/* Right Node */}
              <rect x="468" y="138" width="150" height="66" rx="5" className="topo-node-box" />
              <text x="543" y="166" textAnchor="middle" fill="var(--text-1)" fontSize="12.5" fontWeight="600">
                Windows / Mac
              </text>
              <text x="543" y="185" textAnchor="middle" fill="var(--text-3)" fontSize="11">
                被控主机 · Sidecar
              </text>
            </svg>
          </div>

          <div className="topo-metrics">
            <div className="metric-box">
              <span style={{ fontSize: 11.5, color: "var(--text-3)" }}>实测延迟 (RTT)</span>
              <strong className="mono" style={{ fontSize: 17, color: "var(--text-1)" }}>
                {tier.rtt}
              </strong>
            </div>
            <div className="metric-box">
              <span style={{ fontSize: 11.5, color: "var(--text-3)" }}>带宽上限</span>
              <strong style={{ fontSize: 13.5 }}>{tier.bandwidth}</strong>
            </div>
            <div className="metric-box">
              <span style={{ fontSize: 11.5, color: "var(--text-3)" }}>中继依赖</span>
              <strong style={{ fontSize: 13.5 }}>{tier.serverUsage}</strong>
            </div>
            <p style={{ fontSize: 12.5, color: "var(--text-2)", lineHeight: 1.6 }}>
              {tier.description}
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
