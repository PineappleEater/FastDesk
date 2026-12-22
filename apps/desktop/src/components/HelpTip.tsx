import { useEffect, useId, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { createPortal } from "react-dom";
import { CircleHelp } from "lucide-react";

/** Matches the fade in styles.css. */
const FADE_MS = 160;

type Props = {
  label: string; children: string;
  /** Inside a menu item, which is a button itself. Screen readers get the text as part of the item. */
  inline?: boolean;
};

export default function HelpTip({ label, children, inline }: Props) {
  const id = useId();
  const button = useRef<HTMLElement>(null);
  const tip = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState(false);
  const [pinned, setPinned] = useState(false);
  // The text stays mounted while it fades out.
  const [mounted, setMounted] = useState(false);

  useEffect(() => {
    if (open) {
      setMounted(true);
      return;
    }
    const timer = window.setTimeout(() => setMounted(false), FADE_MS);
    return () => window.clearTimeout(timer);
  }, [open]);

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
  }, [open, mounted, children]);

  return (
    <span className="fd-help" onMouseLeave={() => { if (!pinned) setOpen(false); }}>
      {inline ? <span ref={button} className="fd-help-mark" role="img" aria-label={children}
        onMouseEnter={() => setOpen(true)} onClick={(event) => event.stopPropagation()}>
        <CircleHelp size={14} strokeWidth={1.7} aria-hidden="true" />
      </span> : <button
        ref={button as RefObject<HTMLButtonElement>}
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
      </button>}
      {(open || mounted) && createPortal(
        <span className={open ? "fd-help-tip" : "fd-help-tip closing"} ref={tip} role="tooltip" id={id}>{children}</span>,
        document.body
      )}
    </span>
  );
}
