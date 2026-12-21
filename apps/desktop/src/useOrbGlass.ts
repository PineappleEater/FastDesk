import { useLayoutEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { solidQuery, type GlassMaterial } from "./components/GlassSettings";

// Stable slots shared with FDOrbSurfaces. Coordinates are WebView CSS pixels.
const orbSurfaces = [
  ".fs-capsule.fs-shown",
  ".cc-menu",
  ".cc-submenu",
  ".topbar-hover-tip",
  ".route-upgrade-banner",
];

// Match FDConsoleSurfaceCount. Count direct children only, excluding window controls.
const consoleSurfaces = [
  ".fd-sidebar",
  ".fd-header",
  ".fd-route-pill",
  ...Array.from({ length: 6 }, (_, i) => `.fd-header-actions > .fd-circle-btn:nth-of-type(${i + 1})`),
];

// Windows also draws the windowed top bar. Only the floating controls
// belong in the window region, never their full-width transparent wrapper.
const winOrbSurfaces = [".stream-topbar:not(.fs-hidden)", ...orbSurfaces.slice(1)];
const winConsoleSurfaces = [".fd-sidebar"];

export function useConsoleGlass(os: string, material: GlassMaterial) {
  return useWindowGlass(os === "macos" || os === "windows", false, "console", os === "windows", material);
}

export function useOrbGlass(enabled: boolean, fullscreen: boolean, mac: boolean) {
  return useWindowGlass(enabled, fullscreen, "orb", !mac, "acrylic");
}

function useWindowGlass(enabled: boolean, fullscreen: boolean, kind: "console" | "orb",
                        windows: boolean, material: GlassMaterial) {
  const surfaces = kind === "orb"
    ? (windows ? winOrbSurfaces : orbSurfaces)
    : (windows ? winConsoleSurfaces : consoleSurfaces);
  const command = windows ? "set_windows_glass" : kind === "orb" ? "set_orb_glass" : "set_console_glass";
  const root = useRef<HTMLDivElement>(null);
  const materialRef = useRef(material);
  useLayoutEffect(() => {
    materialRef.current = material;
    if (windows) window.dispatchEvent(new Event("fastdesk-glass-material"));
  }, [windows, material]);
  useLayoutEffect(() => {
    const host = root.current;
    if (!enabled || !host) return;
    const header = kind === "console" ? host.querySelector(".fd-header") : null;
    const select = (selector: string) => host.querySelector<HTMLElement>(selector);
    const reduced = windows ? matchMedia(solidQuery) : null;
    const marker = windows ? "data-windows-orb" : "data-mac-orb";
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
      const next = surfaces.map(select);
      // A submenu swap must not detach the still-visible toolbar and menu
      // while native layout catches up. Only replace changed observers.
      next.forEach((el, i) => {
        const previous = elements[i];
        if (el === previous) return;
        if (previous) {
          resize.unobserve(previous);
          previous.removeAttribute("data-native-glass");
        }
        if (el) resize.observe(el);
        last = "";
      });
      elements = next;
      const rects = next.map((el) => {
        if (!el) return [0, 0, 0, 0, 0];
        const { x, y, width, height } = el.getBoundingClientRect();
        const radius = parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0;
        return [x, y, width, height, radius];
      });
      const layout = windows ? {
        width: window.innerWidth,
        rects: kind === "orb" ? rects : [],
        dark: document.documentElement.dataset.theme === "dark",
        material: reduced?.matches ? "none" : materialRef.current,
      } : { width: window.innerWidth, fullscreen, rects };
      const key = JSON.stringify(layout);
      if (key === last) return;
      last = key;
      sending = true;
      // Keep the solid surface until the compositor accepts its background.
      const mask = await invoke<number>(command, layout).catch(() => 0);
      if (disposed) return;
      next.forEach((el, i) => el?.toggleAttribute("data-native-glass", !!(mask & (1 << i))));
      sending = false;
      if (queued) {
        queued = false;
        schedule();
      }
    }

    if (kind === "orb") host.setAttribute(marker, "");
    if (windows) {
      window.addEventListener("fastdesk-glass-material", invalidate);
      window.addEventListener("focus", invalidate);
      reduced?.addEventListener("change", invalidate);
    }
    const changes = new MutationObserver(schedule);
    changes.observe(header ?? host, {
      childList: true, subtree: true, attributes: true, attributeFilter: ["class", "style"],
      characterData: kind === "console",
    });
    changes.observe(document.documentElement, {
      attributes: true, attributeFilter: windows ? ["style", "data-theme"] : ["style"],
    });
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
      host.removeAttribute(marker);
      if (windows) {
        window.removeEventListener("fastdesk-glass-material", invalidate);
        window.removeEventListener("focus", invalidate);
        reduced?.removeEventListener("change", invalidate);
      }
      elements.forEach((el) => el?.removeAttribute("data-native-glass"));
      void invoke(command, windows ? {
        width: window.innerWidth, dark: false, material: "none",
        rects: kind === "orb" ? surfaces.map(() => [0, 0, 0, 0, 0]) : [],
      } : {
        fullscreen, width: window.innerWidth, rects: surfaces.map(() => [0, 0, 0, 0, 0]),
      }).catch(() => {});
    };
  }, [enabled, fullscreen, kind, command, surfaces, windows]);
  return root;
}
