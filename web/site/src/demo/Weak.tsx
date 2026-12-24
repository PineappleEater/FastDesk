import { useEffect, useRef, type RefObject } from "react";
import type { Lang } from "../i18n";
import { Page, Taskbar, Window } from "./Desktop";
import { Fit, pace, stillMotion, useOnScreen } from "./motion";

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
          <Fit w={460} h={330}><div className="d-screen" aria-hidden="true" style={{ width: 460, height: 330 }}><Window title={lang === "zh" ? "浏览器" : "Browser"} max><Page lang={lang} /></Window><Taskbar lang={lang} on={2} /></div></Fit>
          <figcaption><b>{p.name}</b><span>{p.fact}</span></figcaption>
        </figure>
      ))}
    </div>
  );
}
