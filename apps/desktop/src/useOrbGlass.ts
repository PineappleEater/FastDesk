import { useLayoutEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";

// Stable slots shared with FDOrbSurfaces. Coordinates are WebView CSS pixels.
const surfaces = [
  ".fs-capsule.fs-shown",
  ".cc-menu:not(.closing)",
  ".cc-submenu:not(.closing)",
  ".topbar-hover-tip",
  ".route-upgrade-banner",
];

export function useOrbGlass(enabled: boolean, fullscreen: boolean) {
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const host = root.current;
    if (!enabled || !host) return;
    let last = "";
    let frame = 0;
    let disposed = false;
    let sending = false;
    let queued = false;
    let elements: (HTMLElement | null)[] = [];

    const schedule = () => {
      if (!disposed && !frame) frame = requestAnimationFrame(sync);
    };
    const resize = new ResizeObserver(schedule);
    const invalidate = () => {
      last = "";
      schedule();
    };

    async function sync() {
      frame = 0;
      if (sending) {
        queued = true;
        return;
      }
      const next = surfaces.map((selector) => host!.querySelector<HTMLElement>(selector));
      if (next.some((el, i) => el !== elements[i])) {
        resize.disconnect();
        for (const el of elements) el?.removeAttribute("data-native-glass");
        elements = next;
        for (const el of elements) if (el) resize.observe(el);
        last = "";
      }
      const rects = next.map((el) => {
        if (!el) return [0, 0, 0, 0, 0];
        const { x, y, width, height } = el.getBoundingClientRect();
        const radius = parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0;
        return [x, y, width, height, radius];
      });
      const layout = { width: window.innerWidth, fullscreen, rects };
      const key = JSON.stringify(layout);
      if (key === last) return;
      last = key;
      sending = true;
      // A short window can leave part of a menu outside the video. Only
      // replace individual backgrounds once AppKit confirms full coverage.
      const mask = await invoke<number>("set_orb_glass", layout).catch(() => 0);
      if (disposed) return;
      next.forEach((el, i) => el?.toggleAttribute("data-native-glass", !!(mask & (1 << i))));
      sending = false;
      if (queued) {
        queued = false;
        schedule();
      }
    }

    host.setAttribute("data-mac-orb", "");
    const changes = new MutationObserver(schedule);
    changes.observe(host, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "style"] });
    changes.observe(document.documentElement, { attributes: true, attributeFilter: ["style"] });
    window.addEventListener("resize", invalidate);
    window.addEventListener("fastdesk-orb-layout", invalidate);
    schedule();
    return () => {
      disposed = true;
      cancelAnimationFrame(frame);
      changes.disconnect();
      resize.disconnect();
      window.removeEventListener("resize", invalidate);
      window.removeEventListener("fastdesk-orb-layout", invalidate);
      host.removeAttribute("data-mac-orb");
      elements.forEach((el) => el?.removeAttribute("data-native-glass"));
      void invoke("set_orb_glass", {
        fullscreen, width: window.innerWidth, rects: surfaces.map(() => [0, 0, 0, 0, 0]),
      }).catch(() => {});
    };
  }, [enabled, fullscreen]);
  return root;
}
