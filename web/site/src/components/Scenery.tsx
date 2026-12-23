import { useEffect, useRef, useState } from "react";
import { createLandscape } from "../landscape";

/** The moving landscape. Falls back to the still picture underneath it. */
export function Scenery({ theme, className = "", horizon = 0, enter = false, pan }: { theme: "light" | "dark"; className?: string; horizon?: number; enter?: boolean; pan?: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const wanted = useRef({ night: 0, pan: 0 });
  const [live, setLive] = useState(false);
  wanted.current.night = theme === "dark" ? 1 : 0;
  wanted.current.pan = pan ?? 0;

  useEffect(() => {
    const el = canvas.current!;
    const land = createLandscape(el);
    if (!land) return;
    const still = matchMedia("(prefers-reduced-motion: reduce)");
    const recording = "__slow" in window; // README pictures keep the land still
    let frame = 0, visible = false, born = 0, last = 0;
    let night = wanted.current.night, at = wanted.current.pan;
    let lean = [0, 0], goal = [0, 0];

    const size = () => {
      const box = el.getBoundingClientRect();
      const scale = Math.min(devicePixelRatio, 1.75, 2400 / Math.max(box.width, 1));
      land.resize(Math.round(box.width * scale), Math.round(box.height * scale));
    };
    const render = (now: number) => {
      born ||= now;
      const step = Math.min((now - last) / 1000, 0.1);
      last = now;
      const ease = (from: number, to: number, speed: number) => (still.matches ? to : from + (to - from) * (1 - Math.exp(-step * speed)));
      night = ease(night, wanted.current.night, 1.8);
      at = ease(at, wanted.current.pan, 2.4);
      lean = lean.map((v, i) => ease(v, goal[i], 3));
      const box = el.getBoundingClientRect();
      const open = Math.min((now - born) / 2200, 1);
      land.draw({
        time: still.matches || recording ? 0 : now / 1000,
        night,
        scroll: Math.min(Math.max(-box.top / box.height, enter ? 0 : -0.6), 1),
        rise: enter && !still.matches && !recording ? 1 - (1 - open) ** 4 : 1,
        lean: [lean[0] + at, lean[1]],
        horizon,
      });
      if (visible && !still.matches) frame = requestAnimationFrame(render);
    };
    const wake = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(render);
    };
    const follow = (e: PointerEvent) => {
      if (e.pointerType === "mouse") goal = [(e.clientX / innerWidth) * 2 - 1, (e.clientY / innerHeight) * 2 - 1];
    };
    const sized = new ResizeObserver(() => { size(); wake(); });
    const seen = new IntersectionObserver(([e]) => { visible = e.isIntersecting; if (visible) wake(); }, { rootMargin: "120px" });
    size();
    sized.observe(el);
    seen.observe(el);
    addEventListener("pointermove", follow, { passive: true });
    still.addEventListener("change", wake);
    el.addEventListener("webglcontextlost", () => setLive(false));
    setLive(true);
    return () => {
      cancelAnimationFrame(frame);
      sized.disconnect();
      seen.disconnect();
      removeEventListener("pointermove", follow);
      still.removeEventListener("change", wake);
    };
  }, [horizon, enter]);

  return (
    <div className={`scenery ${live ? "is-live" : ""} ${className}`} aria-hidden="true">
      <canvas ref={canvas} />
    </div>
  );
}
