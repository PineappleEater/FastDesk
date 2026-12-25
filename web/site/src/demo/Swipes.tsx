import type { CSSProperties, ReactNode } from "react";
import type { Lang } from "../i18n";
import { AppIcon, Game, Page, Sheet, Taskbar, Window } from "./Desktop";
import { Fit, useRounds, useScene } from "./motion";
import { Finger, PhoneFrame, shot } from "./Phone";

/* Three fingers do what the computer's own trackpad does. A phone shows Windows, a tablet shows a Mac.
   Every amount is between 0 and 1, so the same pictures can move with CSS or be drawn frame by frame. */

const mix = (a: number, b: number, p: number) => a + (b - a) * p;
type Box = readonly [x: number, y: number, scale: number];
const place = (from: Box, to: Box, p: number): CSSProperties => ({ transform: `translate(${mix(from[0], to[0], p)}px,${mix(from[1], to[1], p)}px) scale(${mix(from[2], to[2], p)})` });
const names = (lang: Lang) => (lang === "zh" ? ["浏览器", "十二月开支", "Veloren"] : ["Browser", "December expenses", "Veloren"]);
const ICON = [2, 4, 3];
const App = ({ lang, n }: { lang: Lang; n: number }) => (n === 0 ? <Page lang={lang} /> : n === 1 ? <Sheet lang={lang} /> : <Game />);

/** The screen of the phone: 460 × 842. */
const TALL = 842;
const THUMBS: readonly Box[] = [[28, 76, 0.42], [239, 76, 0.42], [133.5, 455, 0.32]];
export type WindowsView = { all?: number; bare?: number; picking?: number; picked?: number; front?: number };
/** `all` shows all windows, `bare` the desktop, `picking` the switcher with `picked` marked. `front` is the window on top. */
export function WindowsScreen({ lang, all = 0, bare = 0, picking = 0, picked = 0, front = 0 }: WindowsView & { lang: Lang }) {
  const title = names(lang), order = [front, ...[0, 1, 2].filter((n) => n !== front)];
  return (
    <div className="v-screen" style={{ height: TALL }}>
      <i className="v-top" style={{ background: front === 2 ? "#221f28" : "#f4f1ef", opacity: 1 - Math.max(all, bare) }} />
      <div className="v-icons" style={{ opacity: bare }}>{[1, 1, 5].map((n, i) => <span key={i}><AppIcon n={n} />{(lang === "zh" ? ["照片", "项目", "消息"] : ["Photos", "Projects", "Messages"])[i]}</span>)}</div>
      <i className="v-dim" style={{ opacity: all }} />
      {[...order].reverse().map((n) => {
        const at = order.indexOf(n), to = THUMBS[at];
        return (
          <div key={n} className="v-win" style={{ height: TALL - 44, opacity: 1 - bare, ...place([0, bare * 40, 1], to, all) }}>
            <b style={{ opacity: Math.max(0, all * 4 - 3), transitionDelay: all ? ".3s" : "0s", scale: String(1 / to[2]) }}><AppIcon n={ICON[n]} />{title[n]}</b>
            <Window title={title[n]} dark={n === 2} max><App lang={lang} n={n} /></Window>
          </div>
        );
      })}
      <div className="v-desks" style={{ opacity: all }}><span className="on">{lang === "zh" ? "桌面 1" : "Desktop 1"}</span><span>{lang === "zh" ? "桌面 2" : "Desktop 2"}</span></div>
      <div className="v-switch" style={{ opacity: picking }}>
        {order.map((n, i) => (
          <span key={n} className={i === picked ? "on" : ""}>
            <b><AppIcon n={ICON[n]} />{title[n]}</b>
            <i><u style={{ height: TALL - 44 }}><Window title={title[n]} dark={n === 2} max><App lang={lang} n={n} /></Window></u></i>
          </span>
        ))}
      </div>
      <Taskbar lang={lang} on={bare > 0.5 ? -1 : ICON[front]} />
    </div>
  );
}

