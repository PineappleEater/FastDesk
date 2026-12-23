import { useRef, useState } from "react";
import type { Lang } from "../i18n";
import { Cursor, Desktop } from "./Desktop";
import { Finger } from "./Phone";
import { Fit, stillMotion, useOnScreen, useScene, useTravel } from "./motion";

/** 0 rest · 1 point at the title bar · 2 hold the left key · 3 drag · 4 let go · 5 back to the start */
const DRAG = [900, 900, 450, 1500, 1300, 900] as const;

/** An iPad that turns with the page. Once it lies on its side, both hands move a window. */
export function Tablet({ lang, theme, children }: { lang: Lang; theme: string; children: React.ReactNode }) {
  const track = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(false);
  const [settled, setSettled] = useState(false);
  const near = useOnScreen(track, "0px");
  useTravel(track, (progress, el) => {
    const p = stillMotion() ? 1 : Math.min(Math.max((progress - 0.12) / 0.5, 0), 1);
    const turn = p * p * (3 - 2 * p);
    el.style.setProperty("--turn", String(turn));
    setWide(turn > 0.5);
    setSettled(turn > 0.98);
  });
  const step = useScene(DRAG, near && settled, 0);
  const moved = step === 3 || step === 4;
  const holding = step === 2 || step === 3;
  return (
    <div ref={track} className="turn">
      <div className="turn-view">
        {children}
        <div className="turn-room">
          <div className={`tablet ${wide ? "is-wide" : ""}`}>
            <Fit w={1210} h={834}>
              <div className="t-tall">
                <div className="p-picture" style={{ top: 65.67, height: 810, width: 834 }}>
                  <div style={{ width: 1040, height: 1010, transform: "scale(.80192)" }}><TallDesktop lang={lang} /></div>
                </div>
                <img className="p-ui" src={`/shots/ui-ipadp-${lang}-${theme}.webp`} alt="" loading="lazy" />
              </div>
              <div className="t-wide">
                <div className="p-picture" style={{ left: 72, top: 65, width: 956.33, height: 769 }}>
                  <div style={{ width: 1200, height: 965, transform: "scale(.79694)" }}>
                    <Desktop lang={lang} stage={3} w={1200} h={965} shift={moved ? [-430, 130] : [0, 0]}>
                      <Cursor x={step === 0 ? 990 : moved ? 420 : 850} y={step === 0 ? 700 : moved ? 292 : 162} />
                    </Desktop>
                  </div>
                </div>
                <img className="p-ui" src={`/shots/ui-ipad-${lang}-${theme}.webp`} alt="" loading="lazy" />
                <Finger x={36} y={582} on={step >= 2 && step <= 3} down={holding} />
                <Finger x={step === 0 ? 1108 : moved ? 1072 : 1092} y={step === 0 ? 560 : moved ? 430 : 350} on={step >= 1 && step <= 3} down={step === 1 || step === 3} />
              </div>
            </Fit>
          </div>
        </div>
      </div>
    </div>
  );
}

const TallDesktop = ({ lang }: { lang: Lang }) => <Desktop lang={lang} stage={3} w={1040} h={1010} />;
