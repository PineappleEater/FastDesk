import { useEffect, useRef, useState } from "react";
import type { ModeId } from "../homeCopy";
import type { Lang } from "../i18n";
import { Cursor, Game, Menu, Page, Sheet, Taskbar, Window } from "./Desktop";
import { pace, stillMotion, useScene } from "./motion";
import { Finger, Picture, PhoneFrame, shot } from "./Phone";

/* One phone for each way to control the computer. Every step says how long it stays and which gesture it shows. */

type SceneProps = { lang: Lang; playing: boolean; show: (gesture: number) => void };
type Beat = readonly [ms: number, gesture: number];
const times = (beats: readonly Beat[]) => beats.map((b) => b[0]);
const title = (lang: Lang) => ({ web: lang === "zh" ? "浏览器" : "Browser", sheet: lang === "zh" ? "十二月开支" : "December expenses" });

/** Reports the gesture on show, so that the list below can mark it. */
function useBeats(beats: readonly Beat[], list: readonly number[], playing: boolean, rest: number, show: (g: number) => void) {
  const step = useScene(list, playing, rest);
  useEffect(() => show(playing ? beats[step][1] : -1), [beats, step, playing, show]);
  return step;
}

// Slide to scroll, tap and hold to select a sentence, tap the game in the taskbar.
const DIRECT: readonly Beat[] = [[700, -1], [380, 0], [750, 0], [650, 0], [600, 1], [150, 1], [170, 1], [1150, 1], [1100, 1], [650, 2], [200, 2], [1900, 2], [500, -1]];
const DIRECT_MS = times(DIRECT);
function Direct({ lang, playing, show }: SceneProps) {
  const step = useBeats(DIRECT, DIRECT_MS, playing, 8, show);
  const root = useRef<HTMLDivElement>(null);
  const [line, setLine] = useState({ from: [40, 330], to: [380, 350], top: 270 });
  useEffect(() => {
    if (step !== 4 && !stillMotion()) return;
    const box = root.current!.getBoundingClientRect();
    const scale = box.width / 440;
    const lines = [...root.current!.querySelector("mark")!.getClientRects()];
    if (!lines.length) return;
    const last = lines[lines.length - 1];
    setLine({ from: [(lines[0].left - box.left) / scale + 4, (lines[0].bottom - box.top) / scale], to: [(last.right - box.left) / scale, (last.bottom - box.top) / scale], top: (lines[0].top - box.top) / scale });
  }, [step, lang]);
  const names = title(lang);
  const opened = step === 11;
  const [x, y] = step === 0 || step === 12 ? [270, 640] : step === 1 ? [250, 600] : step <= 3 ? [250, 470] : step <= 6 ? line.from : step <= 8 ? line.to : [239, 847];
  return (
    <>
      <div ref={root} className="p-measure">
        <Picture h={765}>
          <Window title={names.web} max className={step === 7 ? "d-selecting" : ""}><Page lang={lang} scroll={step >= 2 && step <= 11 ? 250 : 0} marked={step === 7 || step === 8 ? 1 : 0} /></Window>
          <div className={`m-over ${opened ? "on" : ""}`}><Window title="Veloren" dark max><Game /></Window></div>
          <Taskbar lang={lang} on={opened ? 3 : 2} />
        </Picture>
        <span className={`p-copy ${step === 8 ? "on" : ""}`} style={{ top: line.top - 66 }}>{lang === "zh" ? "复制" : "Copy"}</span>
      </div>
      <img className="p-ui" src={shot(`ui-touch-${lang}-light`)} alt="" loading="lazy" />
      <span className={`finger ${(step >= 1 && step <= 2) || (step >= 4 && step <= 7) || step === 9 || step === 10 ? "on" : ""} ${[2, 5, 7, 10].includes(step) ? "down" : ""} ${step === 7 ? "slow" : ""}`} style={{ translate: `${x}px ${y}px` }} />
    </>
  );
}

