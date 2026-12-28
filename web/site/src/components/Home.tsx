import { ClipboardList, FolderOpen, Keyboard, Laptop, LockOpen, Monitor, MonitorOff, Network, Power, SquareTerminal } from "lucide-react";
import { useRef, useState, type CSSProperties, type MouseEvent, type ReactNode } from "react";
import { Desktop } from "../demo/Desktop";
import { Filters } from "../demo/Filters";
import { useGlassPanels, GlassWindow, LiveApp } from "../demo/Look";
import { useOnScreen } from "../demo/motion";
import { ModePhone, useModes } from "../demo/Modes";
import { SWIPES, SwipeDevices, useSwipes } from "../demo/Swipes";
import { HeroPhone, shot, useTour } from "../demo/Phone";
import { Quality } from "../demo/Quality";
import { Tablet } from "../demo/Tablet";
import { Weak } from "../demo/Weak";
import { DOWNLOADS, REPO, type PlatformKind } from "../downloads";
import { HOME } from "../homeCopy";
import type { Lang } from "../i18n";
import { CopyButton } from "./CopyButton";
import { Scenery } from "./Scenery";

type Theme = "light" | "dark";
type Pick = { lang: Lang; theme: Theme };

/** The desktop app and the phone app, both on the same computer. */
function Stage({ lang, theme }: Pick) {
  const box = useRef<HTMLDivElement>(null);
  const tour = useTour(useOnScreen(box, "0px 0px 0px 0px"));
  return (
    <div ref={box} className="hero-stage" role="img" aria-label={HOME[lang].hero.alt}>
      <GlassWindow>
        <img className="p-ui" src={shot(`console-${lang}-${theme}`)} alt="" />
        <div className="c-preview"><div><Desktop lang={lang} scroll={tour.scroll} game={tour.game} /></div></div>
      </GlassWindow>
      <div className="hero-phone"><HeroPhone lang={lang} theme={theme} tour={tour} /></div>
    </div>
  );
}

const Head = ({ title, children }: { title: string; children?: ReactNode }) => (
  <header className="head"><h2>{title}</h2>{children ? <p>{children}</p> : null}</header>
);

/** A name with a plain description under it, in columns. */
const Points = ({ rows, className = "" }: { rows: [string, string][]; className?: string }) => (
  <dl className={`points ${className}`}>{rows.map(([name, text]) => <div key={name}><dt>{name}</dt><dd>{text}</dd></div>)}</dl>
);

function Phones({ lang, theme }: Pick) {
  const c = HOME[lang].phone;
  const stage = useRef<HTMLDivElement>(null);
  const on = useOnScreen(stage, "-25% 0px -25% 0px");
  const { active, auto, length, pick } = useModes(on);
  const [gesture, show] = useState(-1);
  const at = c.items.findIndex((m) => m.id === active);
  return (
    <section id="phone" className="part wrap">
      <Head title={c.title}>{c.lead}</Head>
      <div className="modes">
        <div className="modes-list" role="group" aria-label={c.label}>
          {c.items.map((m) => (
            <button key={m.id} type="button" aria-pressed={active === m.id} className={active === m.id ? "on" : ""} onClick={() => pick(m.id)}>
              <span className="modes-time" key={`${active}${auto}`} style={{ "--t": auto && active === m.id ? `${length}ms` : "0s" } as CSSProperties} />
              <b>{m.name}</b>
              <span className="modes-more"><span>
                <span>{m.when}</span>
                <span className="gestures">{m.gestures.map(([name, does], i) => <span key={name} className={active === m.id && gesture === i ? "on" : ""}><em>{name}</em><i>{does}</i></span>)}</span>
              </span></span>
            </button>
          ))}
        </div>
        <div ref={stage} className="stage" aria-hidden="true">
          <Scenery theme={theme} pan={(at - 1) * 4} />
          <ModePhone lang={lang} active={active} playing={on} show={show} />
        </div>
      </div>
      <Points rows={c.rows} />
      <Swipes lang={lang} theme={theme} />
    </section>
  );
}