/** The screen of the Mac: 1512 × 982, three windows on one desktop and a game on the one to its left. */
const MAC = [
  { app: 0, w: 720, h: 760, from: [96, 78, 1], all: [76, 210, 0.66], own: [96, 176, 0.86] },
  { app: 1, w: 560, h: 620, from: [560, 220, 1], all: [588, 262, 0.7], own: [560, 220, 1] },
  { app: 0, w: 640, h: 700, from: [812, 128, 1], all: [1022, 226, 0.66], own: [802, 200, 0.9] },
] as const satisfies readonly { app: number; w: number; h: number; from: Box; all: Box; own: Box }[];
export type MacView = { all?: number; own?: number; beside?: number };
/** `all` is Mission Control, `own` the windows of the front app, `beside` the way to the desktop on the left. */
export function MacScreen({ lang, all = 0, own = 0, beside = 0 }: MacView & { lang: Lang }) {
  const title = names(lang), zh = lang === "zh";
  const label = zh ? "桌面 " : "Desktop ";
  const room = (x: number, children: ReactNode) => <div className="v-room" style={{ transform: `translateX(${x * 1552}px)` }}>{children}</div>;
  return (
    <div className="v-screen v-mac">
      {room(beside, <>
        <i className="v-dim" style={{ opacity: own }} />
        {MAC.map((w, i) => {
          const to = own > 0 ? w.own : w.all;
          return (
            <div key={i} className="v-win" style={{ width: w.w, height: w.h, opacity: w.app ? 1 - own : 1, ...place(w.from, to, Math.max(all, w.app ? 0 : own)) }}>
              <Window mac title={i === 2 ? (zh ? "游览路线" : "Getting around") : title[w.app]} style={{ inset: 0 }}>{w.app ? <Sheet lang={lang} /> : <Page lang={lang} scroll={i === 2 ? 560 : 0} />}</Window>
              
            </div>
          );
        })}
      </>)}
      {room(beside - 1, <div className="v-win" style={{ width: 1240, height: 760, transform: "translate(136px,84px)" }}><Window mac dark title="Veloren" style={{ inset: 0 }}><Game /></Window></div>)}
      <div className="v-spaces" style={{ opacity: all, transform: `translateY(${(all - 1) * 60}px)` }}><span>{label}1</span><span className="on">{label}2</span></div>
      <div className="v-menubar" style={{ opacity: 1 - all }}><b>{beside > 0.5 ? "Veloren" : title[0]}</b>{(zh ? ["文件", "编辑", "显示", "窗口", "帮助"] : ["File", "Edit", "View", "Window", "Help"]).map((x) => <span key={x}>{x}</span>)}<time>{zh ? "12月24日 周四 21:40" : "Thu 24 Dec 21:40"}</time></div>
      <div className="v-dock">{[1, 2, 4, 3, 5].map((n) => <AppIcon key={n} n={n} />)}</div>
    </div>
  );
}

/** Three fingers side by side. */
export const HAND = [[-54, 16], [0, -12], [54, 6]] as const;

/** The picture of a Mac keeps the shape of its own screen. */
export const MacPicture = ({ children }: { children: ReactNode }) => <div className="p-picture p-mac"><div>{children}</div></div>;

export type SwipeId = "up" | "side" | "down";
export const SWIPES: SwipeId[] = ["up", "side", "down"];
/** Fingers come, move and lift, then do the same the other way. How long each step stays, in ms. */
const OPEN = [700, 350, 600, 1900, 350, 600, 900];
const TIMES = { up: OPEN, side: [700, 350, 600, 650, 1500, 350, 450, 900, 600], down: OPEN };
export const useSwipes = (playing: boolean) => useRounds(SWIPES, TIMES, playing);

function scene(id: SwipeId, step: number) {
  if (id === "side") {
    const at = step < 2 ? -46 : step === 2 ? 4 : step === 3 || step === 4 ? 50 : step === 5 ? 46 : -14;
    return {
      hand: { x: at, y: 0, on: [1, 2, 3, 5, 6].includes(step), down: [2, 3, 6].includes(step) },
      windows: { picking: [2, 3, 6].includes(step) ? 1 : 0, picked: step === 3 ? 2 : 1, front: step >= 4 && step <= 6 ? 2 : 0 },
      mac: { beside: step >= 2 && step <= 5 ? 1 : 0 },
    };
  }
  const open = step >= 2 && step <= 4 ? 1 : 0, sign = id === "up" ? 1 : -1;
  const hand = { x: 0, y: (step < 2 || step > 4 ? 60 : -60) * sign, on: [1, 2, 4, 5].includes(step), down: [2, 5].includes(step) };
  return id === "up" ? { hand, windows: { all: open }, mac: { all: open } } : { hand, windows: { bare: open }, mac: { own: open } };
}

/** Both devices, with the same fingers on each. */
export function SwipeDevices({ lang, theme, id, playing }: { lang: Lang; theme: string; id: SwipeId; playing: boolean }) {
  const step = useScene(TIMES[id], playing, 3);
  const { hand, windows, mac } = scene(id, step);
  const fingers = (x: number, y: number) => HAND.map(([dx, dy], i) => <Finger key={i} x={x + hand.x + dx} y={y + hand.y + dy} on={hand.on} down={hand.down} />);
  return (
    <>
      <figure className="v-phone">
        <figcaption>Windows</figcaption>
        <PhoneFrame night={theme === "dark"}>
          <div className="p-picture" style={{ height: 868 }}><div style={{ width: 460, height: TALL }}><WindowsScreen lang={lang} {...windows} /></div></div>
          <img className="p-ui" src={shot(`ui-touch-${lang}-${theme}`)} alt="" loading="lazy" />
          {fingers(220, 480)}
        </PhoneFrame>
      </figure>
      <figure className="v-pad">
        <figcaption>Mac</figcaption>
        <div className="tablet"><Fit w={1210} h={834}>
          <MacPicture><MacScreen lang={lang} {...mac} /></MacPicture>
          <img className="p-ui" src={shot(`ui-ipad-touch-${lang}-${theme}`)} alt="" loading="lazy" />
          {fingers(640, 470)}
        </Fit></div>
      </figure>
    </>
  );
}
