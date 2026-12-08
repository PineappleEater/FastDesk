import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ReactNode } from "react";

export interface LiquidTabItem {
  id: string;
  label: ReactNode;
  title?: string;
  disabled?: boolean;
}

export interface LiquidTabsProps {
  items: LiquidTabItem[];
  activeId: string;
  onSelect: (id: string) => void;
  size?: "xs" | "sm" | "md";
  className?: string;
  fullWidth?: boolean;
  ariaLabel?: string;
}

interface PillRect {
  x: number;
  w: number;
}

export default function LiquidTabs({
  items,
  activeId,
  onSelect,
  size = "sm",
  className = "",
  fullWidth = false,
  ariaLabel,
}: LiquidTabsProps) {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const btnRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const [activeRect, setActiveRect] = useState<PillRect>({ x: 0, w: 0 });
  const [hoverId, setHoverId] = useState<string | null>(null);
  const [hoverRect, setHoverRect] = useState<PillRect>({ x: 0, w: 0 });
  const [pressedId, setPressedId] = useState<string | null>(null);
  const [animated, setAnimated] = useState(false);

  const measureId = useCallback((id: string | null): PillRect | null => {
    if (!id) return null;
    const el = btnRefs.current.get(id);
    if (!el) return null;
    return { x: el.offsetLeft, w: el.offsetWidth };
  }, []);

  const syncMeasurements = useCallback(() => {
    const a = measureId(activeId);
    if (a && a.w > 0) {
      setActiveRect((prev) =>
        prev.x === a.x && prev.w === a.w ? prev : a
      );
    } else {
      setActiveRect((prev) => (prev.w === 0 ? prev : { x: 0, w: 0 }));
    }
    if (hoverId) {
      const h = measureId(hoverId);
      if (h && h.w > 0) {
        setHoverRect((prev) =>
          prev.x === h.x && prev.w === h.w ? prev : h
        );
      }
    }
  }, [activeId, hoverId, measureId]);

  const itemsSig = items.map((it) => it.id).join("\0");

  useLayoutEffect(() => {
    syncMeasurements();
  }, [syncMeasurements, itemsSig]);

  // Enable spring transitions only after initial active pill geometry is locked in
  useEffect(() => {
    if (activeRect.w <= 0 || animated) return;
    const raf = requestAnimationFrame(() => setAnimated(true));
    return () => cancelAnimationFrame(raf);
  }, [activeRect.w, animated]);

  useEffect(() => {
    const track = trackRef.current;
    if (!track || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => {
      syncMeasurements();
    });
    ro.observe(track);
    btnRefs.current.forEach((el) => ro.observe(el));
    return () => ro.disconnect();
  }, [syncMeasurements, itemsSig]);

  const showHoverSheen = Boolean(hoverId && hoverId !== activeId && hoverRect.w > 0);
  const activeHovered = hoverId === activeId && activeRect.w > 0;
  const activePressed = pressedId === activeId && activeRect.w > 0;

  return (
    <div
      ref={trackRef}
      role="tablist"
      aria-label={ariaLabel}
      className={`lg-tabs-track lg-size-${size} ${fullWidth ? "lg-full" : ""} ${className}`}
      onMouseLeave={() => {
        setHoverId(null);
        setPressedId(null);
      }}
    >
      {/* Fluid translucent glass hover sheen */}
      <span
        aria-hidden="true"
        className={`lg-tabs-hover-pill ${showHoverSheen ? "visible" : ""}`}
        style={{
          transform: `translate3d(${hoverRect.x}px, 0, 0)`,
          width: `${hoverRect.w}px`,
        }}
      />

      {/* Apple Liquid Glass active lens with specular highlight & spring glide */}
      <span
        aria-hidden="true"
        className={`lg-tabs-active-pill ${animated ? "animated" : ""} ${
          activePressed ? "pressed" : activeHovered ? "lifted" : ""
        }`}
        style={{
          ["--lg-x" as string]: `${activeRect.x}px`,
          width: `${activeRect.w}px`,
          opacity: activeRect.w > 0 ? 1 : 0,
        }}
      />

      {items.map((item) => {
        const isActive = item.id === activeId;
        return (
          <button
            key={item.id}
            ref={(el) => {
              if (el) {
                btnRefs.current.set(item.id, el);
              } else {
                btnRefs.current.delete(item.id);
              }
            }}
            type="button"
            role="tab"
            aria-selected={isActive}
            disabled={item.disabled}
            title={item.title}
            className={`lg-tab-btn ${isActive ? "active" : ""}`}
            onMouseEnter={() => {
              if (item.disabled) return;
              setHoverId(item.id);
              const rect = measureId(item.id);
              if (rect && rect.w > 0) setHoverRect(rect);
            }}
            onMouseDown={() => {
              if (!item.disabled) setPressedId(item.id);
            }}
            onMouseUp={() => setPressedId(null)}
            onMouseLeave={() => {
              setPressedId((cur) => (cur === item.id ? null : cur));
            }}
            onClick={() => {
              if (!item.disabled) {
                onSelect(item.id);
              }
            }}
          >
            {item.label}
          </button>
        );
      })}
    </div>
  );
}
