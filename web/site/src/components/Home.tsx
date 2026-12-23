import { useEffect, useRef, useState, type ReactNode } from "react";
import { Desktop } from "../demo/Desktop";
import { AiSwitch, Compare, Console, Displays, Files, Keys, Paths, Privacy } from "../demo/Features";
import { Fit, stillMotion, useOnScreen, useScene } from "../demo/motion";
import { Edge, PhoneKeys, Tune, ZoomIn } from "../demo/Details";
import { ModePhone, useModes } from "../demo/Modes";
import { HeroPhone, PhoneFrame, SCENES } from "../demo/Phone";
import { Clicks, Rates, Reconnect, Weak } from "../demo/Speed";
import { Tablet } from "../demo/Tablet";
import { DOWNLOADS, REPO, type PlatformKind } from "../downloads";
import { HOME, type StepId } from "../homeCopy";
import type { Lang } from "../i18n";
import { CopyButton } from "./CopyButton";
import { Scenery } from "./Scenery";

type Theme = "light" | "dark";
const CODEX = "codex mcp add fastdesk -- /Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp";

/** Comes up into place the first time it is seen. */
function Rise({ children, className = "", as: Tag = "div" }: { children: ReactNode; className?: string; as?: "div" | "header" | "dl" }) {
  const ref = useRef<HTMLElement>(null);
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    const watch = new IntersectionObserver(([e]) => { if (e.isIntersecting) { setSeen(true); watch.disconnect(); } }, { rootMargin: "0px 0px -12% 0px" });
    watch.observe(ref.current!);
    return () => watch.disconnect();
  }, []);
  return <Tag ref={ref as never} className={`rise ${seen ? "seen" : ""} ${className}`}>{children}</Tag>;
}

/** The AI works on the computer, stops to ask, and gets its answer from the phone. Both show one desktop. */
const HERO = [1500, 2300, 1700, 900, 750, 260, 3800] as const;
const HERO_STAGE = [0, 1, 2, 3, 3, 4, 5] as const;

function Hero({ lang, theme, children }: { lang: Lang; theme: Theme; children: ReactNode }) {
  const c = HOME[lang].hero;
  const section = useRef<HTMLElement>(null);
  const [ready, setReady] = useState(false);
  const visible = useOnScreen(section, "0px");
  const step = useScene(HERO, visible && ready, 3);
  const stage = HERO_STAGE[step];

  useEffect(() => {
    const timer = window.setTimeout(() => setReady(true), stillMotion() ? 0 : 1500);
    // The devices leave a little faster than the land behind them.
    const move = () => section.current?.style.setProperty("--away", String(Math.min(scrollY, 1200)));
    addEventListener("scroll", move, { passive: true });
    return () => { clearTimeout(timer); removeEventListener("scroll", move); };
  }, []);

  return (
    <section ref={section} id="top" className="hero">
      <Scenery theme={theme} horizon={0.1} enter />
      <div className="wrap hero-grid">
        <h1>{c.title.map((line, i) => <span key={line}><span style={{ animationDelay: `${150 + i * 110}ms` }}>{line}</span></span>)}</h1>
        <div className="hero-text">{children}</div>
        <div className="hero-stage" role="img" aria-label={c.alt}>
          <div className="hero-screen"><div className="monitor"><div className="screen"><Fit w={1280} h={800}><Desktop lang={lang} stage={stage} /></Fit></div></div></div>
          <div className="hero-phone"><HeroPhone lang={lang} theme={theme} stage={stage} finger={step === 4 ? 1 : step === 5 ? 2 : 0} /></div>
        </div>
      </div>
    </section>
  );
}

