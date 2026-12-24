import { useRef } from "react";
import type { Lang } from "../i18n";
import { Cursor, Desktop } from "./Desktop";
import { Fit, useOnScreen, useScene } from "./motion";
import { Finger } from "./Phone";

// The thumb on the right moves the pointer, the one on the left clicks.
const STEPS = [1200, 350, 900, 350, 220, 3200, 350, 900, 350, 220, 1600];

/** The iPad app in landscape, with the sample computer in its picture. */
export function Tablet({ lang, theme, alt }: { lang: Lang; theme: string; alt: string }) {
  const box = useRef<HTMLDivElement>(null);
  const step = useScene(STEPS, useOnScreen(box), 0);
  const game = step >= 5 && step <= 9;
  const over = (step >= 2 && step <= 6);
  return (
    <div ref={box} className="tablet" role="img" aria-label={alt}>
      <Fit w={1210} h={834}>
        <div className="p-picture p-wide">
          <div style={{ width: 1200, height: 1016, transform: "scale(.79694)" }}>
            <Desktop lang={lang} game={game} w={1200} h={1016}><Cursor className={step === 4 || step === 9 ? "press" : ""} x={over ? 616 : 578} y={over ? 991 : step > 6 && step < 10 ? 991 : 590} /></Desktop>
          </div>
        </div>
        <img className="p-ui" src={`/shots/ui-ipad-${lang}-${theme}.webp`} alt="" loading="lazy" />
        <Finger x={over ? 1108 : 1078} y={over ? 640 : 500} on={[1, 2, 6, 7].includes(step)} down={[2, 7].includes(step)} />
        <Finger x={36} y={563} on={[3, 4, 8, 9].includes(step)} down={[4, 9].includes(step)} />
      </Fit>
    </div>
  );
}
