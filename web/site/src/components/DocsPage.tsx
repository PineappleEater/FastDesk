import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  AlertTriangle,
  ArrowLeft,
  ArrowUpRight,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  Cpu,
  Download,
  ExternalLink,
  Info,
  KeyRound,
  Layers,
  Lightbulb,
  RefreshCw,
  Search,
  Server,
  ShieldCheck,
  X,
  Zap,
} from "lucide-react";
import { COPY, type Lang } from "../i18n";
import {
  buildSearchIndex,
  DOCS_CONTENT,
  type DocsCalloutData,
  type DocsSearchEntry,
  type DocsSectionId,
  type FaqCategory,
  type PlatformId,
  type RelayTabId,
} from "../docsContent";
import { SPRING_PILL, TWEEN_REVEAL, TWEEN_SMOOTH } from "../lib/motion";

const BASE32_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

function generate125BitPassphrase(): string {
  const raw = new Uint8Array(25);
  if (window.crypto?.getRandomValues) {
    window.crypto.getRandomValues(raw);
  } else {
    for (let i = 0; i < 25; i++) raw[i] = Math.floor(Math.random() * 256);
  }
  const groups: string[] = [];
  for (let g = 0; g < 5; g++) {
    let chunk = "";
    for (let c = 0; c < 5; c++) {
      chunk += BASE32_ALPHABET[raw[g * 5 + c] % BASE32_ALPHABET.length];
    }
    groups.push(chunk);
  }
  return groups.join("-");
}

function fnvFallbackHex(input: string, len = 64): string {
  let out = "";
  let seed = 0x811c9dc5;
  for (let pass = 0; out.length < len; pass++) {
    let h = (seed ^ pass * 0x9e3779b9) >>> 0;
    for (let i = 0; i < input.length; i++) {
      h ^= input.charCodeAt(i) + pass;
      h = Math.imul(h, 0x01000193) >>> 0;
    }
    out += h.toString(16).padStart(8, "0");
    seed = h;
  }
  return out.slice(0, len);
}

function bytesToHex(bytes: Uint8Array): string {
  return Array.from(bytes)
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

async function derivePreviewKeys(passphrase: string): Promise<{
  masterHex: string;
  namespaceHex: string;
  authHex: string;
}> {
  if (!window.crypto?.subtle) {
    return {
      masterHex: fnvFallbackHex(`master:${passphrase}`, 64),
      namespaceHex: fnvFallbackHex(`ns:${passphrase}`, 64),
      authHex: fnvFallbackHex(`auth:${passphrase}`, 64),
    };
  }
  const enc = new TextEncoder();
  const baseKey = await window.crypto.subtle.importKey(
    "raw",
    enc.encode(passphrase),
    "PBKDF2",
    false,
    ["deriveBits"]
  );
  const masterBits = await window.crypto.subtle.deriveBits(
    {
      name: "PBKDF2",
      salt: enc.encode("fastdesk-zk-workspace-v1"),
      iterations: 100000,
      hash: "SHA-256",
    },
    baseKey,
    512
  );
  const masterBytes = new Uint8Array(masterBits);
  const masterDigest = new Uint8Array(
    await window.crypto.subtle.digest("SHA-256", masterBytes)
  );

  const nsPayload = new Uint8Array(masterBytes.length + 20);
  nsPayload.set(enc.encode("fastdesk/v1/namespace"), 0);
  nsPayload.set(masterBytes, 20);
  const nsDigest = new Uint8Array(
    await window.crypto.subtle.digest("SHA-256", nsPayload)
  );

  const authContext = enc.encode("fastdesk/v1/tunnel-auth");
  const authPayload = new Uint8Array(authContext.length + masterBytes.length);
  authPayload.set(authContext, 0);
  authPayload.set(masterBytes, authContext.length);
  const authDigest = new Uint8Array(
    await window.crypto.subtle.digest("SHA-256", authPayload)
  );

  return {
    masterHex: bytesToHex(masterDigest),
    namespaceHex: bytesToHex(nsDigest),
    authHex: bytesToHex(authDigest),
  };
}

function CodeBlock({
  title,
  code,
  copyLabel,
  copiedLabel,
}: {
  title: string;
  code: string;
  copyLabel: string;
  copiedLabel: string;
}) {
  const [copied, setCopied] = useState(false);

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    }
  }

  return (
    <div className="docs-code-block">
      <div className="docs-code-header">
        <span className="docs-code-title mono">{title}</span>
        <button type="button" className="crypto-regen-btn" onClick={handleCopy}>
          {copied ? <Check size={12} /> : <Copy size={12} />}
          <span>{copied ? copiedLabel : copyLabel}</span>
        </button>
      </div>
      <pre className="docs-code-pre mono">{code}</pre>
    </div>
  );
}

