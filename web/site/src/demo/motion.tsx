import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from "react";

export const stillMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Slows every scene down while pictures for the README are taken, and notes when it began. */
type Recorder = { __slow?: number; __began?: number };
export const pace = () => (window as Recorder).__slow ?? 1;

/** Walks through a scene: each number is how long that step stays, in ms. Without motion it shows `rest`. */
export function useScene(steps: readonly number[], playing: boolean, rest: number): number {
  const [step, setStep] = useState(0);
  useEffect(() => {
    if (stillMotion()) return setStep(rest);
    if (!playing) return;
    let at = 0;
    let timer = 0;
    if (pace() !== 1) (window as Recorder).__began ??= performance.now();
    const next = () => {
      setStep(at);
      timer = window.setTimeout(() => { at = (at + 1) % steps.length; next(); }, steps[at] * pace());
    };
    next();
    return () => clearTimeout(timer);
  }, [playing, steps, rest]);
  return step;
}

/** True while the element is on screen. */
export function useOnScreen(ref: RefObject<Element | null>, margin = "-20% 0px -20% 0px"): boolean {
  const [on, setOn] = useState(false);
  useEffect(() => {
    const seen = new IntersectionObserver(([e]) => setOn(e.isIntersecting), { rootMargin: margin });
    seen.observe(ref.current!);
    return () => seen.disconnect();
  }, [ref, margin]);
  return on;
}

/** Calls back with 0 to 1 while the element travels through the window. */
export function useTravel(ref: RefObject<HTMLElement | null>, report: (progress: number, el: HTMLElement) => void) {
  const latest = useRef(report);
  latest.current = report;
  useEffect(() => {
    const el = ref.current!;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const box = el.getBoundingClientRect();
      latest.current(Math.min(Math.max(-box.top / Math.max(box.height - innerHeight, 1), 0), 1), el);
    };
    const ask = () => { frame ||= requestAnimationFrame(measure); };
    measure();
    addEventListener("scroll", ask, { passive: true });
    addEventListener("resize", ask);
    return () => {
      cancelAnimationFrame(frame);
      removeEventListener("scroll", ask);
      removeEventListener("resize", ask);
    };
  }, [ref]);
}

/** Draws children at their real size and scales them to the width available. */
export function Fit({ w, h, className = "", style, children }: { w: number; h: number; className?: string; style?: CSSProperties; children: ReactNode }) {
  const outer = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = outer.current!;
    const set = () => { inner.current!.style.transform = `scale(${el.clientWidth / w})`; };
    set();
    const sized = new ResizeObserver(set);
    sized.observe(el);
    return () => sized.disconnect();
  }, [w]);
  return (
    <div ref={outer} className={`fit ${className}`} style={{ aspectRatio: `${w} / ${h}`, ...style }}>
      <div ref={inner} className="fit-in" style={{ width: w, height: h }}>{children}</div>
    </div>
  );
}
