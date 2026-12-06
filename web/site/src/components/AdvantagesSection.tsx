import { Fragment, useEffect, useState } from "react";
import {
  ArrowLeftRight,
  Check,
  ChevronRight,
  Copy,
  Cpu,
  Laptop,
  Layers,
  Monitor,
  RefreshCw,
  Server,
  ShieldCheck,
  Zap,
} from "lucide-react";
import { COPY, type Lang } from "../i18n";

type HopKind = "lan" | "campus" | "quic" | "selfhost";

async function sha256Hex(input: string): Promise<string> {
  if (!window.crypto?.subtle) {
    let h = 0x811c9dc5;
    for (let i = 0; i < input.length; i++) {
      h ^= input.charCodeAt(i);
      h = Math.imul(h, 0x01000193);
    }
    return (h >>> 0).toString(16).padStart(8, "0").repeat(4);
  }
  const bytes = new TextEncoder().encode(input);
  const digest = await window.crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

function generatePassphrase(): string {
  const raw = new Uint8Array(16);
  if (window.crypto?.getRandomValues) {
    window.crypto.getRandomValues(raw);
  } else {
    for (let i = 0; i < 16; i++) raw[i] = Math.floor(Math.random() * 256);
  }
  const alphabet = "23456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
  const parts: string[] = [];
  for (let g = 0; g < 5; g++) {
    let chunk = "";
    for (let c = 0; c < 4; c++) {
      chunk += alphabet[(raw[(g * 4 + c) % 16] + g * 19 + c * 7) % alphabet.length];
    }
    parts.push(chunk);
  }
  return `fd-${parts.join("-")}`;
}

export function AdvantagesSection({ lang }: { lang: Lang }) {
  const c = COPY[lang].adv;
  const [hopId, setHopId] = useState<HopKind>("lan");
  const [reversed, setReversed] = useState(false);

  const [secretKey, setSecretKey] = useState(() => generatePassphrase());
  const [roomHash, setRoomHash] = useState("...");
  const [copiedCmd, setCopiedCmd] = useState(false);

  const activeHop = c.hops.find((s) => s.id === hopId) ?? c.hops[0];
  const usesRelay = activeHop.id === "selfhost";

  const leftNode = reversed
    ? { name: "RTX-5090 Workstation", role: c.roleController, os: "win" as const }
    : { name: "MacBook Pro M4", role: c.roleController, os: "mac" as const };
  const rightNode = reversed
    ? { name: "MacBook Pro M4", role: c.roleHost, os: "mac" as const }
    : { name: "RTX-5090 Workstation", role: c.roleHost, os: "win" as const };

  useEffect(() => {
    let alive = true;
    sha256Hex(`fastdesk:room:v1:${secretKey}`).then((hex) => {
      if (alive) setRoomHash(hex);
    });
    return () => {
      alive = false;
    };
  }, [secretKey]);

  const skillCmd = "bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --domain relay.example.com";

  async function copySkillCmd() {
    try {
      await navigator.clipboard.writeText(skillCmd);
      setCopiedCmd(true);
      setTimeout(() => setCopiedCmd(false), 1800);
    } catch {
      setCopiedCmd(true);
    }
  }

  return (
    <section id="advantages" className="section-main">
      <div className="site-container adv-stack">
        <div className="bento-pipeline-card">
          <div className="adv-split-head">
            <div>
              <h2 className="section-heading">{c.pipelineHeading}</h2>
              <p className="section-lead">{c.pipelineLead}</p>
            </div>
          </div>

          <div className="pipeline-compare">
            <div className="pipeline-row is-ours">
              <div className="pipeline-row-head">
                <strong>{c.pipelineFastLabel}</strong>
                <span className="pipeline-badge mono">{c.pipelineFastBadge}</span>
              </div>
              <div className="pipeline-steps">
                {c.pipelineFastSteps.map((step, idx) => (
                  <Fragment key={step}>
                    <div className="pipeline-step-chip">
                      <span className="pipeline-step-num mono">0{idx + 1}</span>
                      <span>{step}</span>
                    </div>
                    {idx < c.pipelineFastSteps.length - 1 ? (
                      <ChevronRight size={14} className="pipeline-arrow" aria-hidden="true" />
                    ) : null}
                  </Fragment>
                ))}
              </div>
            </div>

            <div className="pipeline-row is-legacy">
              <div className="pipeline-row-head">
                <strong>{c.pipelineLegacyLabel}</strong>
                <span className="pipeline-badge mono">{c.pipelineLegacyBadge}</span>
              </div>
              <div className="pipeline-steps">
                {c.pipelineLegacySteps.map((step, idx) => (
                  <Fragment key={step}>
                    <div className="pipeline-step-chip">
                      <span className="pipeline-step-num mono">0{idx + 1}</span>
                      <span>{step}</span>
                    </div>
                    {idx < c.pipelineLegacySteps.length - 1 ? (
                      <ChevronRight size={14} className="pipeline-arrow" aria-hidden="true" />
                    ) : null}
                  </Fragment>
                ))}
              </div>
            </div>
          </div>

          <div className="pipeline-pillars">
            {c.pillars.map((pillar, idx) => (
              <div key={pillar.title} className="pipeline-pillar">
                <div className="pipeline-pillar-icon" aria-hidden="true">
                  {idx === 0 ? <Zap size={16} /> : idx === 1 ? <Layers size={16} /> : <Cpu size={16} />}
                </div>
                <div className="pipeline-pillar-body">
                  <h3>{pillar.title}</h3>
                  <p>{pillar.desc}</p>
                </div>
              </div>
            ))}
          </div>
        </div>

        <div className="bento-topo-card">
          <div className="adv-split-head">
            <div>
              <h2 className="section-heading">{c.heading}</h2>
              <p className="section-lead">{c.lead}</p>
            </div>
            <button
              type="button"
              className="btn-secondary-flat"
              onClick={() => setReversed((r) => !r)}
            >
              <ArrowLeftRight size={13.5} />
              <span>{c.flipDirection}</span>
            </button>
          </div>

          <div className="path-tabs" role="tablist" aria-label="Network topology">
            {c.hops.map((s) => (
              <button
                key={s.id}
                type="button"
                role="tab"
                aria-selected={hopId === s.id}
                className={`path-tab ${hopId === s.id ? "active" : ""}`}
                onClick={() => setHopId(s.id)}
              >
                <span>{s.label}</span>
                <span className="mono path-tab-rtt">{s.rtt}</span>
              </button>
            ))}
          </div>

          <div className="topology-stage">
            <div className="topo-node">
              <div className="topo-node-top">
                <span className="topo-role-badge">{leftNode.role}</span>
                {leftNode.os === "mac" ? <Laptop size={15} /> : <Monitor size={15} />}
              </div>
              <strong className="topo-node-name">{leftNode.name}</strong>
              <span className="mono topo-node-meta">Controller + Sidecar</span>
            </div>

            <div className="topo-wire-wrap">
              <div className="topo-wire-label mono">
                {usesRelay ? c.wireRelayLabel : c.wireDirectLabel(activeHop.rtt)}
              </div>
              <svg viewBox="0 0 360 54" className="topo-svg" aria-hidden="true">
                {!usesRelay ? (
                  <>
                    <line
                      x1="8"
                      y1="27"
                      x2="352"
                      y2="27"
                      stroke="var(--accent)"
                      strokeWidth="1.75"
                      strokeDasharray="5 5"
                    />
                    <circle r="4.5" fill="var(--green)" cy="27">
                      <animate attributeName="cx" values="14;346;14" dur="2.1s" repeatCount="indefinite" />
                    </circle>
                  </>
                ) : (
                  <>
                    <path
                      d="M 8 38 Q 180 6 352 38"
                      fill="none"
                      stroke="var(--amber)"
                      strokeWidth="1.75"
                      strokeDasharray="5 5"
                    />
                    <rect x="136" y="8" width="88" height="22" rx="4" fill="var(--bg-surface)" stroke="var(--amber)" />
                    <text x="180" y="23" textAnchor="middle" fill="var(--text-1)" fontSize="9.5" fontFamily="monospace">
                      {c.blindRelayBox}
                    </text>
                  </>
                )}
              </svg>
              <p className="topo-wire-desc">{activeHop.desc}</p>
            </div>

            <div className="topo-node">
              <div className="topo-node-top">
                <span className="topo-role-badge">{rightNode.role}</span>
                {rightNode.os === "mac" ? <Laptop size={15} /> : <Monitor size={15} />}
              </div>
              <strong className="topo-node-name">{rightNode.name}</strong>
              <span className="mono topo-node-meta">Controller + Sidecar</span>
            </div>
          </div>
        </div>

        <div className="adv-block">
          <div className="adv-two-col">
            <div className="adv-col-panel">
              <div className="panel-title-row">
                <ShieldCheck size={16} color="var(--text-1)" />
                <h3>{c.secHeading}</h3>
              </div>
              <p className="panel-copy">{c.secCopy}</p>

              <div className="crypto-lab">
                <div className="crypto-row">
                  <span className="mono crypto-key">{secretKey}</span>
                  <button
                    type="button"
                    className="crypto-regen-btn"
                    onClick={() => setSecretKey(generatePassphrase())}
                  >
                    <RefreshCw size={12} />
                    <span>{c.regenKey}</span>
                  </button>
                </div>
                <div className="crypto-hash mono">
                  <span>{c.roomHashLabel}</span>
                  <strong>{roomHash.slice(0, 28)}…</strong>
                </div>
              </div>
            </div>

            <div className="adv-col-panel">
              <div className="panel-title-row">
                <Server size={16} color="var(--text-1)" />
                <h3>{c.relayHeading}</h3>
              </div>
              <p className="panel-copy">
                {c.relayCopyBefore}
                <code className="mono">fastdesk-relay-setup</code>
                {c.relayCopyMid}
                <code className="mono">fastdesk://relay?data=...</code>
                {c.relayCopyAfter}
              </p>

              <div className="skill-cmd-box">
                <pre className="mono skill-cmd-pre">{skillCmd}</pre>
                <button type="button" className="crypto-regen-btn" onClick={copySkillCmd}>
                  {copiedCmd ? <Check size={12} /> : <Copy size={12} />}
                  <span>{copiedCmd ? c.copiedCmd : c.copyCmd}</span>
                </button>
              </div>
            </div>
          </div>
        </div>

        <div className="adv-block">
          <div className="adv-subhead">
            <h3 className="adv-title">{c.compareHeading}</h3>
            <span className="mono adv-kicker">{c.compareKicker}</span>
          </div>

          <div className="compare-table-wrap">
            <table className="compare-table">
              <thead>
                <tr>
                  <th>{c.compareColMetric}</th>
                  <th className="col-ours-head">{c.compareColOurs}</th>
                  <th>{c.compareColOss}</th>
                  <th>{c.compareColTheirs}</th>
                </tr>
              </thead>
              <tbody>
                {c.compareRows.map((row) => (
                  <tr key={row.metric}>
                    <td className="col-metric">{row.metric}</td>
                    <td className="col-ours">{row.fastdesk}</td>
                    <td className="col-oss">{row.oss}</td>
                    <td className="col-theirs">{row.commercial}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </section>
  );
}
