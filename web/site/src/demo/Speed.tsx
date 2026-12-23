import { useEffect, useRef, type CSSProperties, type RefObject } from "react";
import type { Lang } from "../i18n";
import { Handbook, Taskbar, Terminal, Window } from "./Desktop";
import { Fit, pace, stillMotion, useOnScreen, useScene } from "./motion";
import { PhoneFrame, Picture, shot } from "./Phone";

/** From click to the new picture arriving, in ms, for all 24 clicks of one recorded session (2026-12-22). */
const CLICKS = [34.5, 34, 21.9, 31, 37.7, 46.3, 28.3, 35.8, 31.9, 32.7, 24.6, 44.5, 24.9, 19, 31.8, 24.2, 77.7, 82.8, 28, 75.9, 30.1, 20.6, 30.6, 23.2];
const MIDDLE = 31;
const LAST = 90;
const at = (ms: number) => 30 + (ms / LAST) * 700;
const DOTS = (() => {
  const piles: Record<number, number> = {};
  return [...CLICKS].sort((a, b) => a - b).map((ms) => {
    const pile = Math.round(ms / 3.4);
    piles[pile] = (piles[pile] ?? 0) + 1;
    return { ms, x: at(pile * 3.4), y: 262 - (piles[pile] - 1) * 25 };
  });
})();

/** Calls back on every frame with the seconds since it came into view. */
function useClock(ref: RefObject<HTMLElement | null>, draw: (seconds: number) => void) {
  const on = useOnScreen(ref, "-8% 0px -8% 0px");
  const latest = useRef(draw);
  latest.current = draw;
  useEffect(() => {
    if (!on || stillMotion()) return;
    const from = performance.now();
    let frame = requestAnimationFrame(function next(now) {
      latest.current((now - from) / 1000 / pace());
      frame = requestAnimationFrame(next);
    });
    return () => cancelAnimationFrame(frame);
  }, [on]);
}

/** Replays the clicks at a fiftieth of their speed. Each dot lands when its picture did. */
export function Clicks({ label, unit, middle }: { label: string; unit: string; middle: string }) {
  const box = useRef<HTMLDivElement>(null);
  useClock(box, (t) => {
    const ms = Math.min((t % 8.5) * 20, LAST);
    const el = box.current!;
    el.style.setProperty("--x", `${at(ms)}px`);
    el.classList.toggle("done", ms >= LAST);
    el.querySelector(".clicks-now")!.textContent = `${Math.round(ms)} ${unit}`;
    el.querySelectorAll<SVGElement>("[data-ms]").forEach((dot) => dot.classList.toggle("on", ms >= Number(dot.dataset.ms)));
  });
  return (
    <div ref={box} className="clicks done">
      <svg viewBox="0 0 760 330" role="img" aria-label={label}>
        <defs><linearGradient id="click-ink" gradientUnits="userSpaceOnUse" x1={at(15)} y1="0" x2={at(85)} y2="0"><stop stopColor="#ff782a" /><stop offset=".4" stopColor="#ed254e" /><stop offset="1" stopColor="#a634ac" /></linearGradient></defs>
        <path className="axis" d={`M${at(0)} 282H${at(LAST)}`} />
        {[0, 20, 40, 60, 80].map((ms) => <g key={ms}><path className="axis" d={`M${at(ms)} 282v8`} /><text x={at(ms)} y="316" textAnchor="middle">{ms}</text></g>)}
        <g className="clicks-middle"><path d={`M${at(MIDDLE)} 282V44`} /><text x={at(MIDDLE) + 12} y="56">{middle}</text></g>
        {DOTS.map((d, i) => <circle key={i} data-ms={d.ms} className="on" cx={d.x} cy={d.y} r="10.5" fill="url(#click-ink)" />)}
        <g className="clicks-head"><path d="M0 282V34" /><text className="clicks-now" x="0" y="22" textAnchor="middle" /></g>
      </svg>
    </div>
  );
}

