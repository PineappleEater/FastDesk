import type { Lang } from "../i18n";
import { Cursor, Desktop, Handbook, Window } from "./Desktop";
import { Mini, useMini } from "./Features";
import { Finger, shot } from "./Phone";

type P = { lang: Lang };
const STEPS = { zoom: [1100, 1100, 1400, 1700], edge: [900, 700, 1700, 1500, 500], keys: [900, 420, 420, 1700], speed: [900, 450, 500, 1000, 500, 1300] } as const;

/** The picture grows around the pointer while it moves, and goes back when the hand rests. */
export function ZoomIn({ lang }: P) {
  const [ref, step] = useMini(STEPS.zoom, 2);
  const near = step === 1 || step === 2;
  return (
    <div ref={ref}><Mini className="m-full">
      <div className="m-zoom" style={{ transform: near ? "translate(-372px, -210px) scale(.625)" : "scale(.3125)" }}>
        <Desktop lang={lang} stage={3}><Cursor className="wide" x={near ? 860 : 420} y={near ? 500 : 640} /></Desktop>
      </div>
    </Mini></div>
  );
}

/** Selecting near the edge brings in the text that lies beyond it. */
export function Edge({ lang }: P) {
  const [ref, step] = useMini(STEPS.edge, 3);
  const pan = step === 2 || step === 3;
  return (
    <div ref={ref}><Mini className="m-full">
      <div className={`m-pan ${pan ? "on" : ""}`}>
        <div style={{ width: 640, height: 420 }}><Window title={lang === "zh" ? "浏览器" : "Browser"} max className={pan ? "d-selecting" : ""}><Handbook lang={lang} scroll={60} marked={pan ? 1 : 0} /></Window></div>
      </div>
      <span className={`m-edge ${pan ? "on" : ""}`} />
      <Finger x={step === 0 || step === 4 ? 200 : 376} y={step === 0 || step === 4 ? 200 : lang === "zh" ? 184 : 212} on={step >= 1 && step <= 2} down={step === 2} />
    </Mini></div>
  );
}

/** Two rows of computer keys above the keyboard of the phone. */
export function PhoneKeys({ lang }: P) {
  const [ref, step] = useMini(STEPS.keys, 3);
  // Ctrl, then the up arrow. Centres in the 440-point picture of the keys.
  return (
    <div ref={ref}><Mini className="m-night">
      <div className="m-lines"><div style={{ width: 460, height: 200 }}><Window title={lang === "zh" ? "终端" : "Terminal"} dark max><div className="d-term"><p><i className="v">›</i> npm run dev</p><p className="c">{lang === "zh" ? "本地服务已启动" : "Local server running"}</p>{step === 3 ? <><p>^C</p><p><i className="v">›</i> <span className="d-caret" /></p></> : <p><span className="d-caret" /></p>}</div></Window></div></div>
      <div className="m-rows"><img src={shot(`ui-keys-${lang}`)} alt="" loading="lazy" /></div>
      <Finger x={step === 0 || step === 3 ? 350 : 322} y={step === 0 || step === 3 ? 250 : 236} on={step === 1 || step === 2} down={step === 2} />
    </Mini></div>
  );
}

/** The real panel at 1×, 1.5× and 2×. */
export function Tune({ lang }: P) {
  const [ref, step] = useMini(STEPS.speed, 5);
  const speed = step < 2 ? 1 : step < 4 ? 2 : 3;
  const x = [330, 105, 168, 168, 231, 290][step];
  return (
    <div ref={ref}><Mini className="m-panel">
      {[1, 2, 3].map((n) => <img key={n} className={speed === n ? "on" : ""} src={shot(`ui-speed${n}-${lang}`)} alt="" loading="lazy" />)}
      <Finger x={x} y={step === 0 || step === 5 ? 160 : 94} on={step >= 1 && step <= 4} down={step >= 2 && step <= 4} />
    </Mini></div>
  );
}