function Callout({ data }: { data: DocsCalloutData }) {
  return (
    <div className={`docs-callout is-${data.tone}`}>
      <div className="docs-callout-icon" aria-hidden="true">
        {data.tone === "warn" ? (
          <AlertTriangle size={15} />
        ) : data.tone === "tip" ? (
          <Lightbulb size={15} />
        ) : (
          <Info size={15} />
        )}
      </div>
      <div className="docs-callout-body">
        <strong>{data.title}</strong>
        <p>{data.body}</p>
      </div>
    </div>
  );
}

function SectionHead({
  eyebrow,
  title,
  lead,
}: {
  eyebrow: string;
  title: string;
  lead?: string;
}) {
  return (
    <div className="docs-section-head">
      <span className="docs-section-eyebrow mono">{eyebrow}</span>
      <h2 className="adv-title">{title}</h2>
      {lead ? <p className="panel-copy">{lead}</p> : null}
    </div>
  );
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
  const content = DOCS_CONTENT[lang];

  const [activeSection, setActiveSection] = useState<DocsSectionId>("quickstart");
  const [platformTab, setPlatformTab] = useState<PlatformId>("mac");
  const [relayTab, setRelayTab] = useState<RelayTabId>("script");
  const [faqCategory, setFaqCategory] = useState<FaqCategory>("all");
  const [openFaqId, setOpenFaqId] = useState<string>("why-free-120");
  const [searchQuery, setSearchQuery] = useState("");
  const [searchOpen, setSearchOpen] = useState(false);

  const [secretKey, setSecretKey] = useState(() => generate125BitPassphrase());
  const [derived, setDerived] = useState({
    masterHex: "...",
    namespaceHex: "...",
    authHex: "...",
  });

  const searchInputRef = useRef<HTMLInputElement>(null);
  const searchWrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let alive = true;
    derivePreviewKeys(secretKey).then((res) => {
      if (alive) setDerived(res);
    });
    return () => {
      alive = false;
    };
  }, [secretKey]);

  const searchIndex = useMemo(() => buildSearchIndex(lang), [lang]);

  const searchResults = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return [];
    const tokens = q.split(/\s+/).filter(Boolean);
    return searchIndex
      .filter((entry) => {
        const hay = `${entry.title} ${entry.excerpt} ${entry.sectionLabel}`.toLowerCase();
        return tokens.every((t) => hay.includes(t));
      })
      .slice(0, 6);
  }, [searchIndex, searchQuery]);

  useEffect(() => {
    const sectionIds: DocsSectionId[] = [
      "quickstart",
      "display-modes",
      "input-mobile",
      "architecture",
      "compatibility",
      "compare",
      "security",
      "relay",
      "faq",
    ];
    const els = sectionIds
      .map((id) => document.getElementById(id))
      .filter((el): el is HTMLElement => Boolean(el));
    if (!els.length || typeof IntersectionObserver === "undefined") return;

    const io = new IntersectionObserver(
      (entries) => {
        if (window.scrollY < 60) {
          setActiveSection("quickstart");
          return;
        }
        const visible = entries
          .filter((e) => e.isIntersecting)
          .sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top);
        if (visible[0]?.target?.id) {
          setActiveSection(visible[0].target.id as DocsSectionId);
        }
      },
      { rootMargin: "-80px 0px -45% 0px", threshold: [0.02, 0.2] }
    );

    const onScrollTop = () => {
      if (window.scrollY < 60) setActiveSection("quickstart");
    };
    window.addEventListener("scroll", onScrollTop, { passive: true });
    for (const el of els) io.observe(el);
    return () => {
      io.disconnect();
      window.removeEventListener("scroll", onScrollTop);
    };
  }, [lang]);

  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (
        e.key === "/" &&
        document.activeElement?.tagName !== "INPUT" &&
        document.activeElement?.tagName !== "TEXTAREA"
      ) {
        e.preventDefault();
        searchInputRef.current?.focus();
        setSearchOpen(true);
      } else if (e.key === "Escape") {
        setSearchOpen(false);
        searchInputRef.current?.blur();
      }
    }
    function onPointerDown(e: PointerEvent) {
      if (!searchWrapRef.current?.contains(e.target as Node)) {
        setSearchOpen(false);
      }
    }
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("pointerdown", onPointerDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("pointerdown", onPointerDown);
    };
  }, []);

  function jumpToSection(id: DocsSectionId) {
    setActiveSection(id);
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
  }

  function handleSelectSearchResult(entry: DocsSearchEntry) {
    if (entry.platformTab) setPlatformTab(entry.platformTab);
    if (entry.relayTab) setRelayTab(entry.relayTab);
    if (entry.faqId) {
      setFaqCategory("all");
      setOpenFaqId(entry.faqId);
    }
    setSearchOpen(false);
    setActiveSection(entry.sectionId);
    window.setTimeout(() => {
      document.getElementById(entry.sectionId)?.scrollIntoView({
        behavior: "smooth",
        block: "start",
      });
    }, 40);
  }

  const activePlatform =
    content.quickstart.platforms.find((p) => p.id === platformTab) ??
    content.quickstart.platforms[0];
  const activeRelay =
    content.relay.tabs.find((t) => t.id === relayTab) ?? content.relay.tabs[0];

  const filteredFaqs = useMemo(() => {
    if (faqCategory === "all") return content.faq.items;
    return content.faq.items.filter((item) => item.category === faqCategory);
  }, [content.faq.items, faqCategory]);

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
              <span>{d.backHome}</span>
            </button>
            <div className="docs-hero-badges">
              {content.metaBadges.map((b) => (
                <span key={b} className="docs-meta-badge mono">
                  {b}
                </span>
              ))}
            </div>
          </div>

          <div className="docs-hero-grid">
            <div className="docs-hero-copy">
              <div className="hero-eyebrow mono">{d.eyebrow}</div>
              <h1 className="docs-title">{d.title}</h1>
              <p className="docs-lead">{d.lead}</p>
            </div>

            <div className="docs-search-wrap" ref={searchWrapRef}>
              <div className={`docs-search-box ${searchOpen ? "is-open" : ""}`}>
                <Search size={15} className="docs-search-icon" aria-hidden="true" />
                <input
                  ref={searchInputRef}
                  type="search"
                  className="docs-search-input"
                  value={searchQuery}
                  onFocus={() => setSearchOpen(true)}
                  onChange={(e) => {
                    setSearchQuery(e.target.value);
                    setSearchOpen(true);
                  }}
                  placeholder={content.searchPlaceholder}
                  aria-label={content.searchPlaceholder}
                />
                {searchQuery ? (
                  <button
                    type="button"
                    className="docs-search-clear"
                    onClick={() => {
                      setSearchQuery("");
                      searchInputRef.current?.focus();
                    }}
                    aria-label="Clear search"
                  >
                    <X size={13} />
                  </button>
                ) : (
                  <kbd className="docs-search-kbd mono">{content.searchHint}</kbd>
                )}
              </div>

              <AnimatePresence>
                {searchOpen && searchQuery.trim().length > 0 ? (
                  <motion.div
                    className="docs-search-dropdown"
                    initial={{ opacity: 0, y: 6 }}
                    animate={{ opacity: 1, y: 0 }}
                    exit={{ opacity: 0, y: 4 }}
                    transition={TWEEN_SMOOTH}
                  >
                    {searchResults.length > 0 ? (
                      searchResults.map((entry) => (
                        <button
                          key={entry.id}
                          type="button"
                          className="docs-search-item"
                          onClick={() => handleSelectSearchResult(entry)}
                        >
                          <div className="docs-search-item-head">
                            <strong>{entry.title}</strong>
                            <span className="mono">{entry.sectionLabel}</span>
                          </div>
                          <p>{entry.excerpt}</p>
                        </button>
                      ))
                    ) : (
                      <div className="docs-search-empty">{content.searchNoResults}</div>
                    )}
                  </motion.div>
                ) : null}
              </AnimatePresence>
            </div>
          </div>
        </motion.div>

        <div className="docs-layout">
          <aside className="docs-sidebar" aria-label={d.eyebrow}>
            <nav className="docs-toc">
              {content.tocGroups.map((group) => (
                <div key={group.groupTitle} className="docs-toc-group">
                  <span className="docs-toc-group-title">{group.groupTitle}</span>
                  <div className="docs-toc-group-links">
                    {group.items.map((item) => {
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
                              layoutId="docs-toc-active"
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
              ))}
            </nav>

            <div className="docs-sidebar-links">
              <span className="docs-toc-group-title">{content.sidebarLinksTitle}</span>
              {content.externalLinks.map((link) => (
                <a
                  key={link.label}
                  href={link.href}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="docs-ext-link"
                >
                  <span className="mono">{link.label}</span>
                  <ArrowUpRight size={12} />
                </a>
              ))}
            </div>
          </aside>

          <div className="docs-content">
            {/* 01. QUICKSTART & PLATFORM PERMISSIONS */}
            <section id="quickstart" className="docs-section">
              <SectionHead
                eyebrow={content.quickstart.eyebrow}
                title={content.quickstart.heading}
                lead={content.quickstart.lead}
              />

              <div className="docs-steps-grid">
                {content.quickstart.steps.map((s) => (
                  <div key={s.num} className="docs-step-card">
                    <span className="docs-step-num mono">{s.num}</span>
                    <h3>{s.title}</h3>
                    <p>{s.desc}</p>
                  </div>
                ))}
              </div>

              <div className="docs-subblock-head">
                <h3 className="docs-sub-heading">{content.quickstart.platformHeading}</h3>
                <div className="docs-seg-tabs" role="tablist" aria-label={content.quickstart.platformHeading}>
                  {content.quickstart.platforms.map((p) => {
                    const selected = p.id === platformTab;
                    return (
                      <button
                        key={p.id}
                        type="button"
                        role="tab"
                        aria-selected={selected}
                        className={`docs-seg-tab ${selected ? "is-active" : ""}`}
                        onClick={() => setPlatformTab(p.id)}
                      >
                        {selected ? (
                          <motion.span
                            layoutId="docs-platform-tab"
                            className="docs-seg-pill"
                            transition={SPRING_PILL}
                            aria-hidden="true"
                          />
                        ) : null}
                        <span className="docs-seg-label">{p.label}</span>
                      </button>
                    );
                  })}
                </div>
              </div>

              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={activePlatform.id}
                  className="docs-panel-surface"
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={TWEEN_SMOOTH}
                >
                  <div className="docs-platform-meta">
                    <div className="docs-platform-file">
                      <a
                        href={activePlatform.artifactHref}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="docs-artifact-pill mono"
                      >
                        <Download size={13} />
                        <span>{activePlatform.artifact}</span>
                      </a>
                      {activePlatform.secondaryArtifact ? (
                        <span className="docs-secondary-note mono">
                          {activePlatform.secondaryArtifact}
                        </span>
                      ) : null}
                    </div>
                    <p className="docs-req-line">{activePlatform.requirements}</p>
                  </div>

                  <ul className="docs-checklist">
                    {activePlatform.checklist.map((line) => (
                      <li key={line}>{line}</li>
                    ))}
                  </ul>

                  {activePlatform.code ? (
                    <CodeBlock
                      title={activePlatform.code.title}
                      code={activePlatform.code.content}
                      copyLabel={content.copyLabel}
                      copiedLabel={content.copiedLabel}
                    />
                  ) : null}

                  <Callout data={activePlatform.callout} />
                </motion.div>
              </AnimatePresence>
            </section>

            {/* 02. SUPER SCREEN, MULTI-MONITOR & PRO CODEC */}
            <section id="display-modes" className="docs-section">
              <SectionHead
                eyebrow={content.displayModes.eyebrow}
                title={content.displayModes.heading}
                lead={content.displayModes.lead}
              />

              <div className="docs-card-grid">
                {content.displayModes.cards.map((card) => (
                  <div key={card.title} className="docs-feature-card">
                    <span className="docs-card-tag mono">{card.tag}</span>
                    <h3>{card.title}</h3>
                    <p>{card.desc}</p>
                    <div className="docs-chip-row">
                      {card.specs.map((spec) => (
                        <span key={spec} className="docs-chip mono">
                          {spec}
                        </span>
                      ))}
                    </div>
                  </div>
                ))}
              </div>

              <h3 className="docs-sub-heading">{content.displayModes.presetTableTitle}</h3>
              <div className="docs-table-wrap">
                <table className="docs-spec-table">
                  <thead>
                    <tr>
                      {content.displayModes.presetHeaders.map((h) => (
                        <th key={h}>{h}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {content.displayModes.presetRows.map((row) => (
                      <tr key={row[0]}>
                        <td className="docs-td-strong">{row[0]}</td>
                        <td>{row[1]}</td>
                        <td className="mono docs-td-mono">{row[2]}</td>
                        <td>{row[3]}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="docs-mt-16">
                <Callout data={content.displayModes.callout} />
              </div>
            </section>

            {/* 03. CROSS-OS SHORTCUTS & MOBILE */}
            <section id="input-mobile" className="docs-section">
              <SectionHead
                eyebrow={content.inputMobile.eyebrow}
                title={content.inputMobile.heading}
                lead={content.inputMobile.lead}
              />

              <div className="docs-table-wrap">
                <table className="docs-spec-table">
                  <thead>
                    <tr>
                      {content.inputMobile.matrixHeaders.map((h) => (
                        <th key={h}>{h}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {content.inputMobile.matrixRows.map((row) => (
                      <tr key={row[0]}>
                        <td className="docs-td-strong mono">{row[0]}</td>
                        <td>{row[1]}</td>
                        <td>{row[2]}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <h3 className="docs-sub-heading">{content.inputMobile.sessionShortcutsTitle}</h3>
              <div className="docs-shortcut-grid">
                {content.inputMobile.sessionShortcuts.map((item) => (
                  <div key={item.desc} className="docs-shortcut-card">
                    <div className="docs-kbd-row">
                      {item.keys.map((k) => (
                        <kbd key={k} className="docs-kbd mono">
                          {k}
                        </kbd>
                      ))}
                    </div>
                    <p>{item.desc}</p>
                  </div>
                ))}
              </div>

              <h3 className="docs-sub-heading">{content.inputMobile.mobileTitle}</h3>
              <div className="docs-steps-grid">
                {content.inputMobile.mobileModes.map((mode) => (
                  <div key={mode.title} className="docs-step-card">
                    <span className="docs-step-num mono">{mode.badge}</span>
                    <h3>{mode.title}</h3>
                    <p>{mode.desc}</p>
                  </div>
                ))}
              </div>
            </section>

            {/* 04. DUAL-PLANE ARCHITECTURE & ZERO-COPY PIPELINE */}
            <section id="architecture" className="docs-section">
              <div className="bento-pipeline-card">
                <span className="docs-section-eyebrow mono">{content.architecture.eyebrow}</span>
                <div className="adv-split-head docs-mt-6">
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

              <h3 className="docs-sub-heading">{content.architecture.dualPlaneTitle}</h3>
              <p className="panel-copy docs-mb-14">{content.architecture.dualPlaneLead}</p>
              <div className="docs-table-wrap">
                <table className="docs-spec-table">
                  <thead>
                    <tr>
                      {content.architecture.dualPlaneHeaders.map((h) => (
                        <th key={h}>{h}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {content.architecture.dualPlaneRows.map((row) => (
                      <tr key={row[0]}>
                        <td className="docs-td-strong">{row[0]}</td>
                        <td>{row[1]}</td>
                        <td>{row[2]}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <h3 className="docs-sub-heading">{content.architecture.routesTitle}</h3>
              <div className="docs-route-grid">
                {content.architecture.routes.map((route) => (
                  <div key={route.order} className="docs-step-card">
                    <div className="docs-route-head">
                      <span className="docs-step-num mono">{route.order}</span>
                      <span className="docs-chip mono">{route.rtt}</span>
                    </div>
                    <h3>{route.title}</h3>
                    <p>{route.detail}</p>
                  </div>
                ))}
              </div>
            </section>

            {/* 05. COMPATIBILITY MATRIX & HARDWARE BENCHMARKS */}
            <section id="compatibility" className="docs-section">
              <SectionHead
                eyebrow={content.compatibility.eyebrow}
                title={content.compatibility.heading}
                lead={content.compatibility.lead}
              />

              <div className="docs-table-wrap">
                <table className="docs-spec-table">
                  <thead>
                    <tr>
                      {content.compatibility.matrixHeaders.map((h) => (
                        <th key={h}>{h}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {content.compatibility.matrixRows.map((row) => (
                      <tr key={row.platform}>
                        <td className="docs-td-strong">{row.platform}</td>
                        <td>
                          <span className={`docs-status-pill is-${row.tone} mono`}>
                            {row.status}
                          </span>
                        </td>
                        <td>{row.detail}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <h3 className="docs-sub-heading">{content.compatibility.benchTitle}</h3>
              <p className="panel-copy docs-mb-14">{content.compatibility.benchLead}</p>
              <div className="docs-table-wrap">
                <table className="docs-spec-table">
                  <thead>
                    <tr>
                      {content.compatibility.benchHeaders.map((h) => (
                        <th key={h}>{h}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {content.compatibility.benchRows.map((row) => (
                      <tr key={row[0]}>
                        <td className="docs-td-strong mono">{row[0]}</td>
                        <td className="mono docs-td-mono">{row[1]}</td>
                        <td className="mono docs-td-mono">{row[2]}</td>
                        <td className="mono docs-td-mono">{row[3]}</td>
                        <td className="mono docs-td-mono">{row[4]}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="docs-mt-16">
                <Callout data={content.compatibility.benchNote} />
              </div>
            </section>

            {/* 06. COMPARISON TABLE */}
            <section id="compare" className="docs-section">
              <div className="docs-section-head">
                <span className="docs-section-eyebrow mono">{content.compare.eyebrow}</span>
                <div className="adv-subhead">
                  <h2 className="adv-title">{adv.compareHeading}</h2>
                  <span className="mono adv-kicker">{adv.compareKicker}</span>
                </div>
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

            {/* 07. CRYPTOGRAPHY & PROTOCOL */}
            <section id="security" className="docs-section">
              <SectionHead
                eyebrow={content.security.eyebrow}
                title={content.security.heading}
                lead={content.security.lead}
              />

              <div className="docs-card-grid">
                {content.security.kdfSteps.map((s) => (
                  <div key={s.step} className="docs-feature-card">
                    <div className="panel-title-row">
                      <KeyRound size={15} color="var(--accent)" />
                      <h3>{s.step}</h3>
                    </div>
                    <p>{s.detail}</p>
                  </div>
                ))}
              </div>

              <div className="adv-col-panel docs-mt-20">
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
                      onClick={() => setSecretKey(generate125BitPassphrase())}
                    >
                      <RefreshCw size={12} />
                      <span>{adv.regenKey}</span>
                    </button>
                  </div>
                  <div className="docs-derived-grid mono">
                    <div>
                      <span>{content.security.masterLabel}</span>
                      <strong>{derived.masterHex.slice(0, 24)}…</strong>
                    </div>
                    <div>
                      <span>{content.security.namespaceLabel}</span>
                      <strong>{derived.namespaceHex.slice(0, 24)}…</strong>
                    </div>
                    <div>
                      <span>{content.security.authLabel}</span>
                      <strong>{derived.authHex.slice(0, 24)}…</strong>
                    </div>
                  </div>
                  <p className="docs-lab-footnote">{content.security.labNote}</p>
                </div>
              </div>

              <h3 className="docs-sub-heading">{content.security.portsTitle}</h3>
              <div className="docs-table-wrap">
                <table className="docs-spec-table">
                  <thead>
                    <tr>
                      {content.security.portsHeaders.map((h) => (
                        <th key={h}>{h}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {content.security.portsRows.map((row) => (
                      <tr key={row[0]}>
                        <td className="docs-td-strong mono">{row[0]}</td>
                        <td className="mono docs-td-mono">{row[1]}</td>
                        <td>{row[2]}</td>
                        <td>{row[3]}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="docs-mt-16">
                <Callout data={content.security.relayDisclosure} />
              </div>
            </section>

            {/* 08. SELF-HOSTED BLIND RELAY RUNBOOK */}
            <section id="relay" className="docs-section">
              <SectionHead
                eyebrow={content.relay.eyebrow}
                title={content.relay.heading}
                lead={content.relay.lead}
              />

              <div className="docs-specs-strip">
                {content.relay.specs.map((item) => (
                  <div key={item.label} className="docs-spec-chip-box">
                    <span>{item.label}</span>
                    <strong className="mono">{item.value}</strong>
                  </div>
                ))}
              </div>

              <div className="docs-seg-tabs docs-mt-20" role="tablist" aria-label={content.relay.heading}>
                {content.relay.tabs.map((tab) => {
                  const selected = tab.id === relayTab;
                  return (
                    <button
                      key={tab.id}
                      type="button"
                      role="tab"
                      aria-selected={selected}
                      className={`docs-seg-tab ${selected ? "is-active" : ""}`}
                      onClick={() => setRelayTab(tab.id)}
                    >
                      {selected ? (
                        <motion.span
                          layoutId="docs-relay-tab"
                          className="docs-seg-pill"
                          transition={SPRING_PILL}
                          aria-hidden="true"
                        />
                      ) : null}
                      <span className="docs-seg-label">{tab.label}</span>
                    </button>
                  );
                })}
              </div>

              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={activeRelay.id}
                  className="docs-panel-surface docs-mt-14"
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={TWEEN_SMOOTH}
                >
                  <div className="panel-title-row">
                    <Server size={16} color="var(--text-1)" />
                    <h3>{activeRelay.label}</h3>
                  </div>
                  <p className="panel-copy">{activeRelay.summary}</p>

                  {activeRelay.code && activeRelay.codeTitle ? (
                    <CodeBlock
                      title={activeRelay.codeTitle}
                      code={activeRelay.code}
                      copyLabel={content.copyLabel}
                      copiedLabel={content.copiedLabel}
                    />
                  ) : null}

                  <ul className="docs-checklist">
                    {activeRelay.bullets.map((b) => (
                      <li key={b}>{b}</li>
                    ))}
                  </ul>

                  {activeRelay.callout ? <Callout data={activeRelay.callout} /> : null}
                </motion.div>
              </AnimatePresence>
            </section>

            {/* 09. TROUBLESHOOTING & FAQ ACCORDION */}
            <section id="faq" className="docs-section">
              <SectionHead
                eyebrow={content.faq.eyebrow}
                title={content.faq.heading}
                lead={content.faq.lead}
              />

              <div className="docs-seg-tabs docs-mb-16" role="tablist" aria-label={content.faq.heading}>
                {content.faq.categories.map((cat) => {
                  const selected = cat.id === faqCategory;
                  return (
                    <button
                      key={cat.id}
                      type="button"
                      role="tab"
                      aria-selected={selected}
                      className={`docs-seg-tab ${selected ? "is-active" : ""}`}
                      onClick={() => setFaqCategory(cat.id)}
                    >
                      {selected ? (
                        <motion.span
                          layoutId="docs-faq-cat"
                          className="docs-seg-pill"
                          transition={SPRING_PILL}
                          aria-hidden="true"
                        />
                      ) : null}
                      <span className="docs-seg-label">{cat.label}</span>
                    </button>
                  );
                })}
              </div>

              <div className="docs-faq-list">
                {filteredFaqs.map((item) => {
                  const isOpen = openFaqId === item.id;
                  return (
                    <div
                      key={item.id}
                      className={`docs-faq-item ${isOpen ? "is-open" : ""}`}
                    >
                      <button
                        type="button"
                        className="docs-faq-trigger"
                        aria-expanded={isOpen}
                        onClick={() => setOpenFaqId(isOpen ? "" : item.id)}
                      >
                        <h3>{item.q}</h3>
                        <ChevronDown
                          size={16}
                          className={`docs-faq-chevron ${isOpen ? "is-open" : ""}`}
                          aria-hidden="true"
                        />
                      </button>
                      <AnimatePresence initial={false}>
                        {isOpen ? (
                          <motion.div
                            className="docs-faq-collapse"
                            initial={{ height: 0, opacity: 0 }}
                            animate={{ height: "auto", opacity: 1 }}
                            exit={{ height: 0, opacity: 0 }}
                            transition={TWEEN_SMOOTH}
                          >
                            <div className="docs-faq-answer">
                              <p>{item.a}</p>
                              {item.command && item.commandTitle ? (
                                <CodeBlock
                                  title={item.commandTitle}
                                  code={item.command}
                                  copyLabel={content.copyLabel}
                                  copiedLabel={content.copiedLabel}
                                />
                              ) : null}
                            </div>
                          </motion.div>
                        ) : null}
                      </AnimatePresence>
                    </div>
                  );
                })}
              </div>
            </section>

            {/* FOOTER CTA RESOURCE CARD */}
            <div className="docs-footer-card">
              <div className="docs-footer-card-copy">
                <h3>{content.footerCard.title}</h3>
                <p>{content.footerCard.desc}</p>
              </div>
              <div className="docs-footer-card-actions">
                <button type="button" className="btn-primary-ink" onClick={onBackHome}>
                  <ArrowLeft size={14} />
                  <span>{content.footerCard.primaryCta}</span>
                </button>
                <div className="docs-footer-ext-links">
                  {content.footerCard.links.map((l) => (
                    <a
                      key={l.label}
                      href={l.href}
                      target="_blank"
                      rel="noopener noreferrer"
                      className="docs-ext-inline"
                    >
                      <span>{l.label}</span>
                      <ExternalLink size={12} />
                    </a>
                  ))}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