/** Three fingers on a phone that shows Windows and on a tablet that shows a Mac. */
function Swipes({ lang, theme }: Pick) {
  const c = HOME[lang].phone.swipes;
  const stage = useRef<HTMLDivElement>(null);
  const on = useOnScreen(stage, "-25% 0px -25% 0px");
  const { active, auto, length, pick } = useSwipes(on);
  return (
    <div className="swipes">
      <h3>{c.title}</h3>
      <p>{c.lead}</p>
      <div ref={stage} className="stage" aria-hidden="true">
        <Scenery theme={theme} pan={3} />
        <SwipeDevices lang={lang} theme={theme} id={active} playing={on} />
      </div>
      <div className="swipes-list">
        {c.items.map(([name, windows, mac], i) => (
          <button key={name} type="button" aria-pressed={active === SWIPES[i]} className={active === SWIPES[i] ? "on" : ""} onClick={() => pick(SWIPES[i])}>
            <span className="modes-time" key={`${active}${auto}`} style={{ "--t": auto && active === SWIPES[i] ? `${length}ms` : "0s" } as CSSProperties} />
            <b>{name}</b>
            <span><i>Windows</i><i>{windows}</i></span>
            <span><i>Mac</i><i>{mac}</i></span>
          </button>
        ))}
      </div>
      <p className="fine">{c.fine}</p>
    </div>
  );
}

function Look({ lang, theme }: Pick) {
  const c = HOME[lang].look;
  const { phone, tabs } = useGlassPanels({ lang, theme });
  return (
    <section id="look" className="part wrap">
      <Head title={c.title}>{c.lead}</Head>
      <div className="stage look-stage"><Scenery theme={theme} pan={-3} /><LiveApp lang={lang} theme={theme} /></div>
      <p className="fine under">{c.live}</p>
      <Points rows={c.rows} className="four" />
      <div className="split">
        <div className="stage"><Scenery theme={theme} pan={4} />{phone}</div>
        <div className="split-text"><h3>{c.glass.title}</h3><p>{c.glass.body}</p>{tabs}</div>
      </div>
      <Filters lang={lang} theme={theme} />
    </section>
  );
}

const ICONS = [Monitor, FolderOpen, ClipboardList, MonitorOff, Keyboard, SquareTerminal, Network, Power, LockOpen];

/** Both ends, the direct line between them and the way round through a relay. */
function Route({ lang }: { lang: Lang }) {
  const c = HOME[lang].trust;
  return (
    <div className="route" role="img" aria-label={`${c.here}, ${c.direct}, ${c.there}. ${c.relay}: ${c.sealed}`}>
      <div><Laptop /><b>{c.here}</b></div>
      <div className="route-lines">
        <span className="direct"><i /><b>{c.direct}</b></span>
        <span className="relay"><b>{c.relay}</b><small>{c.sealed}</small></span>
      </div>
      <div><Monitor /><b>{c.there}</b></div>
    </div>
  );
}

