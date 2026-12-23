import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import type { Lang } from "../i18n";
import { Chat, Desktop, Handbook, Sheet, Taskbar, Terminal, Window } from "./Desktop";
import { Fit, stillMotion, useScene } from "./motion";

export const shot = (name: string) => `/shots/${name}.webp`;

export function PhoneFrame({ children, className = "", night }: { children: ReactNode; className?: string; night?: boolean }) {
  return (
    <div className={`phone ${night ? "night" : ""} ${className}`}>
      <Fit w={440} h={956}>{children}</Fit>
      <span className="phone-island" aria-hidden="true" />
    </div>
  );
}

/** Where the finger is, in the 440 × 956 points of the phone. */
export const Finger = ({ x, y, on, down }: { x: number; y: number; on: boolean; down?: boolean }) => (
  <span className={`finger ${on ? "on" : ""} ${down ? "down" : ""}`} style={{ translate: `${x}px ${y}px` }} />
);

/** Middle of the first answer in the terminal, in phone points. Its place depends on the language. */
function useAnswer(root: RefObject<HTMLElement | null>, step: number): [number, number] {
  const [point, setPoint] = useState<[number, number]>([150, 480]);
  useEffect(() => {
    const answer = root.current?.querySelector(".d-options .s")?.getBoundingClientRect();
    if (!answer) return;
    const box = root.current!.getBoundingClientRect();
    const scale = box.width / 440;
    setPoint([(answer.left - box.left) / scale + 170, (answer.top + answer.height / 2 - box.top) / scale]);
  }, [root, step]);
  return point;
}

/** The remote picture sits below the camera area, 440 points wide. It is drawn 460 wide, as on a real phone-sized display. */
export const Picture = ({ h, children }: { h: number; children: ReactNode }) => (
  <div className="p-picture" style={{ height: h }}><div style={{ width: 460, height: h / (440 / 460) }}>{children}</div></div>
);

/** The phone in the opening picture: the same desktop as the screen beside it, zoomed in on the terminal. */
export function HeroPhone({ lang, theme, stage, finger }: { lang: Lang; theme: string; stage: number; finger: 0 | 1 | 2 }) {
  const root = useRef<HTMLDivElement>(null);
  const [x, y] = useAnswer(root, stage);
  return (
    <PhoneFrame night={theme === "dark"}>
      <div ref={root} className="p-measure">
        <div className="p-picture" style={{ height: 765 }}>
          <div style={{ width: 1280, height: 800, transform: "scale(.95625) translateX(-631px)" }}><Desktop lang={lang} stage={stage} /></div>
        </div>
      </div>
      <img className="p-ui" src={shot(`ui-touch-${lang}-${theme}`)} alt="" />
      <Finger x={finger ? x : x + 90} y={finger ? y : y + 190} on={finger > 0} down={finger === 2} />
    </PhoneFrame>
  );
}

type SceneProps = { lang: Lang; playing: boolean };

const TAP = [900, 750, 260, 2600, 700] as const;
function TapScene({ lang, playing }: SceneProps) {
  const step = useScene(TAP, playing, 3);
  return (
    <>
      <Picture h={765}><Window title={lang === "zh" ? "十二月开支" : "December expenses"} max><Sheet lang={lang} pressed={step === 2} filtered={step === 3} /></Window><Taskbar lang={lang} on={4} /></Picture>
      <img className="p-ui" src={shot(`ui-touch-${lang}-light`)} alt="" />
      <Finger x={step ? 273 : 330} y={step ? 177 : 330} on={step === 1 || step === 2} down={step === 2} />
      <span className={`p-snap ${step === 2 ? "on" : ""}`} />
    </>
  );
}

const COPY = [900, 700, 1300, 650, 300, 1500] as const;
function CopyScene({ lang, playing }: SceneProps) {
  const step = useScene(COPY, playing, 3);
  const root = useRef<HTMLDivElement>(null);
  const finger = useRef<HTMLSpanElement>(null);
  const marked = step >= 2 && step <= 4;
  // The finger follows the sentence wherever this language breaks its lines.
  useEffect(() => {
    if (stillMotion()) return;
    const el = root.current!;
    const box = el.getBoundingClientRect();
    const scale = box.width / 440;
    const lines = [...el.querySelector("mark")!.getClientRects()];
    const point = (px: number, py: number) => `${(px - box.left) / scale}px ${(py - box.top) / scale}px`;
    const first = lines[0];
    const last = lines[lines.length - 1];
    if (!first) return;
    const start = point(first.left + 4 * scale, first.bottom);
    const end = point(last.right, last.bottom);
    finger.current!.style.translate = step === 0 ? "300px 520px" : step === 1 ? start : step <= 2 ? end : step <= 4 ? "226px 205px" : "250px 330px";
    el.style.setProperty("--bubble", `${(first.top - box.top) / scale - 66}px`);
    if (step >= 3) finger.current!.style.translate = step === 5 ? "250px 330px" : `226px ${(first.top - box.top) / scale - 44}px`;
  }, [step, lang]);
  return (
    <>
      <div ref={root} className="p-measure">
        <Picture h={765}><Window title={lang === "zh" ? "浏览器" : "Browser"} max className={step === 2 ? "d-selecting" : ""}><Handbook lang={lang} marked={marked ? 1 : 0} /></Window><Taskbar lang={lang} on={2} /></Picture>
        <span className={`p-copy ${step === 3 || step === 4 ? "on" : ""} ${step === 4 ? "hit" : ""}`}>{lang === "zh" ? "复制" : "Copy"}</span>
      </div>
      <img className="p-ui" src={shot(`ui-touch-${lang}-light`)} alt="" />
      <span ref={finger} className={`finger ${step >= 1 && step <= 4 ? "on" : ""} ${step === 2 || step === 4 ? "down" : ""} ${step === 2 ? "slow" : ""}`} />
    </>
  );
}

