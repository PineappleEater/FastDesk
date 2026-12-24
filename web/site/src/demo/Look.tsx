import { useEffect, useRef, useState, type CSSProperties } from "react";
import { HOME } from "../homeCopy";
import type { Lang } from "../i18n";
import { Fit, stillMotion, useOnScreen } from "./motion";
import { PhoneFrame, shot } from "./Phone";

const Lights = () => <span className="lights" aria-hidden="true"><i /><i /><i /></span>;

/** A window of the desktop app: glass over whatever lies behind it. */
export function GlassWindow({ children, className = "", style }: { children: React.ReactNode; className?: string; style?: CSSProperties }) {
  return <div className={`glass-window ${className}`} style={style}><Fit w={1180} h={760}>{children}<Lights /></Fit></div>;
}

/** The desktop app's own interface in a frame, open at Settings → Appearance. */
export function LiveApp({ lang, theme }: { lang: Lang; theme: string }) {
  const c = HOME[lang].look;
  const box = useRef<HTMLDivElement>(null);
  const near = useOnScreen(box, "600px 0px 600px 0px");
  const [wanted, want] = useState(false);
  const [ready, setReady] = useState(false);
  useEffect(() => { if (near) want(true); }, [near]);
  useEffect(() => {
    setReady(false);
    const hear = (e: MessageEvent) => { if (e.origin === location.origin && e.data === "fastdesk-app-ready") setReady(true); };
    addEventListener("message", hear);
    return () => removeEventListener("message", hear);
  }, [lang, theme]);
  return (
    <div ref={box}>
      <GlassWindow>
        {wanted ? <iframe key={lang + theme} className={ready ? "on" : ""} title={c.frame} src={`/app?lang=${lang}&theme=${theme}`} width={1180} height={760} tabIndex={-1} /> : null}
      </GlassWindow>
    </div>
  );
}

/** The phone's own glass panels, as iOS draws them. */
export function useGlassPanels({ lang, theme }: { lang: Lang; theme: string }) {
  const c = HOME[lang].look.glass;
  const box = useRef<HTMLDivElement>(null);
  const seen = useOnScreen(box);
  const [tab, setTab] = useState(0);
  const [held, hold] = useState(false);
  useEffect(() => {
    if (!seen || held || stillMotion()) return;
    const timer = setInterval(() => setTab((t) => (t + 1) % c.tabs.length), 3200);
    return () => clearInterval(timer);
  }, [seen, held, c]);
  return {
    phone: (
      <div ref={box} role="img" aria-label={c.alt}>
        <PhoneFrame night={theme === "dark"}>{c.tabs.map(([id], i) => <img key={id} className={`g-panel ${i === tab ? "on" : ""}`} src={shot(`glass-${id}-${lang}-${theme}`)} alt="" loading="lazy" />)}</PhoneFrame>
      </div>
    ),
    tabs: (
      <div className="tabs" role="group" aria-label={c.label}>
        {c.tabs.map(([id, name], i) => <button key={id} type="button" aria-pressed={i === tab} onClick={() => { setTab(i); hold(true); }}>{name}</button>)}
      </div>
    ),
  };
}