export function Home({ lang, theme, os, onOpenDocs }: Pick & { os: PlatformKind; onOpenDocs: (hash?: string) => void }) {
  const c = HOME[lang];
  const mine = DOWNLOADS.find((d) => d.id === os) ?? DOWNLOADS[0];
  const ordered = [mine, ...DOWNLOADS.filter((d) => d !== mine)];
  const docs = (hash: string) => (e: MouseEvent) => {
    e.preventDefault();
    onOpenDocs(hash);
  };

  return (
    <div className="home">
      <section id="top" className="hero">
        <Scenery theme={theme} horizon={0.1} enter />
        <div className="wrap">
          <h1>{c.hero.title}</h1>
          <p className="hero-lead">{c.hero.lead.split(/(?<=，)/).map((part) => <span key={part}>{part}</span>)}</p>
          <div className="actions">
            <a
              className="button"
              href={mine.url}
              target={mine.external ? "_blank" : undefined}
              rel={mine.external ? "noreferrer" : undefined}
            >
              {mine.button[lang]}
            </a>
            <a className="button quiet" href={REPO} target="_blank" rel="noreferrer">{c.hero.source}</a>
          </div>
          <p className="fine">{c.hero.facts}</p>
          <Stage lang={lang} theme={theme} />
        </div>
      </section>

      <section id="quality" className="part wrap">
        <Head title={c.quality.title}>{c.quality.lead}</Head>
        <Quality lang={lang} />
        <dl className="specs">{c.quality.specs.map(([name, value]) => <div key={name}><dt>{name}</dt><dd>{value}</dd></div>)}</dl>
        <Points rows={c.quality.rows} />
      </section>

      <section id="weak" className="part wrap">
        <Head title={c.weak.title}>{c.weak.lead}</Head>
        <Weak lang={lang} panes={c.weak.panes as Parameters<typeof Weak>[0]["panes"]} />
        <p className="fine under">{c.weak.demo}{lang === "zh" ? "。" : ". "}<a className="link" href={`${REPO}/blob/main/docs/WEAK_NETWORK_TESTING.md`} target="_blank" rel="noreferrer">{c.weak.link}</a></p>
        <Points rows={c.weak.rows} />
      </section>

      <Phones lang={lang} theme={theme} />

      <section id="ipad" className="part wrap">
        <Head title={c.ipad.title}>{c.ipad.lead}</Head>
        <div className="stage ipad-stage"><Scenery theme={theme} pan={-5} /><Tablet lang={lang} theme={theme} alt={c.ipad.alt} /></div>
      </section>

      <Look lang={lang} theme={theme} />

      <section id="more" className="part wrap">
        <Head title={c.more.title} />
        <dl className="points icons">{c.more.rows.map(([name, text], i) => { const Icon = ICONS[i]; return <div key={name}><dt><Icon />{name}</dt><dd>{text}</dd></div>; })}</dl>
      </section>

      <section id="ai" className="part wrap">
        <div className="split turned">
          <div className="split-text">
            <h2>{c.ai.title}</h2>
            <p>{c.ai.lead}</p>
            <Points rows={c.ai.rows} className="stacked" />
            <div className="command">
              <span>{c.ai.command}</span>
              <code>codex mcp add fastdesk -- /Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp</code>
              <CopyButton label={lang === "zh" ? "复制" : "Copy"} done={lang === "zh" ? "已复制" : "Copied"} text="codex mcp add fastdesk -- /Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp" />
            </div>
            <a className="link" href="/docs#ai" onClick={docs("ai")}>{c.ai.link}</a>
          </div>
          <div className="stage"><Scenery theme={theme} pan={5} /><div className="ai-page"><img src={shot(`ai1-${lang}-${theme}`)} alt={c.ai.alt} width={932} height={860} loading="lazy" /></div></div>
        </div>
      </section>

      <section id="trust" className="part wrap">
        <Head title={c.trust.title}>{c.trust.lead}</Head>
        <Route lang={lang} />
        <Points rows={c.trust.rows} className="four" />
      </section>

      <section id="downloads" className="downloads">
        <div className="wrap">
          <Head title={c.download.title}>{c.download.lead}</Head>
          <ul>
            {ordered.map((d) => (
              <li key={d.id}>
                <div>
                  <h3>{d.name}{d === mine ? <span>{c.download.yours}</span> : null}</h3>
                  <p>{d.needs[lang]}</p>
                </div>
                <p>{d.note[lang]}</p>
                <div className="download-action">
                  {d.pending ? (
                    <span className="button quiet pending" aria-disabled="true">
                      {d.actionLabel?.[lang] ?? `${lang === "zh" ? "下载" : "Download"} ${d.file}`}
                    </span>
                  ) : (
                    <a
                      className={d === mine ? "button" : "button quiet"}
                      href={d.url}
                      target={d.external ? "_blank" : undefined}
                      rel={d.external ? "noreferrer" : undefined}
                      aria-label={d.button[lang]}
                    >
                      {d.actionLabel?.[lang] ?? `${lang === "zh" ? "下载" : "Download"} ${d.file}`}
                    </a>
                  )}
                  {d.secondary ? (
                    <a className="link download-alt" href={d.secondary.url}>
                      {d.secondary.label[lang]}
                    </a>
                  ) : null}
                </div>
              </li>
            ))}
          </ul>
          <p className="more">
            <a className="link" href="/docs#quickstart" onClick={docs("quickstart")}>{c.download.help}</a>
            <a className="link" href={`${REPO}/releases`} target="_blank" rel="noreferrer">{c.download.all}</a>
          </p>
          <div id="faq" className="faq">
            <h2>{c.faq.title}</h2>
            <div>{c.faq.items.map(([q, a]) => <details key={q}><summary>{q}</summary><p>{a}</p></details>)}</div>
          </div>
        </div>
        <Scenery theme={theme} horizon={0.02} className="ending" />
      </section>
    </div>
  );
}