/** A window dragged across for half a second, shown ten times slower. Every shape is one picture that arrived. */
const SWEEP = 5;
const ROUND = 7.5;
function Lane({ count, name, ours }: { count: number; name: string; ours?: boolean }) {
  const each = SWEEP / count;
  return (
    <div className={`lane ${ours ? "ours" : ""}`}>
      <p>{name}</p>
      <svg viewBox="0 0 600 92" aria-hidden="true">
        {Array.from({ length: count }, (_, i) => {
          const t = i / (count - 1);
          return (
            <g key={i} className={i === count - 1 ? "last" : ""} transform={`translate(${2 + t * t * (3 - 2 * t) * 474} 6)`} style={{ animationDelay: `${i * each}s` } as CSSProperties}>
              <rect width="122" height="80" rx="7" /><path d="M0 18h122" />
            </g>
          );
        })}
      </svg>
    </div>
  );
}
export function Rates({ fast, slow }: { fast: string; slow: string }) {
  const box = useRef<HTMLDivElement>(null);
  const on = useOnScreen(box, "0px");
  return <div ref={box} className={`rates ${on ? "" : "paused"}`} style={{ "--round": `${ROUND}s` } as CSSProperties}><Lane count={60} name={fast} ours /><Lane count={15} name={slow} /></div>;
}

const DROP = [1900, 2300, 2800] as const;
/** The last picture stays while the phone finds its way back. */
export function Reconnect({ lang, label }: { lang: Lang; label: string }) {
  const box = useRef<HTMLDivElement>(null);
  const step = useScene(DROP, useOnScreen(box, "-8% 0px -8% 0px"), 1);
  return (
    <div ref={box} className="stage drop" role="img" aria-label={label}>
      <PhoneFrame>
        <Picture h={765}><Window title={lang === "zh" ? "终端" : "Terminal"} dark max><Terminal lang={lang} stage={step === 2 ? 3 : 2} /></Window><Taskbar lang={lang} on={3} /></Picture>
        <img className="p-ui" src={shot(`ui-touch-${lang}-light`)} alt="" loading="lazy" />
        <div className={`p-lost ${step === 1 ? "on" : ""}`}>
          <p><i />{lang === "zh" ? "正在重新连接" : "Reconnecting"}<svg viewBox="0 0 20 20"><path d="M16 10a6 6 0 11-1.8-4.3M16 2.5v4h-4" /></svg><svg viewBox="0 0 20 20"><path d="M5 5l10 10M15 5L5 15" /></svg></p>
        </div>
      </PhoneFrame>
    </div>
  );
}

/** Where the page stands after t seconds, for someone reading at an easy pace. */
const READ = [[0, 0], [0.9, 0], [2, 240], [2.7, 240], [3.8, 520], [4.5, 520], [5.6, 760], [7, 760], [8.3, 330], [9, 330], [10.2, 0], [11, 0]];
function reading(t: number) {
  const s = ((t % 11) + 11) % 11;
  const i = READ.findIndex((r) => r[0] > s);
  const [a, from] = READ[i - 1];
  const [b, to] = READ[i];
  const p = (s - a) / (b - a);
  return from + (to - from) * p * p * (3 - 2 * p);
}
type Pane = { name: string; fact: string };
/** The same page on the computer and over a poor link, with the frame rates and delays that were measured. */
export function Weak({ lang, panes }: { lang: Lang; panes: [Pane, Pane, Pane] }) {
  const box = useRef<HTMLDivElement>(null);
  const pages = useRef<{ el: HTMLElement; share: number }[]>([]);
  useEffect(() => {
    // The page is longer in one language, so everything is a share of what lies below the window.
    pages.current = [...box.current!.querySelectorAll<HTMLElement>(".d-page")].map((el) => ({ el, share: (el.offsetHeight + 52 - el.parentElement!.clientHeight) / 760 }));
  }, [lang]);
  useClock(box, (t) => {
    const seen = [t, Math.floor(t * 58) / 58 - 0.16, Math.floor(t * 3) / 3 - 5.7];
    pages.current.forEach(({ el, share }, i) => { el.style.transform = `translateY(${(-reading(Math.max(seen[i], 0)) * share).toFixed(1)}px)`; });
  });
  return (
    <div ref={box} className="weak">
      {panes.map((p, i) => (
        <figure key={p.name} className={i === 1 ? "ours" : ""}>
          <Fit w={460} h={330}><div className="d-screen" aria-hidden="true" style={{ width: 460, height: 330 }}><Window title={lang === "zh" ? "浏览器" : "Browser"} max><Handbook lang={lang} /></Window><Taskbar lang={lang} on={2} /></div></Fit>
          <figcaption><b>{p.name}</b><span>{p.fact}</span></figcaption>
        </figure>
      ))}
    </div>
  );
}