function Speed({ lang }: { lang: Lang }) {
  const c = HOME[lang].speed;
  return (
    <section id="speed" className="speed wrap">
      <Rise as="header" className="head"><h2>{c.title}</h2><p>{c.lead}</p></Rise>
      <div className="speed-clicks">
        <div><h3>{c.clicks.title}</h3><p>{c.clicks.body}</p></div>
        <Clicks label={c.clicks.label} unit={c.clicks.unit} middle={c.clicks.middle} />
      </div>
      <div className="speed-pair">
        <div><h3>{c.rates.title}</h3><p>{c.rates.body}</p><Rates fast={c.rates.fast} slow={c.rates.slow} /></div>
        <div><h3>{c.drop.title}</h3><p>{c.drop.body}</p><Reconnect lang={lang} label={c.drop.label} /></div>
      </div>
      <div className="speed-weak">
        <h3>{c.weak.title}</h3><p>{c.weak.body}</p>
        <Weak lang={lang} panes={c.weak.panes as Parameters<typeof Weak>[0]["panes"]} />
      </div>
      <p className="fine">{c.note}</p>
    </section>
  );
}

function Modes({ lang, theme }: { lang: Lang; theme: Theme }) {
  const c = HOME[lang].modes;
  const stage = useRef<HTMLDivElement>(null);
  const on = useOnScreen(stage, "-25% 0px -25% 0px");
  const { active, pick } = useModes(on);
  const [gesture, show] = useState(-1);
  return (
    <section id="modes" className="modes wrap">
      <Rise as="header" className="head"><h2>{c.title}</h2><p>{c.lead}</p></Rise>
      <div className="modes-tabs" role="group" aria-label={c.label}>
        {c.items.map((m) => <button key={m.id} type="button" aria-pressed={active === m.id} onClick={() => pick(m.id)}>{m.name}</button>)}
      </div>
      <div ref={stage} className="stage modes-stage" aria-hidden="true">
        <Scenery theme={theme} pan={(c.items.findIndex((m) => m.id === active) - 1) * 4} />
        {c.items.map((m) => (
          <div key={m.id} className={active === m.id ? "is-on" : ""} onClick={() => pick(m.id)}>
            <ModePhone id={m.id} lang={lang} active={active === m.id} playing={on} show={show} />
          </div>
        ))}
      </div>
      <div className="modes-text">
        {c.items.map((m) => (
          <div key={m.id} className={active === m.id ? "is-on" : ""}>
            <h3>{m.name}</h3>
            <p>{m.when}</p>
            <dl>{m.gestures.map(([name, does], i) => <div key={name} className={active === m.id && gesture === i ? "on" : ""}><dt>{name}</dt><dd>{does}</dd></div>)}</dl>
          </div>
        ))}
      </div>
    </section>
  );
}

const ORDER: StepId[] = ["tap", "copy", "type", "page", "agent"];

function Steps({ lang, theme }: { lang: Lang; theme: Theme }) {
  const c = HOME[lang].steps;
  const [active, setActive] = useState<StepId>("tap");
  const list = useRef<HTMLOListElement>(null);
  const [narrow, setNarrow] = useState(() => matchMedia("(max-width: 820px)").matches);

  useEffect(() => {
    const query = matchMedia("(max-width: 820px)");
    const change = () => setNarrow(query.matches);
    query.addEventListener("change", change);
    return () => query.removeEventListener("change", change);
  }, []);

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
      <Rise as="header" className="head">
        <h2>{c.title}</h2>
        <p>{c.lead}</p>
      </Rise>
      <div className="steps-grid">
        <ol ref={list} className="steps-list">
          {c.items.map((s) => (
            <li key={s.id} data-step={s.id} className={active === s.id ? "is-active" : ""}>
              <h3>{s.title}</h3>
              <p>{s.body}</p>
              {s.note ? <p className="fine">{s.note}</p> : null}
              {narrow ? <InlineStage id={s.id} lang={lang} title={s.title} /> : null}
            </li>
          ))}
        </ol>
        {narrow ? null : (
          <div className={`stage stage-sticky at-${active}`} aria-hidden="true">
            <Scenery theme={theme} pan={(ORDER.indexOf(active) - 2) * 3.2} />
            <div className="phone-stack">
              {ORDER.map((id) => {
                const Scene = SCENES[id];
                return <PhoneFrame key={id} night={id === "agent"} className={active === id ? "is-on" : ""}><Scene lang={lang} playing={active === id} /></PhoneFrame>;
              })}
            </div>
          </div>
        )}
      </div>
    </section>
  );
}

