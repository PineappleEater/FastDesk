import { useEffect, useRef, useState } from "react";
import type { Lang } from "../i18n";
import { Cursor, Desktop, Taskbar } from "./Desktop";
import { Fit, stillMotion, useOnScreen, useScene } from "./motion";

type P = { lang: Lang; theme: string };

/** The desktop app with a live computer in its preview. */
export function Console({ lang, theme, alt }: P & { alt: string }) {
  const box = useRef<HTMLDivElement>(null);
  const on = useOnScreen(box);
  const stage = useScene(CONSOLE, on, 3);
  return (
    <div ref={box} className="console" role="img" aria-label={alt}>
      <Fit w={1180} h={760}>
        <div className="c-preview"><div style={{ width: 1280, height: 800, transform: "translateY(-31px) scale(.6571)" }}><Desktop lang={lang} stage={stage} /></div></div>
        <img className="p-ui" src={`/shots/ui-console-${lang}-${theme}.webp`} alt="" loading="lazy" />
      </Fit>
    </div>
  );
}
const CONSOLE = [1500, 2300, 1800, 2200, 300, 3200] as const;

export const Mini = ({ children, className = "" }: { children: React.ReactNode; className?: string }) => (
  <Fit w={400} h={260} className={`mini ${className}`}>{children}</Fit>
);
export function useMini(steps: readonly number[], rest: number) {
  const ref = useRef<HTMLDivElement>(null);
  return [ref, useScene(steps, useOnScreen(ref, "-8% 0px -8% 0px"), rest)] as const;
}

const PAUSES = { displays: [1700, 500, 2200, 500], files: [900, 1100, 1700, 500], privacy: [1300, 2800, 700], keys: [900, 420, 900, 1800] } as const;

export function Displays({ lang }: P) {
  const [ref, step] = useMini(PAUSES.displays, 0);
  const second = step === 1 || step === 2;
  return (
    <div ref={ref}><Mini>
      <div className="m-screen" style={{ left: 60, top: 26, width: 280, height: 175 }}>
        <div className="m-strip" style={{ translate: second ? "-280px 0" : "0 0" }}>
          <div style={{ width: 1280, height: 800, transform: "scale(.21875)" }}><Desktop lang={lang} stage={3} /></div>
          <div style={{ width: 1280, height: 800, transform: "scale(.21875)", left: 280 }}><div className="d-screen" style={{ width: 1280, height: 800 }}><Chart /><Taskbar lang={lang} on={4} /></div></div>
        </div>
      </div>
      <div className="m-tabs"><i className={second ? "" : "on"}>1</i><i className={second ? "on" : ""}>2</i></div>
      <Cursor x={step === 1 || step === 2 ? 224 : 190} y={234} />
    </Mini></div>
  );
}
const Chart = () => (
  <div className="d-win" style={{ left: 120, top: 70, width: 1040, height: 610 }}>
    <svg viewBox="0 0 1040 610">{[210, 300, 250, 390, 340, 460, 420, 500].map((h, i) => <rect key={i} x={90 + i * 112} y={560 - h} width="68" height={h} rx="6" fill={i === 7 ? "#ed254e" : i > 4 ? "#ff9a3c" : "#f3c9a8"} />)}</svg>
  </div>
);

export function Files(_: P) {
  const [ref, step] = useMini(PAUSES.files, 2);
  const there = step === 1 || step === 2;
  const File = ({ tone }: { tone: string }) => <svg viewBox="0 0 44 54"><path d="M4 5a4 4 0 014-4h20l12 12v36a4 4 0 01-4 4H8a4 4 0 01-4-4z" fill="#fff" stroke="rgba(23,21,27,.18)" /><path d="M28 1v12h12" fill="none" stroke="rgba(23,21,27,.18)" /><rect x="11" y="24" width="22" height="16" rx="2" fill={tone} /></svg>;
  return (
    <div ref={ref}><Mini>
      <div className="m-pane" style={{ left: 28 }} />
      <div className="m-pane" style={{ left: 216 }} />
      {["#ff9a3c", "#ed254e", "#a634ac"].map((tone, i) => (
        <div key={tone} className="m-file" style={{ translate: `${there ? 238 + i * 40 : 50 + i * 40}px ${there ? 96 + (i % 2) * 10 : 96 + ((i + 1) % 2) * 10}px`, transitionDelay: `${i * 130}ms` }}><File tone={tone} /></div>
      ))}
    </Mini></div>
  );
}

export function Privacy({ lang }: P) {
  const [ref, step] = useMini(PAUSES.privacy, 1);
  return (
    <div ref={ref}><Mini>
      <div className="m-monitor">
        <div className="m-screen" style={{ inset: 0 }}><div style={{ width: 1280, height: 800, transform: "scale(.1484)" }}><Desktop lang={lang} stage={3} /></div><b className={step === 1 ? "on" : ""} /></div>
        <i /><i />
      </div>
      <div className="m-laptop">
        <div className="m-screen" style={{ inset: 0 }}><div style={{ width: 1280, height: 800, transform: "scale(.1094)" }}><Desktop lang={lang} stage={3}><Cursor className="big" x={step === 1 ? 900 : 420} y={step === 1 ? 470 : 640} /></Desktop></div></div>
        <i />
      </div>
    </Mini></div>
  );
}

