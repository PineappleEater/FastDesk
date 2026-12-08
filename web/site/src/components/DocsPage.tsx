import { Fragment, useEffect, useState } from "react";
import { motion } from "motion/react";
import {
  ArrowLeft,
  Check,
  ChevronRight,
  Copy,
  Cpu,
  Layers,
  RefreshCw,
  Server,
  ShieldCheck,
  Zap,
} from "lucide-react";
import { COPY, type Lang } from "../i18n";
import { TWEEN_REVEAL } from "../lib/motion";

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

export function DocsPage({
  lang,
  onBackHome,
}: {
  lang: Lang;
  onBackHome: () => void;
}) {
  const d = COPY[lang].docs;
  const adv = COPY[lang].adv;

  const [secretKey, setSecretKey] = useState(() => generatePassphrase());
  const [roomHash, setRoomHash] = useState("...");
  const [copiedCmd, setCopiedCmd] = useState(false);

  useEffect(() => {
    let alive = true;
    sha256Hex(`fastdesk:room:v1:${secretKey}`).then((hex) => {
      if (alive) setRoomHash(hex);
    });
    return () => {
      alive = false;
    };
  }, [secretKey]);

  const skillCmd = "bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10";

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
    <div className="docs-page">
      <div className="site-container">
        <motion.div
          className="docs-hero"
          initial={{ opacity: 0, y: 10 }}
          animate={{ opacity: 1, y: 0 }}
          transition={TWEEN_REVEAL}
        >
          <button type="button" className="docs-back-btn" onClick={onBackHome}>
            <ArrowLeft size={14} />
            <span>{d.backHome}</span>
          </button>
          <div className="hero-eyebrow mono">{d.eyebrow}</div>
          <h1 className="docs-title">{d.title}</h1>
          <p className="docs-lead">{d.lead}</p>
        </motion.div>

        <div className="docs-layout">
          <aside className="docs-sidebar" aria-label={d.eyebrow}>
            <nav className="docs-toc">
              {d.toc.map((item) => (
                <a key={item.id} href={`#${item.id}`} className="docs-toc-link">
                  {item.label}
                </a>
              ))}
            </nav>
          </aside>

          <div className="docs-content">
            <section id="quickstart" className="docs-section">
              <div className="docs-section-head">
                <h2 className="adv-title">{d.quickstart.heading}</h2>
                <p className="panel-copy">{d.quickstart.lead}</p>
              </div>

              <div className="docs-steps-grid">
                {d.quickstart.steps.map((s) => (
                  <div key={s.num} className="docs-step-card">
                    <span className="docs-step-num mono">{s.num}</span>
                    <h3>{s.title}</h3>
                    <p>{s.desc}</p>
                  </div>
                ))}
              </div>

              <h3 className="docs-sub-heading">{d.quickstart.tipsHeading}</h3>
              <div className="docs-tips-grid">
                {d.quickstart.tips.map((t) => (
                  <div key={t.platform} className="docs-tip-card">
                    <strong className="mono">{t.platform}</strong>
                    <p>{t.note}</p>
                  </div>
                ))}
              </div>
            </section>

            <section id="architecture" className="docs-section">
              <div className="bento-pipeline-card">
                <div className="adv-split-head">
                  <div>
                    <h2 className="section-heading">{adv.pipelineHeading}</h2>
                    <p className="section-lead">{adv.pipelineLead}</p>
                  </div>
                </div>

                <div className="pipeline-compare">
                  <div className="pipeline-row is-ours">
                    <div className="pipeline-row-head">
                      <strong>{adv.pipelineFastLabel}</strong>
                      <span className="pipeline-badge mono">{adv.pipelineFastBadge}</span>
                    </div>
                    <div className="pipeline-steps">
                      {adv.pipelineFastSteps.map((step, idx) => (
                        <Fragment key={step}>
                          <div className="pipeline-step-chip">
                            <span className="pipeline-step-num mono">0{idx + 1}</span>
                            <span>{step}</span>
                          </div>
                          {idx < adv.pipelineFastSteps.length - 1 ? (
                            <ChevronRight size={14} className="pipeline-arrow" aria-hidden="true" />
                          ) : null}
                        </Fragment>
                      ))}
                    </div>
                  </div>

                  <div className="pipeline-row is-legacy">
                    <div className="pipeline-row-head">
                      <strong>{adv.pipelineLegacyLabel}</strong>
                      <span className="pipeline-badge mono">{adv.pipelineLegacyBadge}</span>
                    </div>
                    <div className="pipeline-steps">
                      {adv.pipelineLegacySteps.map((step, idx) => (
                        <Fragment key={step}>
                          <div className="pipeline-step-chip">
                            <span className="pipeline-step-num mono">0{idx + 1}</span>
                            <span>{step}</span>
                          </div>
                          {idx < adv.pipelineLegacySteps.length - 1 ? (
                            <ChevronRight size={14} className="pipeline-arrow" aria-hidden="true" />
                          ) : null}
                        </Fragment>
                      ))}
                    </div>
                  </div>
                </div>

                <div className="pipeline-pillars">
                  {adv.pillars.map((pillar, idx) => (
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
            </section>

            <section id="compare" className="docs-section">
              <div className="adv-subhead">
                <h2 className="adv-title">{adv.compareHeading}</h2>
                <span className="mono adv-kicker">{adv.compareKicker}</span>
              </div>

              <div className="compare-table-wrap">
                <table className="compare-table">
                  <thead>
                    <tr>
                      <th>{adv.compareColMetric}</th>
                      <th className="col-ours-head">{adv.compareColOurs}</th>
                      <th>{adv.compareColOss}</th>
                      <th>{adv.compareColTheirs}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {adv.compareRows.map((row) => (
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
            </section>

            <section id="relay" className="docs-section">
              <div className="adv-two-col">
                <div className="adv-col-panel">
                  <div className="panel-title-row">
                    <ShieldCheck size={16} color="var(--text-1)" />
                    <h3>{adv.secHeading}</h3>
                  </div>
                  <p className="panel-copy">{adv.secCopy}</p>

                  <div className="crypto-lab">
                    <div className="crypto-row">
                      <span className="mono crypto-key">{secretKey}</span>
                      <button
                        type="button"
                        className="crypto-regen-btn"
                        onClick={() => setSecretKey(generatePassphrase())}
                      >
                        <RefreshCw size={12} />
                        <span>{adv.regenKey}</span>
                      </button>
                    </div>
                    <div className="crypto-hash mono">
                      <span>{adv.roomHashLabel}</span>
                      <strong>{roomHash.slice(0, 28)}…</strong>
                    </div>
                  </div>
                </div>

                <div className="adv-col-panel">
                  <div className="panel-title-row">
                    <Server size={16} color="var(--text-1)" />
                    <h3>{adv.relayHeading}</h3>
                  </div>
                  <p className="panel-copy">
                    {adv.relayCopyBefore}
                    <code className="mono">fastdesk-relay-setup</code>
                    {adv.relayCopyMid}
                    <code className="mono">fastdesk://relay?data=...</code>
                    {adv.relayCopyAfter}
                  </p>

                  <div className="skill-cmd-box">
                    <pre className="mono skill-cmd-pre">{skillCmd}</pre>
                    <button type="button" className="crypto-regen-btn" onClick={copySkillCmd}>
                      {copiedCmd ? <Check size={12} /> : <Copy size={12} />}
                      <span>{copiedCmd ? adv.copiedCmd : adv.copyCmd}</span>
                    </button>
                  </div>
                </div>
              </div>
            </section>

            <section id="faq" className="docs-section">
              <div className="docs-section-head">
                <h2 className="adv-title">{d.faq.heading}</h2>
                <p className="panel-copy">{d.faq.lead}</p>
              </div>
              <div className="docs-faq-list">
                {d.faq.items.map((item) => (
                  <div key={item.q} className="docs-faq-item">
                    <h3>{item.q}</h3>
                    <p>{item.a}</p>
                  </div>
                ))}
              </div>
            </section>
          </div>
        </div>
      </div>
    </div>
  );
}