function InlineStage({ id, lang, title }: { id: StepId; lang: Lang; title: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const on = useOnScreen(ref);
  const Scene = SCENES[id];
  return (
    <div ref={ref} className={`stage stage-inline at-${id}`} role="img" aria-label={title}>
      <div className="phone-stack"><PhoneFrame night={id === "agent"} className="is-on"><Scene lang={lang} playing={on} /></PhoneFrame></div>
    </div>
  );
}

const FEATURES = [Displays, Files, Privacy, Keys];
const DETAILS = [ZoomIn, Edge, PhoneKeys, Tune];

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
      <Hero lang={lang} theme={theme}>
        <p>{c.hero.lead}</p>
        <div className="actions">
          <a className="button" href={mine.url}>{mine.button[lang]}</a>
          <a className="link" href={REPO} target="_blank" rel="noreferrer">{c.hero.source}</a>
        </div>
        <p className="fine">{c.hero.facts}</p>
      </Hero>

      <Speed lang={lang} />
      <Modes lang={lang} theme={theme} />
      <Steps lang={lang} theme={theme} />
      <dl className="four details wrap">
        {c.details.map((r, i) => {
          const Demo = DETAILS[i];
          return <div key={r.title}><dt>{r.title}</dt><dd>{r.body}</dd><dd className="four-demo" aria-hidden="true"><Demo lang={lang} /></dd></div>;
        })}
      </dl>

      <section id="ipad" className="ipad">
        <Tablet lang={lang} theme={theme}>
          <header className="head wrap">
            <h2>{c.ipad.title}</h2>
            <p>{c.ipad.body}</p>
          </header>
        </Tablet>
      </section>

      <section id="desktop" className="desk wrap">
        <Rise as="header" className="head">
          <h2>{c.desk.title}</h2>
          <p>{c.desk.body}</p>
        </Rise>
        <Rise><Console lang={lang} theme={theme} alt={c.desk.alt} /></Rise>
        <dl className="four">
          {c.desk.list.map((r, i) => {
            const Demo = FEATURES[i];
            return <div key={r.title}><dt>{r.title}</dt><dd>{r.body}</dd><dd className="four-demo" aria-hidden="true"><Demo lang={lang} theme={theme} /></dd></div>;
          })}
        </dl>
        <div className="chroma">
          <div>
            <h3>{c.desk.chromaTitle}</h3>
            <p>{c.desk.chromaBody}</p>
            <p className="fine">{c.desk.chromaNote}</p>
          </div>
          <Compare lang={lang} full={c.desk.full} half={c.desk.half} label={c.desk.compare} />
        </div>
      </section>

      <section id="ai" className="ai wrap">
        <Rise>
          <h2>{c.ai.title}</h2>
          <p>{c.ai.body}</p>
          <ul>{c.ai.points.map((p) => <li key={p}>{p}</li>)}</ul>
          <div className="command">
            <span>{c.ai.command}</span>
            <code>{CODEX}</code>
            <CopyButton text={CODEX} label={c.ai.copy} done={c.ai.copied} />
          </div>
          <a className="link" href="/docs#ai" onClick={docs("ai")}>{c.ai.link}</a>
        </Rise>
        <div className="ai-shot"><Scenery theme={theme} pan={5} /><AiSwitch lang={lang} theme={theme} alt={c.ai.alt} /></div>
      </section>

      <section id="trust" className="trust wrap">
        <h2>{c.trust.title}</h2>
        <Paths copy={c.trust.paths} />
        <dl>
          {c.trust.rows.map((r) => (
            <div key={r.title}><dt>{r.title}</dt><dd>{r.body}</dd></div>
          ))}
        </dl>
      </section>

      <section id="downloads" className="downloads">
        <div className="wrap">
          <Rise as="header" className="head">
            <h2>{c.download.title}</h2>
            <p>{c.download.lead}</p>
          </Rise>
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
        <Scenery theme={theme} horizon={0.02} className="ending" />
      </section>
    </div>
  );
}
