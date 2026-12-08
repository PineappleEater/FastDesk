import { flushSync } from "react-dom";

export const APPLE_EASE = [0.22, 1, 0.36, 1] as const;

export const SPRING_PILL = {
  type: "spring" as const,
  stiffness: 420,
  damping: 38,
  mass: 0.85,
};

export const SPRING_PANEL = {
  type: "spring" as const,
  stiffness: 360,
  damping: 36,
  mass: 0.9,
};

export const TWEEN_SMOOTH = {
  duration: 0.24,
  ease: APPLE_EASE,
};

export const TWEEN_REVEAL = {
  duration: 0.38,
  ease: APPLE_EASE,
};

export const REVEAL_VIEWPORT = {
  once: true,
  amount: 0.08 as const,
};

export function runViewTransition(update: () => void) {
  const prefersReduced =
    typeof window !== "undefined" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const doc = document as Document & {
    startViewTransition?: (callback: () => void) => { finished?: Promise<void> };
  };

  if (!prefersReduced && typeof doc.startViewTransition === "function") {
    doc.startViewTransition(() => {
      flushSync(update);
    });
    return;
  }

  update();
}
