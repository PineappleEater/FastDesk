import { useEffect, useRef, useState } from "react";
import { DOWNLOADS, REPO, type PlatformKind } from "../downloads";
import { HOME, type StepId } from "../homeCopy";
import type { Lang } from "../i18n";
import { CopyButton } from "./CopyButton";

type Theme = "light" | "dark";
const CODEX = "codex mcp add fastdesk -- /Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp";
const shot = (name: string) => `/shots/${name}.webp`;

function Phone({ src, alt, children, eager }: { src: string; alt: string; children?: React.ReactNode; eager?: boolean }) {
  return (
    <div className="phone">
      <img src={src} alt={alt} width={880} height={1912} loading={eager ? "eager" : "lazy"} />
      {children}
      <span className="phone-island" aria-hidden="true" />
    </div>
  );
}

/** Where the finger lands beside the button, in the coordinates of the 440 × 956 screenshot. */
function Finger() {
  return (
    <svg className="finger" viewBox="0 0 440 956" aria-hidden="true">
      <circle cx="273" cy="177" r="21" />
      <rect x="235" y="141" width="32" height="32" rx="7" />
    </svg>
  );
}

function Steps({ lang }: { lang: Lang }) {
  const c = HOME[lang].steps;
  const [active, setActive] = useState<StepId>("tap");
  const list = useRef<HTMLOListElement>(null);

  // The step nearest to the middle of the window decides what the phone shows.
  useEffect(() => {
    const seen = new IntersectionObserver(
      (entries) => entries.forEach((e) => e.isIntersecting && setActive((e.target as HTMLElement).dataset.step as StepId)),
      { rootMargin: "-46% 0px -46% 0px" },
    );
    list.current?.querySelectorAll("[data-step]").forEach((el) => seen.observe(el));
    return () => seen.disconnect();
  }, []);

  return (
    <section id="phone" className="steps wrap">
      <header className="head">
        <h2>{c.title}</h2>
        <p>{c.lead}</p>
      </header>
      <div className="steps-grid">
        <ol ref={list} className="steps-list">
          {c.items.map((s) => (
            <li key={s.id} data-step={s.id} className={active === s.id ? "is-active" : ""}>
              <h3>{s.title}</h3>
              <p>{s.body}</p>
              {s.note ? <p className="fine">{s.note}</p> : null}
              <div className={`stage stage-inline at-${s.id}`}>
                <Phone src={shot(`phone-${s.id}-${lang}`)} alt={s.title}>{s.id === "tap" ? <Finger /> : null}</Phone>
              </div>
            </li>
          ))}
        </ol>
        <div className={`stage stage-sticky at-${active}`} aria-hidden="true">
          <div className="phone">
            {c.items.map((s) => (
              <img key={s.id} src={shot(`phone-${s.id}-${lang}`)} alt="" width={880} height={1912} className={active === s.id ? "is-on" : ""} />
            ))}
            {active === "tap" ? <Finger /> : null}
            <span className="phone-island" />
          </div>
        </div>
      </div>
    </section>
  );
}

