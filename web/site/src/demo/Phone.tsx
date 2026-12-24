import type { ReactNode } from "react";
import type { Lang } from "../i18n";
import { Game, Page, Taskbar, Window } from "./Desktop";
import { Fit, useScene } from "./motion";

export const shot = (name: string) => `/shots/${name}.webp`;

/** Metal rail, black border, side buttons and camera, around a 440 × 956 point screen. */
export function PhoneFrame({ children, className = "", night }: { children: ReactNode; className?: string; night?: boolean }) {
  return (
    <div className={`phone ${night ? "night" : ""} ${className}`}>
      <span className="phone-keys" aria-hidden="true"><i /><i /><i /><i /></span>
      <span className="phone-body" aria-hidden="true" />
      <Fit w={440} h={956}>{children}</Fit>
      <span className="phone-island" aria-hidden="true" />
    </div>
  );
}

/** Where the finger is, in the 440 × 956 points of the phone. */
export const Finger = ({ x, y, on, down }: { x: number; y: number; on: boolean; down?: boolean }) => (
  <span className={`finger ${on ? "on" : ""} ${down ? "down" : ""}`} style={{ translate: `${x}px ${y}px` }} />
);

/** The remote picture sits below the camera area, 440 points wide and `h` high. It is drawn 460 wide, as on a real phone-sized display. */
export const Picture = ({ h, children }: { h: number; children: ReactNode }) => (
  <div className="p-picture" style={{ height: 62 + h }}><div style={{ width: 460, height: h / (440 / 460) }}>{children}</div></div>
);

// Read down the page, open the game from the taskbar, go back. The computer shows the same thing.
const TOUR = [1500, 420, 850, 700, 350, 850, 1100, 450, 200, 3600, 450, 200, 900];
export function useTour(playing: boolean) {
  const step = useScene(TOUR, playing, 0);
  return { step, scroll: step < 2 || step >= 9 ? 0 : step < 5 ? 240 : 520, game: step === 9 || step === 10 };
}
export type Tour = ReturnType<typeof useTour>;

/** The phone in the opening picture: a hand on the page that the computer behind it shows. */
export function HeroPhone({ lang, theme, tour }: { lang: Lang; theme: string; tour: Tour }) {
  const { step, scroll, game } = tour;
  const [x, y] = step <= 1 || step === 12 ? [300, 660] : step <= 3 ? [300, 430] : step === 4 ? [300, 690] : step <= 6 ? [300, 430] : step <= 9 ? [239, 847] : [201, 847];
  return (
    <PhoneFrame night={theme === "dark"}>
      <Picture h={806}>
        <Window title={lang === "zh" ? "浏览器" : "Browser"} max><Page lang={lang} scroll={scroll} /></Window>
        <div className={`m-over ${game ? "on" : ""}`}><Window title="Veloren" dark max><Game /></Window></div>
        <Taskbar lang={lang} on={game ? 3 : 2} />
      </Picture>
      <img className="p-ui" src={shot(`ui-touch-${lang}-${theme}`)} alt="" />
      <Finger x={x} y={y} on={[1, 2, 4, 5, 7, 8, 10, 11].includes(step)} down={[2, 5, 8, 11].includes(step)} />
    </PhoneFrame>
  );
}