export function Keys(_: P) {
  const [ref, step] = useMini(PAUSES.keys, 2);
  const down = step === 1;
  return (
    <div ref={ref}><Mini>
      <div className={`m-keys ${down ? "down" : ""}`} style={{ top: 34 }}><kbd>⌘</kbd><kbd>C</kbd><small>Mac</small></div>
      <svg className="m-arrow" viewBox="0 0 20 34"><path className={step >= 1 && step <= 2 ? "on" : ""} d="M10 2v28M3 23l7 8 7-8" pathLength="1" /></svg>
      <div className={`m-keys ${step === 2 ? "down lit" : ""}`} style={{ top: 154 }}><kbd>Ctrl</kbd><kbd>C</kbd><small>Windows</small></div>
    </Mini></div>
  );
}

/** Drag to compare. It sweeps across once on its own to show that it moves. */
export function Compare({ lang, full, half, label }: { lang: Lang; full: string; half: string; label: string }) {
  const box = useRef<HTMLDivElement>(null);
  const seen = useOnScreen(box, "-30% 0px -30% 0px");
  const [at, setAt] = useState(50);
  const touched = useRef(false);
  useEffect(() => {
    if (!seen || touched.current || stillMotion()) return;
    touched.current = true;
    const from = performance.now();
    let frame = requestAnimationFrame(function sweep(now) {
      const t = Math.min((now - from) / 3200, 1);
      setAt(50 + 38 * Math.sin(t * Math.PI * 2) * (1 - t * 0.35));
      if (t < 1) frame = requestAnimationFrame(sweep);
      else setAt(50);
    });
    const stop = () => cancelAnimationFrame(frame);
    box.current!.addEventListener("pointerdown", stop);
    return stop;
  }, [seen]);
  return (
    <div ref={box} className="compare" style={{ "--at": `${at}%` } as React.CSSProperties}>
      <img src={`/shots/chroma-420-${lang}.png`} alt="" width={150} height={66} />
      <img className="over" src={`/shots/chroma-444-${lang}.png`} alt="" width={150} height={66} />
      <span className="compare-line" aria-hidden="true" />
      <input type="range" min={0} max={100} value={at} aria-label={label} onChange={(e) => setAt(Number(e.target.value))} />
      <span className="compare-left">{full}</span>
      <span className="compare-right">{half}</span>
    </div>
  );
}

const AI_STEPS = [1300, 900, 260, 3000, 800] as const;
/** The real settings page before and after the third switch is turned on. */
export function AiSwitch({ lang, theme, alt }: P & { alt: string }) {
  const box = useRef<HTMLDivElement>(null);
  const step = useScene(AI_STEPS, useOnScreen(box), 3);
  return (
    <div ref={box} className="ai-page" role="img" aria-label={alt}>
      <Fit w={932} h={860}>
        <img className="p-ui" src={`/shots/ai0-${lang}-${theme}.webp`} alt="" loading="lazy" />
        <img className={`p-ui ai-on ${step === 3 ? "on" : ""}`} src={`/shots/ai1-${lang}-${theme}.webp`} alt="" loading="lazy" />
        <Cursor className={`huge ${step === 2 ? "press" : ""}`} x={step === 0 || step === 4 ? 560 : 840} y={step === 0 || step === 4 ? 720 : 466} />
      </Fit>
    </div>
  );
}

const PATHS = [3200, 3200, 1100, 3400] as const;
/** Same network, then across networks, then the relay when a direct path fails. */
export function Paths({ copy }: { copy: { you: string; host: string; lan: string; far: string; relay: string } }) {
  const box = useRef<HTMLDivElement>(null);
  const step = useScene(PATHS, useOnScreen(box, "-10% 0px -10% 0px"), 0);
  const lines = [
    { y: 60, d: "M230 60H770", text: copy.lan, on: step === 0 },
    { y: 150, d: "M230 150H770", text: copy.far, on: step === 1, broken: step >= 2 },
    { y: 240, d: "M230 240H770", text: copy.relay, on: step === 3 },
  ];
  return (
    <div ref={box} className="paths">
      <svg viewBox="0 0 1000 300" role="img" aria-label={`${copy.you} – ${copy.host}`}>
        <defs><linearGradient id="path-ink" gradientUnits="userSpaceOnUse" x1="230" y1="0" x2="770" y2="0"><stop stopColor="#ff782a" /><stop offset=".5" stopColor="#ed254e" /><stop offset="1" stopColor="#a634ac" /></linearGradient></defs>
        <g className="paths-device"><rect x="70" y="62" width="92" height="176" rx="18" /><rect x="100" y="74" width="32" height="8" rx="4" className="dot" /></g>
        <g className="paths-device"><rect x="800" y="86" width="190" height="122" rx="10" /><path d="M870 208v26M920 208v26M850 236h90" /></g>
        {lines.map((l, i) => (
          <g key={i} className={`paths-line ${l.on ? "on" : ""} ${l.broken ? "broken" : ""}`}>
            <path className="base" d={l.d} />
            <path className="ink" d={l.d} stroke="url(#path-ink)" pathLength="1" />
            {i === 2 ? <circle className="stop" cx="500" cy={l.y} r="15" /> : null}
            {i === 2 ? <path className="lock" d="M494 239v-3a6 6 0 0112 0v3M492 239h16v9h-16z" /> : null}
            {l.broken ? <path className="cross" d={`M492 ${l.y - 8}l16 16M508 ${l.y - 8}l-16 16`} /> : null}
            {[0, 1, 2].map((k) => <circle key={k} className="bead" r="5" style={{ offsetPath: `path("${l.d}")`, animationDelay: `${k * -0.6}s` }} />)}
            <text x="500" y={l.y - 24} textAnchor="middle">{l.text}</text>
          </g>
        ))}
        <text className="paths-name" x="116" y="292" textAnchor="middle">{copy.you}</text>
        <text className="paths-name" x="895" y="292" textAnchor="middle">{copy.host}</text>
      </svg>
    </div>
  );
}