export function Home({ lang, theme, os, onOpenDocs }: { lang: Lang; theme: Theme; os: PlatformKind; onOpenDocs: (hash?: string) => void }) {
  const c = HOME[lang];
  const mine = DOWNLOADS.find((d) => d.id === os) ?? DOWNLOADS[0];
  const ordered = [mine, ...DOWNLOADS.filter((d) => d !== mine)];
  const docs = (hash: string) => (e: React.MouseEvent) => {
    e.preventDefault();
    onOpenDocs(hash);
  };

  return (
    <div className="home">
      <section id="top" className="hero">
        <div className="hero-land" aria-hidden="true" />
        <div className="wrap hero-text">
          <h1>{c.hero.title.map((line) => <span key={line}>{line}</span>)}</h1>
          <p>{c.hero.lead}</p>
          <div className="actions">
            <a className="button" href={mine.url}>{mine.button[lang]}</a>
            <a className="link" href={REPO} target="_blank" rel="noreferrer">{c.hero.source}</a>
          </div>
          <p className="fine">{c.hero.facts}</p>
        </div>
        <div className="wrap hero-stage" role="img" aria-label={c.hero.alt}>
          <div className="screen"><img src={shot(`desktop-${lang}-${theme}`)} alt="" width={2000} height={1250} /></div>
          <Phone src={shot(`phone-agent-${lang}`)} alt="" eager />
        </div>
      </section>

      <Steps lang={lang} />

      <section id="ipad" className="ipad">
        <div className="wrap">
          <header className="head">
            <h2>{c.ipad.title}</h2>
            <p>{c.ipad.body}</p>
          </header>
          <div className="tablet"><img src={shot(`ipad-${lang}-${theme}`)} alt={c.ipad.alt} width={2420} height={1668} loading="lazy" /></div>
        </div>
      </section>

      <section id="desktop" className="desk wrap">
        <header className="head">
          <h2>{c.desk.title}</h2>
          <p>{c.desk.body}</p>
        </header>
        <img className="console" src={shot(`console-${lang}-${theme}`)} alt={c.desk.alt} width={2360} height={1520} loading="lazy" />
        <dl className="four">
          {c.desk.list.map((r) => (
            <div key={r.title}><dt>{r.title}</dt><dd>{r.body}</dd></div>
          ))}
        </dl>
        <div className="chroma">
          <div>
            <h3>{c.desk.chromaTitle}</h3>
            <p>{c.desk.chromaBody}</p>
            <p className="fine">{c.desk.chromaNote}</p>
          </div>
          <figure>
            <img src={`/shots/chroma-444-${lang}.png`} alt="" width={150} height={66} loading="lazy" />
            <figcaption>{c.desk.full}</figcaption>
          </figure>
          <figure>
            <img src={`/shots/chroma-420-${lang}.png`} alt="" width={150} height={66} loading="lazy" />
            <figcaption>{c.desk.half}</figcaption>
          </figure>
        </div>
      </section>

      <section id="ai" className="ai wrap">
        <div>
          <h2>{c.ai.title}</h2>
          <p>{c.ai.body}</p>
          <ul>{c.ai.points.map((p) => <li key={p}>{p}</li>)}</ul>
          <div className="command">
            <span>{c.ai.command}</span>
            <code>{CODEX}</code>
            <CopyButton text={CODEX} label={c.ai.copy} done={c.ai.copied} />
          </div>
          <a className="link" href="/docs#ai" onClick={docs("ai")}>{c.ai.link}</a>
        </div>
        <div className="ai-shot"><img src={shot(`ai-${lang}-${theme}`)} alt={c.ai.alt} width={940} height={860} loading="lazy" /></div>
      </section>

      <section id="trust" className="trust wrap">
        <h2>{c.trust.title}</h2>
        <dl>
          {c.trust.rows.map((r) => (
            <div key={r.title}><dt>{r.title}</dt><dd>{r.body}</dd></div>
          ))}
        </dl>
      </section>

      <section id="downloads" className="downloads">
        <div className="wrap">
          <header className="head">
            <h2>{c.download.title}</h2>
            <p>{c.download.lead}</p>
          </header>
          <ul>
            {ordered.map((d) => (
              <li key={d.id}>
                <div>
                  <h3>{d.name}{d === mine ? <span>{c.download.yours}</span> : null}</h3>
                  <p>{d.needs[lang]}</p>
                </div>
                <p>{d.note[lang]}</p>
                <a className={d === mine ? "button" : "button quiet"} href={d.url} aria-label={d.button[lang]}>
                  {lang === "zh" ? "下载" : "Download"} {d.file}
                </a>
              </li>
            ))}
          </ul>
          <p className="more">
            <a className="link" href="/docs#quickstart" onClick={docs("quickstart")}>{c.download.help}</a>
            <a className="link" href={`${REPO}/releases`} target="_blank" rel="noreferrer">{c.download.all}</a>
          </p>
        </div>
      </section>
    </div>
  );
}