// Move the pointer, press the left key, move again, press the right key, slide along the scroll strip.
const PAD: readonly Beat[] = [[700, -1], [350, 0], [850, 0], [550, 1], [260, 1], [900, 1], [350, 0], [800, 0], [500, 1], [260, 1], [1400, 1], [550, 2], [800, 2], [350, 2], [800, 2], [900, 2], [400, -1]];
const PAD_MS = times(PAD);
function Pad({ lang, playing, show }: SceneProps) {
  const step = useBeats(PAD, PAD_MS, playing, 10, show);
  const names = title(lang);
  const sheet = step >= 4 && step <= 15;
  const scroll = step >= 14 && step <= 15 ? 250 : step >= 12 && step <= 13 ? 130 : 0;
  const finger = [[120, 770], [120, 770], [250, 690], [101, 840], [101, 840], [101, 840], [250, 690], [170, 660], [282, 840], [282, 840], [282, 840], [403, 800], [403, 690], [403, 800], [403, 690], [403, 690], [120, 770]][step];
  const pointer = step < 2 || step === 16 ? [130, 330] : step < 7 ? [272, 576] : [170, 294];
  const press = step === 4 || step === 9;
  return (
    <>
      <Picture h={505}>
        <Window title={names.web} max><Page lang={lang} /></Window>
        <div className={`m-over ${sheet ? "on" : ""}`}><Window title={names.sheet} max><Sheet lang={lang} scroll={scroll} row={step >= 9 && step <= 10 ? 3 : undefined} /></Window></div>
        <Taskbar lang={lang} on={sheet ? 4 : 2} />
        <Menu lang={lang} x={182} y={204} on={step === 10} />
      </Picture>
      <Cursor className={press ? "press" : ""} x={pointer[0]} y={pointer[1]} />
      <img className="p-ui" src={shot(`ui-pad-${lang}-light`)} alt="" loading="lazy" />
      <span className={`m-key ${press ? "on" : ""} ${step === 9 ? "right" : ""}`} />
      <Finger x={finger[0]} y={finger[1]} on={step >= 1 && step <= 14 && step !== 5 && step !== 10} down={[2, 4, 7, 9, 12, 14].includes(step)} />
    </>
  );
}

// The finger stays low while the pointer reaches a small icon at the top.
const FULL: readonly Beat[] = [[700, -1], [400, 0], [1000, 0], [450, 1], [200, 1], [1500, 1], [400, 0], [850, 0], [450, 2], [220, 2], [2000, 2], [500, -1]];
const FULL_MS = times(FULL);
function Full({ lang, playing, show }: SceneProps) {
  const step = useBeats(FULL, FULL_MS, playing, 10, show);
  const names = title(lang);
  const finger = step < 2 || step === 11 ? [130, 730] : step < 6 ? [280, 560] : step === 6 ? [270, 560] : [210, 640];
  const pointer = step < 2 || step === 11 ? [90, 470] : step < 7 ? [249, 155] : [150, 294];
  const two = step === 8 || step === 9;
  return (
    <>
      <Picture h={765}>
        <Window title={names.sheet} max><Sheet lang={lang} pressed={step === 4} filtered={step >= 5 && step <= 10} row={step >= 9 && step <= 10 ? 9 : undefined} /></Window>
        <Taskbar lang={lang} on={4} />
        <Menu lang={lang} x={161} y={204} on={step === 10} />
      </Picture>
      <Cursor className={step === 4 || step === 9 ? "press" : ""} x={pointer[0]} y={pointer[1]} />
      <img className="p-ui" src={shot(`ui-touch-${lang}-light`)} alt="" loading="lazy" />
      <Finger x={finger[0]} y={finger[1]} on={step >= 1 && step <= 9 && step !== 3 && step !== 5} down={[2, 4, 7, 9].includes(step)} />
      <Finger x={finger[0] + 66} y={finger[1] - 34} on={two} down={step === 9} />
    </>
  );
}

const SCENE = { direct: Direct, pad: Pad, full: Full };
const LENGTH = { direct: DIRECT_MS, pad: PAD_MS, full: FULL_MS };
export const MODES: ModeId[] = ["direct", "pad", "full"];

/** Plays the modes one after another until someone picks one. */
export function useModes(playing: boolean) {
  const [active, setActive] = useState<ModeId>("direct");
  const [picked, setPicked] = useState(false);
  useEffect(() => {
    if (!playing || picked || stillMotion()) return;
    const total = LENGTH[active].reduce((a, b) => a + b, 0);
    const timer = window.setTimeout(() => setActive(MODES[(MODES.indexOf(active) + 1) % MODES.length]), total * pace());
    return () => clearTimeout(timer);
  }, [active, playing, picked]);
  return { active, auto: playing && !picked && !stillMotion(), length: LENGTH[active].reduce((a, b) => a + b, 0), pick: (id: ModeId) => { setPicked(true); setActive(id); } };
}

/** One phone that shows all three modes; only the chosen one is visible. */
export function ModePhone({ lang, active, playing, show }: { lang: Lang; active: ModeId; playing: boolean; show: (gesture: number) => void }) {
  return (
    <PhoneFrame>
      {MODES.map((id) => {
        const Scene = SCENE[id];
        return <div key={id} className={`m-scene ${id === active ? "on" : ""}`}><Scene lang={lang} playing={playing && id === active} show={id === active ? show : quiet} /></div>;
      })}
    </PhoneFrame>
  );
}
const quiet = () => {};
