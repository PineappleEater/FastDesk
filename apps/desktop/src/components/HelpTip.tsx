import { useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { CircleHelp } from "lucide-react";

export default function HelpTip({ label, children }: { label: string; children: string }) {
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const tip = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState(false);
  const [pinned, setPinned] = useState(false);

  useLayoutEffect(() => {
    const anchor = button.current;
    const popup = tip.current;
    if (!open || !popup || !anchor) return;
    const place = () => {
      const box = anchor.getBoundingClientRect();
      const width = popup.offsetWidth;
      const height = popup.offsetHeight;
      const left = Math.min(box.left + box.width / 2 - width / 2, window.innerWidth - width - 12);
      const top = box.bottom + height + 20 <= window.innerHeight
        ? box.bottom + 6 : box.top - height - 6;
      popup.style.left = Math.max(12, left) + "px";
      popup.style.top = Math.max(12, top) + "px";
    };
    const close = () => {
      setOpen(false);
      setPinned(false);
    };
    const dismiss = (e: Event) => {
      if (!anchor.contains(e.target as Node) && !popup.contains(e.target as Node)) close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    place();
    window.addEventListener("resize", place);
    document.addEventListener("scroll", close, true);
    document.addEventListener("pointerdown", dismiss, true);
    document.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("resize", place);
      document.removeEventListener("scroll", close, true);
      document.removeEventListener("pointerdown", dismiss, true);
      document.removeEventListener("keydown", onKey);
    };
  }, [open, children]);

  return (
    <span className="fd-help" onMouseLeave={() => { if (!pinned) setOpen(false); }}>
      <button
        ref={button}
        type="button"
        aria-label={label}
        aria-describedby={open ? id : undefined}
        aria-expanded={open}
        onMouseEnter={() => setOpen(true)}
        onFocus={() => setOpen(true)}
        onBlur={() => { setOpen(false); setPinned(false); }}
        onClick={(event) => {
          event.stopPropagation();
          setOpen(!pinned);
          setPinned(!pinned);
        }}
      >
        <CircleHelp size={14} strokeWidth={1.7} aria-hidden="true" />
      </button>
      {open && createPortal(
        <span className="fd-help-tip" ref={tip} role="tooltip" id={id}>{children}</span>,
        document.body
      )}
    </span>
  );
}
