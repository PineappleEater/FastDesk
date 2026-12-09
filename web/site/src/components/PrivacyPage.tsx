import { useEffect, useState } from "react";
import { motion } from "motion/react";
import {
  ArrowLeft,
  BookOpen,
  ExternalLink,
  Github,
  Lock,
  MessageSquare,
  ShieldCheck,
} from "lucide-react";
import { COPY, type Lang } from "../i18n";
import { SPRING_PILL, TWEEN_REVEAL } from "../lib/motion";

type PrivacySectionId =
  | "overview"
  | "encryption"
  | "permissions"
  | "transfer"
  | "retention"
  | "contact";

const REPO_URL = "https://github.com/PineappleEater/FastDesk";
const ISSUES_URL = "https://github.com/PineappleEater/FastDesk/issues";

export function PrivacyPage({
  lang,
  onBackHome,
  onOpenDocs,
}: {
  lang: Lang;
  onBackHome: () => void;
  onOpenDocs: () => void;
}) {
  const p = COPY[lang].privacy;
  const [activeSection, setActiveSection] = useState<PrivacySectionId>("overview");

  useEffect(() => {
    const sectionIds: PrivacySectionId[] = [
      "overview",
      "encryption",
      "permissions",
      "transfer",
      "retention",
      "contact",
    ];
    const els = sectionIds
      .map((id) => document.getElementById(id))
      .filter((el): el is HTMLElement => Boolean(el));
    if (!els.length || typeof IntersectionObserver === "undefined") return;

    const io = new IntersectionObserver(
      (entries) => {
        if (window.scrollY < 60) {
          setActiveSection("overview");
          return;
        }
        const visible = entries
          .filter((e) => e.isIntersecting)
          .sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top);
        if (visible[0]?.target?.id) {
          setActiveSection(visible[0].target.id as PrivacySectionId);
        }
      },
      { rootMargin: "-80px 0px -45% 0px", threshold: [0.02, 0.2] }
    );

    const onScrollTop = () => {
      if (window.scrollY < 60) setActiveSection("overview");
    };
    window.addEventListener("scroll", onScrollTop, { passive: true });
    for (const el of els) io.observe(el);
    return () => {
      io.disconnect();
      window.removeEventListener("scroll", onScrollTop);
    };
  }, [lang]);

  function jumpToSection(id: PrivacySectionId) {
    setActiveSection(id);
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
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
          <div className="docs-hero-top">
            <button type="button" className="docs-back-btn" onClick={onBackHome}>
              <ArrowLeft size={14} />
              <span>{p.backHome}</span>
            </button>
            <span className="docs-version-note mono">{p.versionNote}</span>
          </div>

          <div className="docs-hero-copy">
            <h1 className="docs-title">{p.title}</h1>
            <p className="docs-lead">{p.lead}</p>
          </div>
        </motion.div>

        <div className="docs-layout">
          <aside className="docs-sidebar" aria-label={p.tocLabel}>
            <nav className="docs-toc">
              <div className="docs-toc-group">
                <span className="docs-toc-group-title">{p.tocLabel}</span>
                <div className="docs-toc-group-links">
                  {p.toc.map((item) => {
                    const isActive = activeSection === item.id;
                    return (
                      <a
                        key={item.id}
                        href={`#${item.id}`}
                        className={`docs-toc-link ${isActive ? "is-active" : ""}`}
                        onClick={(e) => {
                          e.preventDefault();
                          jumpToSection(item.id);
                        }}
                      >
                        {isActive ? (
                          <motion.span
                            layoutId="privacy-toc-active"
                            className="docs-toc-pill"
                            transition={SPRING_PILL}
                            aria-hidden="true"
                          />
                        ) : null}
                        <span className="docs-toc-label">{item.label}</span>
                      </a>
                    );
                  })}
                </div>
              </div>
            </nav>
          </aside>

          <div className="docs-content">
            {/* 01. ZERO COLLECTION OVERVIEW */}
            <section id="overview" className="docs-section">
              <div className="docs-steps-grid">
                {p.summaryCards.map((card) => (
                  <div key={card.title} className="docs-step-card">
                    <span className="docs-step-num mono">{card.badge}</span>
                    <h3>{card.title}</h3>
                    <p>{card.desc}</p>
                  </div>
                ))}
              </div>

              <div className="docs-callout is-tip docs-mt-16">
                <div className="docs-callout-icon" aria-hidden="true">
                  <ShieldCheck size={15} />
                </div>
                <div className="docs-callout-body">
                  <strong>{p.appStoreCallout.title}</strong>
                  <p>{p.appStoreCallout.body}</p>
                </div>
              </div>

              <div className="docs-section-head docs-mt-20">
                <h2 className="adv-title">{p.overview.heading}</h2>
                <p className="panel-copy">{p.overview.lead}</p>
              </div>

              <div className="docs-panel-surface">
                <ul className="docs-checklist">
                  {p.overview.bullets.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
              </div>
            </section>

            {/* 02. LOCAL KEYS, P2P/QUIC & OPTIONAL BLIND RELAY */}
            <section id="encryption" className="docs-section">
              <div className="docs-section-head">
                <h2 className="adv-title">{p.encryption.heading}</h2>
                <p className="panel-copy">{p.encryption.lead}</p>
              </div>

              <div className="docs-card-grid">
                {p.encryption.cards.map((card) => (
                  <div key={card.title} className="docs-feature-card">
                    <span className="docs-card-tag mono">{card.tag}</span>
                    <h3>{card.title}</h3>
                    <p>{card.desc}</p>
                  </div>
                ))}
              </div>

              <div className="docs-callout is-info docs-mt-16">
                <div className="docs-callout-icon" aria-hidden="true">
                  <Lock size={15} />
                </div>
                <div className="docs-callout-body">
                  <strong>{p.encryption.relayCallout.title}</strong>
                  <p>{p.encryption.relayCallout.body}</p>
                </div>
              </div>
            </section>

            {/* 03. DEVICE PERMISSIONS & ON-DEVICE PROCESSING */}
            <section id="permissions" className="docs-section">
              <div className="docs-section-head">
                <h2 className="adv-title">{p.permissions.heading}</h2>
                <p className="panel-copy">{p.permissions.lead}</p>
              </div>

              <div className="docs-table-wrap">
                <table className="docs-spec-table">
                  <thead>
                    <tr>
                      {p.permissions.headers.map((header) => (
                        <th key={header}>{header}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {p.permissions.rows.map((row) => (
                      <tr key={row.permission}>
                        <td className="docs-td-strong">{row.permission}</td>
                        <td>{row.purpose}</td>
                        <td>{row.boundary}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </section>

            {/* 04. CLIPBOARD, FILE TRANSFER & LOCAL STORAGE */}
            <section id="transfer" className="docs-section">
              <div className="docs-section-head">
                <h2 className="adv-title">{p.transfer.heading}</h2>
                <p className="panel-copy">{p.transfer.lead}</p>
              </div>

              <div className="docs-panel-surface">
                <ul className="docs-checklist">
                  {p.transfer.bullets.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
              </div>
            </section>

            {/* 05. DATA RETENTION & DELETION */}
            <section id="retention" className="docs-section">
              <div className="docs-section-head">
                <h2 className="adv-title">{p.retention.heading}</h2>
                <p className="panel-copy">{p.retention.lead}</p>
              </div>

              <div className="docs-panel-surface">
                <ul className="docs-checklist">
                  {p.retention.bullets.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
              </div>
            </section>

            {/* 06. OPEN-SOURCE VERIFICATION & CONTACT */}
            <section id="contact" className="docs-section">
              <div className="docs-section-head">
                <h2 className="adv-title">{p.contact.heading}</h2>
                <p className="panel-copy">{p.contact.lead}</p>
              </div>

              <div className="docs-card-grid">
                <div className="docs-feature-card">
                  <div className="panel-title-row">
                    <Github size={16} color="var(--text-1)" aria-hidden="true" />
                    <h3>{p.contact.repoLabel}</h3>
                  </div>
                  <p>{p.contact.repoDesc}</p>
                  <div className="docs-chip-row">
                    <a
                      href={REPO_URL}
                      target="_blank"
                      rel="noopener noreferrer"
                      className="docs-ext-inline mono"
                    >
                      <span>github.com/PineappleEater/FastDesk</span>
                      <ExternalLink size={12} />
                    </a>
                  </div>
                </div>

                <div className="docs-feature-card">
                  <div className="panel-title-row">
                    <MessageSquare size={16} color="var(--text-1)" aria-hidden="true" />
                    <h3>{p.contact.issuesLabel}</h3>
                  </div>
                  <p>{p.contact.issuesDesc}</p>
                  <div className="docs-chip-row">
                    <a
                      href={ISSUES_URL}
                      target="_blank"
                      rel="noopener noreferrer"
                      className="docs-ext-inline mono"
                    >
                      <span>github.com/PineappleEater/FastDesk/issues</span>
                      <ExternalLink size={12} />
                    </a>
                  </div>
                </div>
              </div>
            </section>

            {/* FOOTER CTA CARD */}
            <div className="docs-footer-card">
              <div className="docs-footer-card-copy">
                <h3>{p.footerCard.title}</h3>
                <p>{p.footerCard.desc}</p>
              </div>
              <div className="docs-footer-card-actions">
                <button type="button" className="btn-primary-ink" onClick={onBackHome}>
                  <ArrowLeft size={14} />
                  <span>{p.footerCard.backHomeCta}</span>
                </button>
                <div className="docs-footer-ext-links">
                  <a
                    href="/docs"
                    className="docs-ext-inline"
                    onClick={(e) => {
                      e.preventDefault();
                      onOpenDocs();
                    }}
                  >
                    <BookOpen size={12} />
                    <span>{p.footerCard.docsCta}</span>
                  </a>
                  <a
                    href={REPO_URL}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="docs-ext-inline"
                  >
                    <span>{p.footerCard.repoLink}</span>
                    <ExternalLink size={12} />
                  </a>
                  <a
                    href={ISSUES_URL}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="docs-ext-inline"
                  >
                    <span>{p.footerCard.issuesLink}</span>
                    <ExternalLink size={12} />
                  </a>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