/** [text in the field, letters still in the keyboard, sent message, ms] */
type Key = readonly [string, string, string, number];
const typing: Record<Lang, readonly Key[]> = {
  zh: [
    ["", "", "", 900],
    ...["n", "na", "na j", "na jiu", "na jiu s", "na jiu si", "na jiu si d", "na jiu si dian"].map((p): Key => ["", p, "", 120]),
    ["", "na jiu si dian", "", 420], ["那就四点", "", "", 420], ["那就四点，", "", "", 260],
    ...["z", "za", "zai", "zai h", "zai hui", "zai hui y", "zai hui yi", "zai hui yi sh", "zai hui yi shi"].map((p): Key => ["那就四点，", p, "", 115]),
    ["那就四点，", "zai hui yi shi", "", 420], ["那就四点，在会议室", "", "", 900],
    ["", "", "那就四点，在会议室", 2200],
  ],
  en: [
    ["", "", "", 900],
    ..."Four o’clock works. I will book it".split("").map((_, i, all): Key => [all.slice(0, i + 1).join(""), "", "", 62]),
    ["Four o’clock works. I will book it", "", "", 800],
    ["", "", "Four o’clock works. I will book it", 2200],
  ],
};
const TYPE_TIMES = { zh: typing.zh.map((k) => k[3]), en: typing.en.map((k) => k[3]) };
function TypeScene({ lang, playing }: SceneProps) {
  const [text, letters, sent] = typing[lang][useScene(TYPE_TIMES[lang], playing, typing[lang].length - 3)] ?? typing[lang][0];
  return (
    <div className="p-dark">
      <div className="p-picture" style={{ top: 62, height: 466 }}><div style={{ width: 460, height: 487 }}><Window title={lang === "zh" ? "聊天" : "Messages"} max><Chat lang={lang} text={text} sent={sent} /></Window><Taskbar lang={lang} on={5} /></div></div>
      <div className="p-keys">
        <img src={shot(`ui-keys-${lang}`)} alt="" />
        <span className={letters ? "on" : ""}>{letters}</span>
      </div>
    </div>
  );
}

const PAGE = [900, 450, 700, 420, 700, 420, 700, 900, 900] as const;
function PageScene({ lang, playing }: SceneProps) {
  const step = useScene(PAGE, playing, 4);
  const scroll = [0, 0, 170, 170, 340, 340, 470, 470, 0][step];
  const moving = step === 2 || step === 4 || step === 6;
  return (
    <>
      <Picture h={505}><Window title={lang === "zh" ? "浏览器" : "Browser"} max><Handbook lang={lang} scroll={scroll} /></Window><Taskbar lang={lang} on={2} /></Picture>
      <img className="p-ui" src={shot(`ui-pad-${lang}-light`)} alt="" />
      <Finger x={403} y={moving ? 660 : 820} on={step >= 1 && step <= 6} down={moving} />
    </>
  );
}

const AGENT = [900, 1900, 1500, 1100, 260, 2600] as const;
function AgentScene({ lang, playing }: SceneProps) {
  const step = useScene(AGENT, playing, 3);
  const root = useRef<HTMLDivElement>(null);
  const [x, y] = useAnswer(root, step);
  return (
    <>
      <div ref={root} className="p-measure"><Picture h={765}><Window title={lang === "zh" ? "终端" : "Terminal"} dark max><Terminal lang={lang} stage={step} /></Window><Taskbar lang={lang} on={3} /></Picture></div>
      <img className="p-ui" src={shot(`ui-touch-${lang}-dark`)} alt="" />
      <Finger x={step >= 3 ? x : x + 110} y={step >= 3 ? y : y + 210} on={step === 3 || step === 4} down={step === 4} />
    </>
  );
}

export const SCENES = { tap: TapScene, copy: CopyScene, type: TypeScene, page: PageScene, agent: AgentScene };
