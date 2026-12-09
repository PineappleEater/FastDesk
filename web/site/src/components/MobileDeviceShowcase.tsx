import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ChevronDown,
  ChevronLeft,
  ChevronUp,
  ClipboardList,
  EyeOff,
  FolderOpen,
  Globe,
  Hand,
  Keyboard,
  Laptop,
  Monitor,
  Mouse,
  SlidersHorizontal,
  Smartphone,
  Tablet,
  X,
} from "lucide-react";
import { COPY, type Lang } from "../i18n";
import { REVEAL_VIEWPORT, SPRING_PANEL, SPRING_PILL, TWEEN_REVEAL, TWEEN_SMOOTH } from "../lib/motion";
import { useSimulatedTelemetry } from "../hooks/useSimulatedTelemetry";
import { RemoteDesktopCanvas, type DemoHostId } from "./RemoteDesktopCanvas";

type FormFactor = "iphone-portrait" | "iphone-landscape" | "ipad-landscape";
type MobileScreen = "devices" | "stream";
type MobileConnectPhase = "idle" | "connecting" | "entering" | "connected";
type TouchInputMode = "direct" | "trackpad";
type MobileSheet = null | "cc" | "files" | "clipboard";
type KeyboardVariant = "portrait" | "landscape" | "ipad";

const ALPHA_ROWS = [
  ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
  ["a", "s", "d", "f", "g", "h", "j", "k", "l"],
  ["z", "x", "c", "v", "b", "n", "m"],
] as const;

const SYMBOL_ROWS = [
  ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"],
  ["-", "/", ":", ";", "(", ")", "$", "&", "@"],
  [".", ",", "?", "!", "'", "_", "="],
] as const;

export function MobileDeviceShowcase({ lang }: { lang: Lang }) {
  const c = COPY[lang].mobile;

  const [formFactor, setFormFactor] = useState<FormFactor>("iphone-portrait");
  const [screen, setScreen] = useState<MobileScreen>("stream");
  const [hostId, setHostId] = useState<DemoHostId>("win_pc");
  const [connectPhase, setConnectPhase] = useState<MobileConnectPhase>("connected");
  const [connectedToastVisible, setConnectedToastVisible] = useState(false);
  const [sessionKey, setSessionKey] = useState(1);
  const [activityStamp, setActivityStamp] = useState(0);

  const [touchMode, setTouchMode] = useState<TouchInputMode>("direct");
  const [dragLock, setDragLock] = useState(false);
  const [keyboardOpen, setKeyboardOpen] = useState(false);
  const [shiftOn, setShiftOn] = useState(false);
  const [symbolsMode, setSymbolsMode] = useState(false);
  const [imeSecondary, setImeSecondary] = useState(false);
  const [stickyCtrl, setStickyCtrl] = useState(false);
  const [stickyAlt, setStickyAlt] = useState(false);
  const [activeKeyFlash, setActiveKeyFlash] = useState<string | null>(null);
  const [typedText, setTypedText] = useState("");

  // iPad Magic Keyboard & trackpad passthrough state
  const [ipadMagicKeyboard, setIpadMagicKeyboard] = useState(true);
  const [ipadHovering, setIpadHovering] = useState(false);

  // UU-style edge-snapping floating orb state
  const [orbSide, setOrbSide] = useState<"left" | "right">("right");
  const [orbTopPct, setOrbTopPct] = useState(50);
  const [orbOpen, setOrbOpen] = useState(false);
  const [orbDragPos, setOrbDragPos] = useState<{ leftPct: number; topPct: number } | null>(null);

  const [showHud, setShowHud] = useState(true);
  const [landBarVisible, setLandBarVisible] = useState(true);

  const [chroma444, setChroma444] = useState(true);
  const [privacyScreen, setPrivacyScreen] = useState(false);
  const [startMenuOpen, setStartMenuOpen] = useState(false);
  const [taskMgrOpen, setTaskMgrOpen] = useState(false);
  const [sheet, setSheet] = useState<MobileSheet>(null);

  const [cursorPct, setCursorPct] = useState({ x: 52, y: 44 });
  const [clickRipple, setClickRipple] = useState<{ x: number; y: number; key: number } | null>(null);
  const [statusNote, setStatusNote] = useState("");

  const padRef = useRef<HTMLDivElement | null>(null);
  const screenRef = useRef<HTMLDivElement | null>(null);
  const orbHostRef = useRef<HTMLDivElement | null>(null);
  const timersRef = useRef<number[]>([]);
  const noteTimerRef = useRef<number | null>(null);
  const keyFlashTimerRef = useRef<number | null>(null);

  const dragState = useRef<{ active: boolean; lx: number; ly: number }>({
    active: false,
    lx: 0,
    ly: 0,
  });

  const orbDragRef = useRef<{
    active: boolean;
    moved: boolean;
    startX: number;
    startY: number;
    lastLeftPct: number;
    lastTopPct: number;
    rect: DOMRect | null;
  }>({
    active: false,
    moved: false,
    startX: 0,
    startY: 0,
    lastLeftPct: 96,
    lastTopPct: 50,
    rect: null,
  });

  function clearMobTimers() {
    timersRef.current.forEach((id) => window.clearTimeout(id));
    timersRef.current = [];
  }

  useEffect(() => {
    return () => {
      clearMobTimers();
      if (noteTimerRef.current !== null) window.clearTimeout(noteTimerRef.current);
      if (keyFlashTimerRef.current !== null) window.clearTimeout(keyFlashTimerRef.current);
    };
  }, []);

  const telemetry = useSimulatedTelemetry({
    active: screen === "stream" && (connectPhase === "entering" || connectPhase === "connected"),
    hostId,
    fps: 120,
    resolution: "2560×1600",
    chroma444,
    reconfiguring: false,
    sessionKey,
    activityStamp,
  });

  function clamp(v: number, lo: number, hi: number): number {
    return Math.max(lo, Math.min(hi, v));
  }

  function bumpActivity() {
    setActivityStamp(Date.now());
  }

  function flashNote(note: string) {
    setStatusNote(note);
    if (noteTimerRef.current !== null) window.clearTimeout(noteTimerRef.current);
    noteTimerRef.current = window.setTimeout(() => {
      setStatusNote("");
    }, 2600);
  }

  function flashKeyVisual(keyId: string) {
    setActiveKeyFlash(keyId);
    if (keyFlashTimerRef.current !== null) window.clearTimeout(keyFlashTimerRef.current);
    keyFlashTimerRef.current = window.setTimeout(() => {
      setActiveKeyFlash(null);
    }, 130);
  }

  function clearStickyModifiers() {
    setStickyCtrl(false);
    setStickyAlt(false);
  }

  function connectMobileHost(targetHost?: DemoHostId) {
    clearMobTimers();
    const resolved = targetHost ?? hostId;
    if (resolved !== hostId) {
      setHostId(resolved);
    }
    setStartMenuOpen(false);
    setTaskMgrOpen(false);
    setSheet(null);
    setOrbOpen(false);
    setKeyboardOpen(false);
    clearStickyModifiers();
    setScreen("stream");
    setConnectPhase("connecting");
    setConnectedToastVisible(false);

    timersRef.current.push(
      window.setTimeout(() => {
        setSessionKey((k) => k + 1);
        setConnectPhase("entering");
        setConnectedToastVisible(true);
      }, 680),
      window.setTimeout(() => {
        setConnectPhase("connected");
      }, 1100),
      window.setTimeout(() => {
        setConnectedToastVisible(false);
      }, 2280),
    );
  }

  function onTrackpadDown(e: React.PointerEvent<HTMLDivElement>) {
    e.currentTarget.setPointerCapture(e.pointerId);
    bumpActivity();
    dragState.current = { active: true, lx: e.clientX, ly: e.clientY };
  }

  function onTrackpadMove(e: React.PointerEvent<HTMLDivElement>) {
    if (!dragState.current.active || !padRef.current) return;
    bumpActivity();
    const rect = padRef.current.getBoundingClientRect();
    const dx = (((e.clientX - dragState.current.lx) * 1.55) / rect.width) * 100;
    const dy = (((e.clientY - dragState.current.ly) * 1.85) / rect.height) * 100;
    dragState.current.lx = e.clientX;
    dragState.current.ly = e.clientY;
    setCursorPct((cur) => ({
      x: clamp(cur.x + dx, 4, 96),
      y: clamp(cur.y + dy, 6, 92),
    }));
  }

  function onTrackpadUp(e: React.PointerEvent<HTMLDivElement>) {
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    dragState.current.active = false;
  }

  function onScreenPointerDown(e: React.PointerEvent<HTMLDivElement>) {
    if (!screenRef.current || connectPhase === "connecting") return;
    setOrbOpen(false);
    bumpActivity();

    if (formFactor === "ipad-landscape" && ipadMagicKeyboard) {
      const rect = screenRef.current.getBoundingClientRect();
      const nx = clamp(((e.clientX - rect.left) / rect.width) * 100, 3, 97);
      const ny = clamp(((e.clientY - rect.top) / rect.height) * 100, 5, 95);
      setCursorPct({ x: nx, y: ny });
      if (e.button === 2) {
        flashNote(c.ipadMagicRightClickNote);
      } else {
        setClickRipple({ x: nx, y: ny, key: Date.now() });
        flashNote(`${c.leftClick} (${Math.round((nx / 100) * 2560)}, ${Math.round((ny / 100) * 1600)})`);
      }
      return;
    }

    if (touchMode === "direct") {
      const rect = screenRef.current.getBoundingClientRect();
      const nx = clamp(((e.clientX - rect.left) / rect.width) * 100, 3, 97);
      const ny = clamp(((e.clientY - rect.top) / rect.height) * 100, 5, 95);
      setCursorPct({ x: nx, y: ny });
      setClickRipple({ x: nx, y: ny, key: Date.now() });
      flashNote(`Tap (${Math.round((nx / 100) * 2560)}, ${Math.round((ny / 100) * 1600)})`);
    } else {
      dragState.current = { active: true, lx: e.clientX, ly: e.clientY };
    }
  }

  function onScreenPointerMove(e: React.PointerEvent<HTMLDivElement>) {
    if (!screenRef.current || connectPhase === "connecting") return;

    // On iPad with Magic Keyboard / trackpad passthrough ON, hovering smoothly glides remote cursor
    if (formFactor === "ipad-landscape" && ipadMagicKeyboard) {
      const rect = screenRef.current.getBoundingClientRect();
      const nx = clamp(((e.clientX - rect.left) / rect.width) * 100, 3, 97);
      const ny = clamp(((e.clientY - rect.top) / rect.height) * 100, 5, 95);
      setCursorPct({ x: nx, y: ny });
      return;
    }

    if (touchMode !== "trackpad" || !dragState.current.active) return;
    bumpActivity();
    const rect = screenRef.current.getBoundingClientRect();
    const dx = ((e.clientX - dragState.current.lx) / rect.width) * 100;
    const dy = ((e.clientY - dragState.current.ly) / rect.height) * 100;
    dragState.current.lx = e.clientX;
    dragState.current.ly = e.clientY;
    setCursorPct((cur) => ({
      x: clamp(cur.x + dx, 3, 97),
      y: clamp(cur.y + dy, 5, 95),
    }));
  }

  function onScreenPointerUp() {
    dragState.current.active = false;
  }

  function formatModifierPrefix(): string {
    const parts: string[] = [];
    if (stickyCtrl) parts.push("Ctrl");
    if (stickyAlt) parts.push(hostId === "macm4" ? "⌥" : "Alt");
    return parts.length > 0 ? `${parts.join("+")}+` : "";
  }

  function toggleStickyMod(mod: "ctrl" | "alt") {
    bumpActivity();
    if (mod === "ctrl") {
      setStickyCtrl((prev) => {
        const next = !prev;
        if (next) flashNote(c.stickyActive("Ctrl"));
        return next;
      });
    } else {
      setStickyAlt((prev) => {
        const next = !prev;
        if (next) flashNote(c.stickyActive("Alt"));
        return next;
      });
    }
  }

  function triggerPcShortcut(kind: "win" | "esc" | "tab" | "taskmgr", customNote?: string) {
    bumpActivity();
    const prefix = formatModifierPrefix();
    if (kind === "win") {
      setStartMenuOpen((v) => !v);
      const label = hostId === "win_pc" ? "Win" : "⌘";
      flashNote(customNote ?? (prefix ? c.comboSent(`${prefix}${label}`) : hostId === "win_pc" ? "Win" : "⌘ Spotlight"));
      if (prefix) clearStickyModifiers();
    } else if (kind === "taskmgr") {
      setTaskMgrOpen((v) => !v);
      flashNote(customNote ?? (hostId === "win_pc" ? c.taskMgr : c.activityMon));
    } else if (kind === "esc") {
      setStartMenuOpen(false);
      setTaskMgrOpen(false);
      clearStickyModifiers();
      flashNote(customNote ?? (prefix ? c.comboSent(`${prefix}Esc`) : "Esc"));
    } else if (kind === "tab") {
      if (prefix) {
        flashNote(c.comboSent(`${prefix}Tab`));
        clearStickyModifiers();
      } else {
        setTypedText((prev) => (prev.length < 26 ? `${prev}  ` : prev));
        flashNote("Tab");
      }
    }
  }

  function triggerArrow(arrow: "←" | "↑" | "↓" | "→") {
    bumpActivity();
    const prefix = formatModifierPrefix();
    flashNote(prefix ? c.comboSent(`${prefix}${arrow}`) : arrow);
    if (prefix) clearStickyModifiers();
  }

  function pressKey(rawKey: string) {
    bumpActivity();
    if (rawKey === "BACK") {
      flashKeyVisual("backspace");
      setTypedText((prev) => prev.slice(0, -1));
      return;
    }
    if (rawKey === "ENTER") {
      flashKeyVisual("enter");
      flashNote(typedText ? `Run: ${typedText}` : "Return");
      setTypedText("");
      clearStickyModifiers();
      return;
    }
    if (rawKey === "SPACE") {
      flashKeyVisual(" ");
      if (stickyCtrl || stickyAlt) {
        const prefix = formatModifierPrefix();
        flashNote(c.comboSent(`${prefix}Space`));
        clearStickyModifiers();
      } else {
        setTypedText((prev) => (prev.length < 28 ? `${prev} ` : prev));
      }
      return;
    }

    const outChar = shiftOn && !symbolsMode && rawKey.length === 1 ? rawKey.toUpperCase() : rawKey;
    flashKeyVisual(rawKey.toLowerCase());

    if (stickyCtrl || stickyAlt) {
      const prefix = formatModifierPrefix();
      flashNote(c.comboSent(`${prefix}${outChar.toUpperCase()}`));
      clearStickyModifiers();
      if (shiftOn) setShiftOn(false);
      return;
    }

    setTypedText((prev) => (prev.length < 28 ? `${prev}${outChar}` : prev));
    if (shiftOn) setShiftOn(false);
  }

  function toggleImeLang() {
    bumpActivity();
    setImeSecondary((prev) => {
      const next = !prev;
      flashNote(c.imeSwitched(next ? c.imeSecondary : c.imePrimary));
      return next;
    });
  }

  function toggleSoftKeyboard() {
    setOrbOpen(false);
    setSheet(null);
    if (formFactor === "ipad-landscape" && ipadMagicKeyboard) {
      setIpadMagicKeyboard(false);
      setKeyboardOpen(true);
      return;
    }
    setKeyboardOpen((v) => {
      const next = !v;
      if (!next) clearStickyModifiers();
      return next;
    });
  }

  function toggleIpadMagicMode(nextVal?: boolean) {
    setOrbOpen(false);
    setIpadMagicKeyboard((prev) => {
      const next = nextVal ?? !prev;
      if (next) {
        setKeyboardOpen(false);
        clearStickyModifiers();
        flashNote(hostId === "win_pc" ? c.ipadMagicHintWin : c.ipadMagicHint);
      } else {
        flashNote(c.ipadTouchMode);
      }
      return next;
    });
  }

  // Keep latest handlers in a ref so physical keyboard typing stays fresh without re-binding on every keystroke
  const keyHandlerRef = useRef<(e: KeyboardEvent) => void>(() => {});
  keyHandlerRef.current = (e: KeyboardEvent) => {
    const activePass =
      screen === "stream" &&
      connectPhase !== "connecting" &&
      (keyboardOpen || (formFactor === "ipad-landscape" && ipadMagicKeyboard && ipadHovering));

    if (!activePass) return;

    const target = e.target as HTMLElement | null;
    if (
      target &&
      (target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.tagName === "SELECT" ||
        target.isContentEditable)
    ) {
      return;
    }

    if (e.metaKey || e.ctrlKey || e.altKey) return;

    if (e.key === "CapsLock" && formFactor === "ipad-landscape" && ipadMagicKeyboard) {
      e.preventDefault();
      triggerPcShortcut("esc", "Caps Lock → Esc");
      return;
    }

    if (e.key === "Escape") {
      e.preventDefault();
      triggerPcShortcut("esc");
      return;
    }
    if (e.key === "Tab") {
      e.preventDefault();
      triggerPcShortcut("tab");
      return;
    }
    if (e.key === "Backspace") {
      e.preventDefault();
      pressKey("BACK");
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      pressKey("ENTER");
      return;
    }
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      triggerArrow("←");
      return;
    }
    if (e.key === "ArrowUp") {
      e.preventDefault();
      triggerArrow("↑");
      return;
    }
    if (e.key === "ArrowDown") {
      e.preventDefault();
      triggerArrow("↓");
      return;
    }
    if (e.key === "ArrowRight") {
      e.preventDefault();
      triggerArrow("→");
      return;
    }
    if (e.key.length === 1) {
      if (e.key === " ") {
        e.preventDefault();
        pressKey("SPACE");
      } else {
        pressKey(e.key);
      }
    }
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => keyHandlerRef.current(e);
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  // UU-style floating orb pointer drag + edge snap handlers
  function onOrbPointerDown(e: React.PointerEvent<HTMLButtonElement>) {
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const rect = orbHostRef.current?.getBoundingClientRect() ?? null;
    orbDragRef.current = {
      active: true,
      moved: false,
      startX: e.clientX,
      startY: e.clientY,
      lastLeftPct: orbSide === "right" ? 96 : 4,
      lastTopPct: orbTopPct,
      rect,
    };
  }

  function onOrbPointerMove(e: React.PointerEvent<HTMLButtonElement>) {
    const st = orbDragRef.current;
    if (!st.active || !st.rect) return;
    const dist = Math.hypot(e.clientX - st.startX, e.clientY - st.startY);
    if (!st.moved && dist < 6) return;
    st.moved = true;
    setOrbOpen(false);
    const leftPct = clamp(((e.clientX - st.rect.left) / st.rect.width) * 100, 4, 96);
    const topPct = clamp(((e.clientY - st.rect.top) / st.rect.height) * 100, 16, 82);
    st.lastLeftPct = leftPct;
    st.lastTopPct = topPct;
    setOrbDragPos({ leftPct, topPct });
  }

  function onOrbPointerUp(e: React.PointerEvent<HTMLButtonElement>) {
    e.stopPropagation();
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    const st = orbDragRef.current;
    if (!st.active) return;
    st.active = false;

    if (st.moved) {
      const snappedSide: "left" | "right" = st.lastLeftPct < 50 ? "left" : "right";
      setOrbSide(snappedSide);
      setOrbTopPct(st.lastTopPct);
      setOrbDragPos(null);
      flashNote(snappedSide === "left" ? c.orbSnappedLeft : c.orbSnappedRight);
    } else {
      setOrbOpen((v) => !v);
    }
  }

  const pxX = Math.round((cursorPct.x / 100) * 2560);
  const pxY = Math.round((cursorPct.y / 100) * 1600);
  const activeRttStr = (telemetry?.rttMs ?? (hostId === "win_pc" ? 1.2 : 3.8)).toFixed(1);
  const activeFps = telemetry?.fps ?? 120;
  const hostWallpaper = hostId === "win_pc" ? "/wallpapers/win-studio.jpg" : "/wallpapers/mac-alpine.jpg";

  function renderDockControls(compactBar?: boolean) {
    return (
      <div className={`mob-glass-dock ${compactBar ? "compact" : ""}`}>
        <button
          type="button"
          className={`mob-dock-pill ${keyboardOpen ? "active" : ""}`}
          onClick={toggleSoftKeyboard}
        >
          <Keyboard size={12} />
          <span>{keyboardOpen ? c.keyboardHide : c.keyboardBtn}</span>
        </button>

        <button
          type="button"
          className={`mob-dock-pill ${touchMode === "trackpad" ? "active" : ""}`}
          onClick={() => {
            setOrbOpen(false);
            setTouchMode((m) => (m === "direct" ? "trackpad" : "direct"));
            setDragLock(false);
          }}
        >
          {touchMode === "direct" ? <Hand size={12} /> : <Mouse size={12} />}
          <span>{touchMode === "direct" ? c.modeDirect : c.modeTrackpad}</span>
        </button>

        {!compactBar && (
          <button
            type="button"
            className={`mob-dock-pill ${privacyScreen ? "active" : ""}`}
            onClick={() => {
              setOrbOpen(false);
              setPrivacyScreen((v) => !v);
            }}
          >
            <EyeOff size={11.5} />
            <span>{c.orbPrivacy}</span>
          </button>
        )}
      </div>
    );
  }

  function renderNativeSystemKeyboard(variant: KeyboardVariant) {
    const rows = symbolsMode ? SYMBOL_ROWS : ALPHA_ROWS;
    const isIpad = variant === "ipad";

    return (
      <div
        className={`mob-syskbd-wrap mob-syskbd-${variant}`}
        onPointerDown={(e) => e.stopPropagation()}
      >
        {/* Slim FastDesk PC shortcut strip (iOS inputAccessoryView) docked flush above native keyboard */}
        <div className="mob-accessory-bar" role="toolbar" aria-label="FastDesk PC shortcut strip">
          <div className="mob-accessory-keys">
            <button
              type="button"
              className="mob-acc-key"
              onClick={() => triggerPcShortcut("esc")}
            >
              Esc
            </button>
            <button
              type="button"
              className="mob-acc-key"
              onClick={() => triggerPcShortcut("tab")}
            >
              Tab
            </button>
            <button
              type="button"
              className={`mob-acc-key mob-acc-mod ${stickyCtrl ? "is-sticky" : ""}`}
              aria-pressed={stickyCtrl}
              onClick={() => toggleStickyMod("ctrl")}
            >
              Ctrl
            </button>
            <button
              type="button"
              className={`mob-acc-key mob-acc-mod ${stickyAlt ? "is-sticky" : ""}`}
              aria-pressed={stickyAlt}
              onClick={() => toggleStickyMod("alt")}
            >
              Alt
            </button>
            <button
              type="button"
              className={`mob-acc-key mob-acc-mod ${startMenuOpen ? "is-sticky" : ""}`}
              aria-pressed={startMenuOpen}
              onClick={() => triggerPcShortcut("win")}
            >
              {hostId === "win_pc" ? "Win" : "⌘"}
            </button>
            <span className="mob-acc-sep" aria-hidden="true" />
            <button
              type="button"
              className="mob-acc-key mob-acc-arrow"
              aria-label="Left"
              onClick={() => triggerArrow("←")}
            >
              ←
            </button>
            <button
              type="button"
              className="mob-acc-key mob-acc-arrow"
              aria-label="Up"
              onClick={() => triggerArrow("↑")}
            >
              ↑
            </button>
            <button
              type="button"
              className="mob-acc-key mob-acc-arrow"
              aria-label="Down"
              onClick={() => triggerArrow("↓")}
            >
              ↓
            </button>
            <button
              type="button"
              className="mob-acc-key mob-acc-arrow"
              aria-label="Right"
              onClick={() => triggerArrow("→")}
            >
              →
            </button>
          </div>
          <button
            type="button"
            className="mob-acc-dismiss"
            onClick={() => {
              setKeyboardOpen(false);
              clearStickyModifiers();
            }}
            title={c.keyboardHide}
          >
            <ChevronDown size={10.5} />
            <span>{c.keyboardHide}</span>
          </button>
        </div>

        {/* Authentic iOS / iPadOS Native System Keyboard */}
        <div className="mob-syskbd-body">
          <div className="mob-syskbd-caption">
            <span className="mob-syskbd-ime-tag">
              {isIpad ? c.nativeKbdCaptionIpados : c.nativeKbdCaptionIos}
            </span>
            <button
              type="button"
              className="mob-syskbd-ime-pill"
              onClick={toggleImeLang}
            >
              {imeSecondary ? c.imeSecondary : c.imePrimary}
            </button>
          </div>

          <div className="mob-syskbd-rows">
            <div className="mob-syskbd-row">
              {rows[0].map((ch) => (
                <button
                  key={ch}
                  type="button"
                  className={`mob-syskey ${activeKeyFlash === ch ? "is-pressed" : ""}`}
                  onClick={() => pressKey(ch)}
                >
                  {shiftOn && !symbolsMode ? ch.toUpperCase() : ch}
                </button>
              ))}
            </div>

            <div className="mob-syskbd-row mob-syskbd-row-inset">
              {rows[1].map((ch) => (
                <button
                  key={ch}
                  type="button"
                  className={`mob-syskey ${activeKeyFlash === ch ? "is-pressed" : ""}`}
                  onClick={() => pressKey(ch)}
                >
                  {shiftOn && !symbolsMode ? ch.toUpperCase() : ch}
                </button>
              ))}
            </div>

            <div className="mob-syskbd-row">
              <button
                type="button"
                className={`mob-syskey mob-syskey-fn mob-syskey-shift ${shiftOn && !symbolsMode ? "is-shift-on" : ""}`}
                aria-label="Shift"
                onClick={() => {
                  if (symbolsMode) {
                    setSymbolsMode(false);
                  } else {
                    setShiftOn((s) => !s);
                  }
                }}
              >
                {symbolsMode ? "#+=" : "⇧"}
              </button>
              {rows[2].map((ch) => (
                <button
                  key={ch}
                  type="button"
                  className={`mob-syskey ${activeKeyFlash === ch ? "is-pressed" : ""}`}
                  onClick={() => pressKey(ch)}
                >
                  {shiftOn && !symbolsMode ? ch.toUpperCase() : ch}
                </button>
              ))}
              <button
                type="button"
                className={`mob-syskey mob-syskey-fn mob-syskey-del ${activeKeyFlash === "backspace" ? "is-pressed" : ""}`}
                aria-label="Backspace"
                onClick={() => pressKey("BACK")}
              >
                {c.clearKey}
              </button>
            </div>

            <div className="mob-syskbd-row mob-syskbd-row-bottom">
              <button
                type="button"
                className="mob-syskey mob-syskey-fn mob-syskey-num"
                onClick={() => setSymbolsMode((v) => !v)}
              >
                {symbolsMode ? "ABC" : "123"}
              </button>
              <button
                type="button"
                className="mob-syskey mob-syskey-fn mob-syskey-globe"
                aria-label="Switch Keyboard"
                onClick={toggleImeLang}
              >
                <Globe size={11} />
              </button>
              <button
                type="button"
                className={`mob-syskey mob-syskey-space ${activeKeyFlash === " " ? "is-pressed" : ""}`}
                onClick={() => pressKey("SPACE")}
              >
                {c.spaceKey}
              </button>
              <button
                type="button"
                className={`mob-syskey mob-syskey-return ${activeKeyFlash === "enter" ? "is-pressed" : ""}`}
                onClick={() => pressKey("ENTER")}
              >
                {c.enterKey}
              </button>
            </div>
          </div>
        </div>
      </div>
    );
  }

  function renderFloatingOrb() {
    if (connectPhase === "connecting" || sheet !== null) return null;

    const effectiveTop = keyboardOpen ? Math.min(orbTopPct, 28) : orbTopPct;
    const isDragging = orbDragPos !== null;

    const anchorStyle: React.CSSProperties = isDragging
      ? { left: `${orbDragPos.leftPct}%`, top: `${orbDragPos.topPct}%`, transform: "translate(-50%, -50%)" }
      : {
          top: `${effectiveTop}%`,
          transform: "translateY(-50%)",
          ...(orbSide === "right" ? { right: 0 } : { left: 0 }),
        };

    return (
      <div
        className={`mob-uu-orb-anchor ${orbSide === "left" ? "is-left" : "is-right"} ${orbOpen ? "is-open" : ""} ${isDragging ? "is-dragging" : ""}`}
        style={anchorStyle}
        onPointerDown={(e) => e.stopPropagation()}
      >
        <AnimatePresence>
          {orbOpen && !isDragging && (
            <motion.div
              key="mob-uu-menu"
              className={`mob-uu-menu ${orbSide === "left" ? "open-right" : "open-left"}`}
              initial={{ opacity: 0, scale: 0.9, x: orbSide === "right" ? 8 : -8 }}
              animate={{ opacity: 1, scale: 1, x: 0 }}
              exit={{ opacity: 0, scale: 0.92, x: orbSide === "right" ? 6 : -6 }}
              transition={SPRING_PANEL}
            >
              <button
                type="button"
                className={`mob-uu-action ${keyboardOpen ? "is-active" : ""}`}
                onClick={toggleSoftKeyboard}
              >
                <Keyboard size={11.5} />
                <span>{c.keyboardBtn}</span>
              </button>
              <button
                type="button"
                className={`mob-uu-action ${touchMode === "trackpad" ? "is-active" : ""}`}
                onClick={() => {
                  setOrbOpen(false);
                  if (formFactor === "ipad-landscape" && ipadMagicKeyboard) {
                    setIpadMagicKeyboard(false);
                  }
                  setTouchMode((m) => (m === "direct" ? "trackpad" : "direct"));
                  setDragLock(false);
                }}
              >
                {touchMode === "direct" ? <Mouse size={11.5} /> : <Hand size={11.5} />}
                <span>{touchMode === "direct" ? c.orbTouchPointer : c.orbTouchDirect}</span>
              </button>
              <button
                type="button"
                className={`mob-uu-action ${privacyScreen ? "is-active" : ""}`}
                onClick={() => {
                  setOrbOpen(false);
                  setPrivacyScreen((v) => !v);
                }}
              >
                <EyeOff size={11.5} />
                <span>{c.orbPrivacy}</span>
              </button>
              <button
                type="button"
                className="mob-uu-action"
                onClick={() => {
                  setOrbOpen(false);
                  setKeyboardOpen(false);
                  setSheet("cc");
                }}
              >
                <SlidersHorizontal size={11.5} />
                <span>{c.orbControlCenter}</span>
              </button>
            </motion.div>
          )}
        </AnimatePresence>

        <button
          type="button"
          className={`mob-uu-orb ${orbSide === "left" ? "snapped-left" : "snapped-right"} ${orbOpen ? "is-open" : ""}`}
          aria-label={c.orbLabel}
          title={c.orbLabel}
          onPointerDown={onOrbPointerDown}
          onPointerMove={onOrbPointerMove}
          onPointerUp={onOrbPointerUp}
        >
          {orbOpen ? (
            <X size={12} />
          ) : (
            <span className="mob-uu-orb-core" aria-hidden="true">
              <span className="mob-uu-orb-ring" />
              <span className="mob-uu-orb-dot" />
            </span>
          )}
        </button>
      </div>
    );
  }

  function renderControlSheet(compactSheet?: boolean) {
    return (
      <AnimatePresence>
        {sheet && (
          <motion.div
            key="mob-sheet"
            className={`mob-sheet-backdrop ${compactSheet ? "is-compact" : ""}`}
            onClick={() => setSheet(null)}
            onPointerDown={(e) => e.stopPropagation()}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.18 }}
          >
            <motion.div
              className={`mob-sheet-panel ${compactSheet ? "is-compact" : ""}`}
              onClick={(e) => e.stopPropagation()}
              initial={{ y: 36, opacity: 0.7 }}
              animate={{ y: 0, opacity: 1 }}
              exit={{ y: 36, opacity: 0 }}
              transition={SPRING_PANEL}
            >
              <div className="mob-sheet-handle" />
              <div className="mob-sheet-head">
                <strong>
                  {sheet === "cc"
                    ? c.sheetCc
                    : sheet === "files"
                      ? c.sheetFiles
                      : c.sheetClipboard}
                </strong>
                <button type="button" onClick={() => setSheet(null)} aria-label="Close">
                  <X size={13} />
                </button>
              </div>

              {sheet === "cc" && (
                <div className="mob-sheet-body">
                  <div className="mob-sheet-row">
                    <span>{c.sheetChromaLabel}</span>
                    <button
                      type="button"
                      className={`mob-pill-toggle ${chroma444 ? "on" : ""}`}
                      onClick={() => setChroma444((v) => !v)}
                    >
                      {chroma444 ? c.sheetOn : "4:2:0"}
                    </button>
                  </div>
                  <div className="mob-sheet-row">
                    <span>{c.sheetPrivacyLabel}</span>
                    <button
                      type="button"
                      className={`mob-pill-toggle ${privacyScreen ? "on" : ""}`}
                      onClick={() => setPrivacyScreen((v) => !v)}
                    >
                      {privacyScreen ? c.sheetPrivacyOn : c.sheetOff}
                    </button>
                  </div>
                  <div className="mob-sheet-row">
                    <span>{c.sheetHudLabel}</span>
                    <button
                      type="button"
                      className={`mob-pill-toggle ${showHud ? "on" : ""}`}
                      onClick={() => setShowHud((v) => !v)}
                    >
                      {showHud ? c.sheetOn : c.sheetOff}
                    </button>
                  </div>
                </div>
              )}

              {sheet === "files" && (
                <div className="mob-sheet-body mono" style={{ fontSize: 11 }}>
                  <div>D:\workspace\train_hevc_eval.py · 18.4 KB</div>
                  <div>D:\workspace\benchmark_444.csv · 2.1 MB</div>
                </div>
              )}

              {sheet === "clipboard" && (
                <div className="mob-sheet-body mono" style={{ fontSize: 11 }}>
                  <div>cargo test --workspace --release</div>
                  <div>{c.sheetClipboardNote}</div>
                </div>
              )}
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    );
  }

  function renderConnectingOverlay() {
    return (
      <AnimatePresence>
        {connectPhase === "connecting" && (
          <motion.div
            key="mob-connecting"
            className="mob-connect-overlay"
            onPointerDown={(e) => e.stopPropagation()}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.2, ease: TWEEN_SMOOTH.ease }}
          >
            <img src={hostWallpaper} alt="" className="mob-connect-bg" draggable={false} />
            <div className="mob-connect-scrim" />
            <motion.div
              className="mob-connect-card"
              initial={{ opacity: 0, scale: 0.94, y: 8 }}
              animate={{ opacity: 1, scale: 1, y: 0 }}
              exit={{ opacity: 0, scale: 0.96, y: 4 }}
              transition={SPRING_PANEL}
            >
              <span className="mob-connect-spinner" />
              <strong>{c.connectingTitle}</strong>
              <span className="mono">{c.connectingSub}</span>
              <div className="mob-connect-rail">
                <div className="mob-connect-bar" />
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    );
  }

  return (
    <section id="mobile" className="section-subtle">
      <div className="site-container mobile-editorial-grid">
        <motion.div
          className="mobile-editorial-left"
          initial={{ opacity: 0, y: 14 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={REVEAL_VIEWPORT}
          transition={TWEEN_REVEAL}
        >
          <h2 className="section-heading">{c.heading}</h2>
          <p className="section-lead">{c.lead}</p>

          <div className="mobile-spec-notes">
            <div className="spec-note-row">
              <div className="spec-note-icon">
                <Hand size={15} />
              </div>
              <div className="spec-note-copy">
                <strong>{c.spec1Title}</strong>
                <span>{c.spec1Desc}</span>
              </div>
            </div>
            <div className="spec-note-row">
              <div className="spec-note-icon">
                <Keyboard size={15} />
              </div>
              <div className="spec-note-copy">
                <strong>{c.spec2Title}</strong>
                <span>{c.spec2Desc}</span>
              </div>
            </div>
            <div className="spec-note-row">
              <div className="spec-note-icon">
                <Tablet size={15} />
              </div>
              <div className="spec-note-copy">
                <strong>{c.spec3Title}</strong>
                <span>{c.spec3Desc}</span>
              </div>
            </div>
          </div>
        </motion.div>

        <motion.div
          className="mobile-hardware-stage"
          initial={{ opacity: 0, y: 16 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={REVEAL_VIEWPORT}
          transition={TWEEN_REVEAL}
        >
          <div className="mob-device-stage-box">
            <AnimatePresence mode="wait" initial={false}>
              {formFactor === "iphone-portrait" && (
                <motion.div
                  key="iphone-portrait"
                  className="hw-iphone-portrait"
                  initial={{ opacity: 0, scale: 0.965, y: 6 }}
                  animate={{ opacity: 1, scale: 1, y: 0 }}
                  exit={{ opacity: 0, scale: 0.975, y: -4 }}
                  transition={TWEEN_SMOOTH}
                >
                  <div className="hw-iphone-inner">
                    <div className={`hw-status-bar ${screen === "stream" ? "on-dark" : ""}`}>
                      <span>01:08</span>
                      <div className="hw-dynamic-island" aria-hidden="true" />
                      <span className="mono" style={{ fontSize: 10 }}>5G</span>
                    </div>

                    <AnimatePresence mode="wait" initial={false}>
                      {screen === "devices" ? (
                        <motion.div
                          key="mob-devices"
                          className="mob-devices-view"
                          initial={{ opacity: 0, x: -12 }}
                          animate={{ opacity: 1, x: 0 }}
                          exit={{ opacity: 0, x: -12 }}
                          transition={{ duration: 0.2, ease: TWEEN_SMOOTH.ease }}
                        >
                          <div className="mob-nav-header">
                            <strong>{c.myDesktops}</strong>
                            <span className="online-pill">{c.roomReady}</span>
                          </div>

                          <div className="mob-cards-stack">
                            {(
                              [
                                {
                                  id: "win_pc" as const,
                                  name: "Studio Workstation",
                                  meta: "Windows 11 · NVENC 4:4:4",
                                  badge: c.lanBadge,
                                  img: "/wallpapers/win-studio.jpg",
                                },
                                {
                                  id: "macm4" as const,
                                  name: "Mac Studio",
                                  meta: "macOS Sequoia · VideoToolbox",
                                  badge: c.campusBadge,
                                  img: "/wallpapers/mac-alpine.jpg",
                                },
                              ] as const
                            ).map((dev) => (
                              <button
                                key={dev.id}
                                type="button"
                                className="mob-device-card"
                                onClick={() => connectMobileHost(dev.id)}
                              >
                                <div className="mob-card-thumb">
                                  <img src={dev.img} alt="" draggable={false} />
                                  <span className="mob-card-rtt mono">{dev.badge}</span>
                                </div>
                                <div className="mob-card-foot">
                                  <div>
                                    <div className="mob-card-name">
                                      {dev.id === "macm4" ? <Laptop size={12} /> : <Monitor size={12} />}
                                      <span>{dev.name}</span>
                                    </div>
                                    <div className="mono mob-card-meta">{dev.meta}</div>
                                  </div>
                                  <span className="mob-connect-pill">{c.connectBtn}</span>
                                </div>
                              </button>
                            ))}
                          </div>
                        </motion.div>
                      ) : (
                        <motion.div
                          key="mob-stream"
                          ref={orbHostRef}
                          className={`mob-stream-view ${keyboardOpen ? "has-syskbd" : ""}`}
                          initial={{ opacity: 0, x: 12 }}
                          animate={{ opacity: 1, x: 0 }}
                          exit={{ opacity: 0, x: 12 }}
                          transition={{ duration: 0.2, ease: TWEEN_SMOOTH.ease }}
                        >
                          <div className="mob-glass-hud">
                            <button
                              type="button"
                              className="mob-hud-btn"
                              onClick={() => {
                                clearMobTimers();
                                setKeyboardOpen(false);
                                setOrbOpen(false);
                                setConnectPhase("idle");
                                setScreen("devices");
                              }}
                            >
                              <ChevronLeft size={13} />
                            </button>
                            <div className="mob-hud-meta">
                              <div className="mob-hud-title">
                                {hostId === "win_pc" ? "Studio Workstation" : "Mac Studio"}
                              </div>
                              <div className="mono mob-hud-sub">
                                P2P {activeRttStr}ms · {activeFps}fps · {chroma444 ? "4:4:4" : "4:2:0"}
                              </div>
                            </div>
                            <button type="button" className="mob-hud-btn" onClick={() => setSheet("files")}>
                              <FolderOpen size={12} />
                            </button>
                            <button type="button" className="mob-hud-btn" onClick={() => setSheet("clipboard")}>
                              <ClipboardList size={12} />
                            </button>
                            <button type="button" className="mob-hud-btn accent" onClick={() => setSheet("cc")}>
                              <SlidersHorizontal size={12} />
                            </button>
                          </div>

                          <div className="mob-stage-center">
                            <div
                              ref={screenRef}
                              className="mob-remote-viewport"
                              onPointerDown={onScreenPointerDown}
                              onPointerMove={onScreenPointerMove}
                              onPointerUp={onScreenPointerUp}
                            >
                              <RemoteDesktopCanvas
                                lang={lang}
                                hostId={hostId}
                                chroma444={chroma444}
                                privacyScreen={privacyScreen}
                                scalePct={125}
                                resolution="2560×1600"
                                fps={120}
                                startMenuOpen={startMenuOpen}
                                taskMgrOpen={taskMgrOpen}
                                onToggleStartMenu={() => {
                                  bumpActivity();
                                  setStartMenuOpen((s) => !s);
                                }}
                                onToggleTaskMgr={() => {
                                  bumpActivity();
                                  setTaskMgrOpen((t) => !t);
                                }}
                                onDismissStartMenu={() => setStartMenuOpen(false)}
                                onDisablePrivacy={() => setPrivacyScreen(false)}
                                cursorPct={cursorPct}
                                clickRipple={clickRipple}
                                typedCommand={typedText}
                                showHud={showHud}
                                hudTelemetry={telemetry}
                                entering={connectPhase === "entering"}
                                onUserActivity={bumpActivity}
                                compact
                              />

                              <AnimatePresence>
                                {connectedToastVisible && connectPhase !== "connecting" && (
                                  <motion.div
                                    key="mob-toast"
                                    className="mob-connected-toast mono"
                                    initial={{ opacity: 0, y: -6, x: "-50%", scale: 0.96 }}
                                    animate={{ opacity: 1, y: 0, x: "-50%", scale: 1 }}
                                    exit={{ opacity: 0, y: -4, x: "-50%", scale: 0.96 }}
                                    transition={TWEEN_SMOOTH}
                                  >
                                    <span className="status-dot-green" />
                                    <span>{c.connectedToast(activeRttStr)}</span>
                                  </motion.div>
                                )}
                              </AnimatePresence>
                            </div>

                            <div className="mob-canvas-hint mono">
                              {statusNote || (touchMode === "direct" ? c.touchTip : `${c.cursorLabel} (${pxX}, ${pxY})`)}
                            </div>
                          </div>

                          <AnimatePresence>
                            {touchMode === "trackpad" && !keyboardOpen && connectPhase !== "connecting" && (
                              <motion.div
                                key="mob-trackpad"
                                ref={padRef}
                                className="mob-glass-trackpad"
                                onPointerDown={onTrackpadDown}
                                onPointerMove={onTrackpadMove}
                                onPointerUp={onTrackpadUp}
                                initial={{ opacity: 0, y: 12 }}
                                animate={{ opacity: 1, y: 0 }}
                                exit={{ opacity: 0, y: 10 }}
                                transition={SPRING_PANEL}
                              >
                                <div className="mob-tp-head">
                                  <span className="mono">{c.cursorLabel} ({pxX}, {pxY})</span>
                                  <span>{c.trackpadTip}</span>
                                </div>
                                <div className="mob-mouse-btns" onPointerDown={(e) => e.stopPropagation()}>
                                  <button
                                    type="button"
                                    onClick={() => {
                                      bumpActivity();
                                      setClickRipple({ x: cursorPct.x, y: cursorPct.y, key: Date.now() });
                                      flashNote(c.leftClick);
                                    }}
                                  >
                                    {c.leftClick}
                                  </button>
                                  <button
                                    type="button"
                                    className={dragLock ? "active" : ""}
                                    onClick={() => setDragLock((d) => !d)}
                                  >
                                    {dragLock ? c.dragLocked : c.dragLock}
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => {
                                      bumpActivity();
                                      flashNote(c.rightClick);
                                    }}
                                  >
                                    {c.rightClick}
                                  </button>
                                </div>
                              </motion.div>
                            )}
                          </AnimatePresence>

                          <AnimatePresence>
                            {keyboardOpen && connectPhase !== "connecting" && (
                              <motion.div
                                key="mob-syskbd-portrait"
                                className="mob-syskbd-sheet-portrait"
                                initial={{ opacity: 0, y: 26 }}
                                animate={{ opacity: 1, y: 0 }}
                                exit={{ opacity: 0, y: 22 }}
                                transition={SPRING_PANEL}
                              >
                                {renderNativeSystemKeyboard("portrait")}
                              </motion.div>
                            )}
                          </AnimatePresence>

                          {!keyboardOpen && (
                            <div className="mob-bottom-dock-wrap">
                              {renderDockControls()}
                            </div>
                          )}

                          {renderFloatingOrb()}
                          {renderConnectingOverlay()}
                          {renderControlSheet(false)}
                        </motion.div>
                      )}
                    </AnimatePresence>

                    <div
                      className={`hw-home-bar ${screen === "stream" ? "on-dark" : ""} ${screen === "stream" && keyboardOpen ? "mob-home-on-syskbd" : ""}`}
                      aria-hidden="true"
                    />
                  </div>
                </motion.div>
              )}

              {formFactor === "iphone-landscape" && (
                <motion.div
                  key="iphone-landscape"
                  className="hw-iphone-landscape"
                  initial={{ opacity: 0, scale: 0.965, y: 6 }}
                  animate={{ opacity: 1, scale: 1, y: 0 }}
                  exit={{ opacity: 0, scale: 0.975, y: -4 }}
                  transition={TWEEN_SMOOTH}
                >
                  <div className="hw-iphone-land-inner">
                    <div className="hw-land-island" aria-hidden="true" />

                    <div
                      ref={(node) => {
                        screenRef.current = node;
                        orbHostRef.current = node;
                      }}
                      className="hw-land-canvas"
                      onPointerDown={onScreenPointerDown}
                      onPointerMove={onScreenPointerMove}
                      onPointerUp={onScreenPointerUp}
                    >
                      <RemoteDesktopCanvas
                        lang={lang}
                        hostId={hostId}
                        chroma444={chroma444}
                        privacyScreen={privacyScreen}
                        scalePct={125}
                        resolution="2560×1600"
                        fps={120}
                        startMenuOpen={startMenuOpen}
                        taskMgrOpen={taskMgrOpen}
                        onToggleStartMenu={() => {
                          bumpActivity();
                          setStartMenuOpen((s) => !s);
                        }}
                        onToggleTaskMgr={() => {
                          bumpActivity();
                          setTaskMgrOpen((t) => !t);
                        }}
                        onDismissStartMenu={() => setStartMenuOpen(false)}
                        onDisablePrivacy={() => setPrivacyScreen(false)}
                        cursorPct={cursorPct}
                        clickRipple={clickRipple}
                        typedCommand={typedText}
                        showHud={showHud}
                        hudTelemetry={telemetry}
                        entering={connectPhase === "entering"}
                        onUserActivity={bumpActivity}
                        compact
                      />

                      <div className="hw-float-bar-host" onPointerDown={(e) => e.stopPropagation()}>
                        <AnimatePresence mode="wait" initial={false}>
                          {landBarVisible ? (
                            <motion.div
                              key="land-bar-full"
                              className="hw-land-glass-bar"
                              initial={{ opacity: 0, y: -4, scale: 0.96 }}
                              animate={{ opacity: 1, y: 0, scale: 1 }}
                              exit={{ opacity: 0, y: -4, scale: 0.96 }}
                              transition={TWEEN_SMOOTH}
                            >
                              <span className="status-dot-green" />
                              <span className="mono hw-glass-meta">
                                {hostId === "win_pc" ? "Studio PC" : "Mac Studio"} · {activeFps}Hz · {chroma444 ? "4:4:4" : "4:2:0"}
                              </span>
                              <button
                                type="button"
                                className={`mob-bar-btn ${keyboardOpen ? "is-on" : ""}`}
                                onClick={toggleSoftKeyboard}
                              >
                                {keyboardOpen ? c.keyboardHide : c.keyboardBtn}
                              </button>
                              <button
                                type="button"
                                className={`mob-bar-btn ${touchMode === "trackpad" ? "is-on" : ""}`}
                                onClick={() => setTouchMode((m) => (m === "direct" ? "trackpad" : "direct"))}
                              >
                                {touchMode === "direct" ? c.modeDirect : c.modeTrackpad}
                              </button>
                              <button type="button" onClick={() => setChroma444((v) => !v)}>
                                {chroma444 ? c.landscapeSwitch420 : c.landscapeSwitch444}
                              </button>
                              <button
                                type="button"
                                className={`mob-bar-btn ${privacyScreen ? "is-on" : ""}`}
                                onClick={() => setPrivacyScreen((v) => !v)}
                              >
                                {privacyScreen ? c.landscapePrivacyOn : c.landscapePrivacyOff}
                              </button>
                              <button
                                type="button"
                                className="hw-collapse-btn"
                                title={c.hideBar}
                                aria-label={c.hideBar}
                                onClick={() => setLandBarVisible(false)}
                              >
                                <ChevronUp size={11} />
                              </button>
                            </motion.div>
                          ) : (
                            <motion.button
                              key="land-bar-mini"
                              type="button"
                              className="hw-bar-restore-pill"
                              title={c.showBar}
                              aria-label={c.showBar}
                              onClick={() => setLandBarVisible(true)}
                              initial={{ opacity: 0, scale: 0.9 }}
                              animate={{ opacity: 1, scale: 1 }}
                              exit={{ opacity: 0, scale: 0.9 }}
                              transition={TWEEN_SMOOTH}
                            >
                              <ChevronDown size={11} />
                            </motion.button>
                          )}
                        </AnimatePresence>
                      </div>

                      {statusNote && !keyboardOpen && connectPhase !== "connecting" && (
                        <div className="mob-stage-status-pill mono">{statusNote}</div>
                      )}

                      <AnimatePresence>
                        {keyboardOpen && (
                          <motion.div
                            key="land-kbd"
                            className="mob-land-kbd-overlay"
                            initial={{ opacity: 0, y: 20 }}
                            animate={{ opacity: 1, y: 0 }}
                            exit={{ opacity: 0, y: 18 }}
                            transition={SPRING_PANEL}
                          >
                            {renderNativeSystemKeyboard("landscape")}
                          </motion.div>
                        )}
                      </AnimatePresence>

                      {renderFloatingOrb()}
                      {renderConnectingOverlay()}
                      {renderControlSheet(true)}
                    </div>
                  </div>
                </motion.div>
              )}

              {formFactor === "ipad-landscape" && (
                <motion.div
                  key="ipad-landscape"
                  className="hw-ipad-landscape"
                  initial={{ opacity: 0, scale: 0.965, y: 6 }}
                  animate={{ opacity: 1, scale: 1, y: 0 }}
                  exit={{ opacity: 0, scale: 0.975, y: -4 }}
                  transition={TWEEN_SMOOTH}
                >
                  <div className="hw-ipad-inner">
                    <div
                      ref={(node) => {
                        screenRef.current = node;
                        orbHostRef.current = node;
                      }}
                      className={`hw-ipad-canvas ${ipadMagicKeyboard ? "mob-ipad-passthrough" : ""}`}
                      onPointerDown={onScreenPointerDown}
                      onPointerMove={onScreenPointerMove}
                      onPointerUp={onScreenPointerUp}
                      onPointerEnter={() => setIpadHovering(true)}
                      onPointerLeave={() => setIpadHovering(false)}
                      onContextMenu={(e) => {
                        if (ipadMagicKeyboard) {
                          e.preventDefault();
                          bumpActivity();
                          flashNote(c.ipadMagicRightClickNote);
                        }
                      }}
                      onWheel={() => {
                        if (ipadMagicKeyboard) {
                          bumpActivity();
                          flashNote(c.ipadMagicScrollNote);
                        }
                      }}
                    >
                      <RemoteDesktopCanvas
                        lang={lang}
                        hostId={hostId}
                        chroma444={chroma444}
                        privacyScreen={privacyScreen}
                        scalePct={125}
                        resolution="2560×1600"
                        fps={120}
                        startMenuOpen={startMenuOpen}
                        taskMgrOpen={taskMgrOpen}
                        onToggleStartMenu={() => {
                          bumpActivity();
                          setStartMenuOpen((s) => !s);
                        }}
                        onToggleTaskMgr={() => {
                          bumpActivity();
                          setTaskMgrOpen((t) => !t);
                        }}
                        onDismissStartMenu={() => setStartMenuOpen(false)}
                        onDisablePrivacy={() => setPrivacyScreen(false)}
                        cursorPct={cursorPct}
                        clickRipple={clickRipple}
                        typedCommand={typedText}
                        showHud={showHud}
                        hudTelemetry={telemetry}
                        entering={connectPhase === "entering"}
                        onUserActivity={bumpActivity}
                        interactive
                        compact
                      />

                      <div className="hw-float-bar-host" onPointerDown={(e) => e.stopPropagation()}>
                        <AnimatePresence mode="wait" initial={false}>
                          {landBarVisible ? (
                            <motion.div
                              key="ipad-bar-full"
                              className="hw-ipad-glass-bar"
                              initial={{ opacity: 0, y: -4, scale: 0.96 }}
                              animate={{ opacity: 1, y: 0, scale: 1 }}
                              exit={{ opacity: 0, y: -4, scale: 0.96 }}
                              transition={TWEEN_SMOOTH}
                            >
                              <span className="status-dot-green" />
                              <span className="mono hw-glass-meta">
                                iPadOS · {activeFps}Hz
                              </span>
                              <button
                                type="button"
                                className={`mob-bar-btn mob-magic-pill ${ipadMagicKeyboard ? "is-on" : ""}`}
                                aria-pressed={ipadMagicKeyboard}
                                onClick={() => toggleIpadMagicMode()}
                              >
                                <Keyboard size={10} />
                                <span>{c.ipadMagicPill}</span>
                              </button>
                              <button
                                type="button"
                                className={`mob-bar-btn ${keyboardOpen ? "is-on" : ""}`}
                                onClick={toggleSoftKeyboard}
                              >
                                {keyboardOpen ? c.keyboardHide : c.keyboardBtn}
                              </button>
                              <button
                                type="button"
                                className={`mob-bar-btn ${privacyScreen ? "is-on" : ""}`}
                                onClick={() => setPrivacyScreen((v) => !v)}
                              >
                                {privacyScreen ? c.restoreDisplay : c.landscapePrivacyOff}
                              </button>
                              <button
                                type="button"
                                className="hw-collapse-btn"
                                title={c.hideBar}
                                aria-label={c.hideBar}
                                onClick={() => setLandBarVisible(false)}
                              >
                                <ChevronUp size={11} />
                              </button>
                            </motion.div>
                          ) : (
                            <motion.button
                              key="ipad-bar-mini"
                              type="button"
                              className="hw-bar-restore-pill"
                              title={c.showBar}
                              aria-label={c.showBar}
                              onClick={() => setLandBarVisible(true)}
                              initial={{ opacity: 0, scale: 0.9 }}
                              animate={{ opacity: 1, scale: 1 }}
                              exit={{ opacity: 0, scale: 0.9 }}
                              transition={TWEEN_SMOOTH}
                            >
                              <ChevronDown size={11} />
                            </motion.button>
                          )}
                        </AnimatePresence>
                      </div>

                      <AnimatePresence>
                        {ipadMagicKeyboard && !keyboardOpen && connectPhase !== "connecting" && (
                          <motion.div
                            key="ipad-magic-status"
                            className="mob-ipad-magic-hint mono"
                            initial={{ opacity: 0, y: 6, x: "-50%" }}
                            animate={{ opacity: 1, y: 0, x: "-50%" }}
                            exit={{ opacity: 0, y: 6, x: "-50%" }}
                            transition={TWEEN_SMOOTH}
                          >
                            <span className="mob-magic-dot" />
                            <span>
                              {statusNote || (hostId === "win_pc" ? c.ipadMagicHintWin : c.ipadMagicHint)}
                            </span>
                          </motion.div>
                        )}
                      </AnimatePresence>

                      {!ipadMagicKeyboard && statusNote && !keyboardOpen && connectPhase !== "connecting" && (
                        <div className="mob-stage-status-pill mono">{statusNote}</div>
                      )}

                      <AnimatePresence>
                        {keyboardOpen && !ipadMagicKeyboard && (
                          <motion.div
                            key="ipad-kbd"
                            className="mob-land-kbd-overlay mob-ipad-kbd-overlay"
                            initial={{ opacity: 0, y: 24 }}
                            animate={{ opacity: 1, y: 0 }}
                            exit={{ opacity: 0, y: 20 }}
                            transition={SPRING_PANEL}
                          >
                            {renderNativeSystemKeyboard("ipad")}
                          </motion.div>
                        )}
                      </AnimatePresence>

                      {renderFloatingOrb()}
                      {renderConnectingOverlay()}
                      {renderControlSheet(true)}
                    </div>
                  </div>
                </motion.div>
              )}
            </AnimatePresence>
          </div>

          {/* Compact Apple Liquid Glass Gallery Dock below Fixed-Height Device Stage */}
          <div className="mob-stage-dock">
            <div className="mob-form-pill-row" role="tablist" aria-label="Device form factor">
              <button
                type="button"
                role="tab"
                aria-selected={formFactor === "iphone-portrait"}
                className={`hw-tab ${formFactor === "iphone-portrait" ? "active" : ""}`}
                onClick={() => {
                  setFormFactor("iphone-portrait");
                  setOrbOpen(false);
                }}
              >
                {formFactor === "iphone-portrait" && (
                  <motion.span layoutId="mob-form-pill" className="pill-bg-ink" transition={SPRING_PILL} />
                )}
                <span className="pill-btn-label">
                  <Smartphone size={12.5} />
                  <span>{c.formIphonePortrait}</span>
                </span>
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={formFactor === "iphone-landscape"}
                className={`hw-tab ${formFactor === "iphone-landscape" ? "active" : ""}`}
                onClick={() => {
                  setFormFactor("iphone-landscape");
                  setScreen("stream");
                  setSheet(null);
                  setOrbOpen(false);
                }}
              >
                {formFactor === "iphone-landscape" && (
                  <motion.span layoutId="mob-form-pill" className="pill-bg-ink" transition={SPRING_PILL} />
                )}
                <span className="pill-btn-label">
                  <Smartphone size={12.5} style={{ transform: "rotate(90deg)" }} />
                  <span>{c.formIphoneLandscape}</span>
                </span>
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={formFactor === "ipad-landscape"}
                className={`hw-tab ${formFactor === "ipad-landscape" ? "active" : ""}`}
                onClick={() => {
                  setFormFactor("ipad-landscape");
                  setScreen("stream");
                  setSheet(null);
                  setOrbOpen(false);
                  if (ipadMagicKeyboard) setKeyboardOpen(false);
                }}
              >
                {formFactor === "ipad-landscape" && (
                  <motion.span layoutId="mob-form-pill" className="pill-bg-ink" transition={SPRING_PILL} />
                )}
                <span className="pill-btn-label">
                  <Tablet size={12.5} />
                  <span>{c.formIpad}</span>
                </span>
              </button>
            </div>

            <div className="mob-quick-pills-row">
              <div className="sync-segs">
                <button
                  type="button"
                  className={`sync-seg ${hostId === "win_pc" ? "active" : ""}`}
                  onClick={() => {
                    if (screen === "stream" && hostId !== "win_pc") {
                      connectMobileHost("win_pc");
                    } else {
                      setHostId("win_pc");
                    }
                  }}
                >
                  {hostId === "win_pc" && (
                    <motion.span layoutId="mob-host-pill" className="pill-bg-subtle" transition={SPRING_PILL} />
                  )}
                  <span className="pill-btn-label">Studio PC</span>
                </button>
                <button
                  type="button"
                  className={`sync-seg ${hostId === "macm4" ? "active" : ""}`}
                  onClick={() => {
                    if (screen === "stream" && hostId !== "macm4") {
                      connectMobileHost("macm4");
                    } else {
                      setHostId("macm4");
                    }
                  }}
                >
                  {hostId === "macm4" && (
                    <motion.span layoutId="mob-host-pill" className="pill-bg-subtle" transition={SPRING_PILL} />
                  )}
                  <span className="pill-btn-label">MacBook Pro</span>
                </button>
              </div>

              <AnimatePresence mode="wait">
                {formFactor === "iphone-portrait" && (
                  <motion.div
                    key="mob-screen-segs"
                    className="sync-segs"
                    initial={{ opacity: 0, scale: 0.94 }}
                    animate={{ opacity: 1, scale: 1 }}
                    exit={{ opacity: 0, scale: 0.94 }}
                    transition={TWEEN_SMOOTH}
                  >
                    <button
                      type="button"
                      className={`sync-seg ${screen === "devices" ? "active" : ""}`}
                      onClick={() => {
                        clearMobTimers();
                        setSheet(null);
                        setOrbOpen(false);
                        setKeyboardOpen(false);
                        setConnectPhase("idle");
                        setScreen("devices");
                      }}
                    >
                      {screen === "devices" && (
                        <motion.span layoutId="mob-screen-pill" className="pill-bg-subtle" transition={SPRING_PILL} />
                      )}
                      <span className="pill-btn-label">{c.screenDevices}</span>
                    </button>
                    <button
                      type="button"
                      className={`sync-seg ${screen === "stream" ? "active" : ""}`}
                      onClick={() => {
                        if (screen !== "stream") {
                          connectMobileHost();
                        }
                      }}
                    >
                      {screen === "stream" && (
                        <motion.span layoutId="mob-screen-pill" className="pill-bg-subtle" transition={SPRING_PILL} />
                      )}
                      <span className="pill-btn-label">{c.screenStream}</span>
                    </button>
                  </motion.div>
                )}

                {formFactor === "ipad-landscape" && (
                  <motion.div
                    key="mob-ipad-mode-segs"
                    className="sync-segs"
                    initial={{ opacity: 0, scale: 0.94 }}
                    animate={{ opacity: 1, scale: 1 }}
                    exit={{ opacity: 0, scale: 0.94 }}
                    transition={TWEEN_SMOOTH}
                  >
                    <button
                      type="button"
                      className={`sync-seg ${ipadMagicKeyboard ? "active" : ""}`}
                      onClick={() => toggleIpadMagicMode(true)}
                    >
                      {ipadMagicKeyboard && (
                        <motion.span layoutId="mob-ipad-mode-pill" className="pill-bg-subtle" transition={SPRING_PILL} />
                      )}
                      <span className="pill-btn-label">{c.ipadMagicShort}</span>
                    </button>
                    <button
                      type="button"
                      className={`sync-seg ${!ipadMagicKeyboard ? "active" : ""}`}
                      onClick={() => toggleIpadMagicMode(false)}
                    >
                      {!ipadMagicKeyboard && (
                        <motion.span layoutId="mob-ipad-mode-pill" className="pill-bg-subtle" transition={SPRING_PILL} />
                      )}
                      <span className="pill-btn-label">{c.ipadTouchMode}</span>
                    </button>
                  </motion.div>
                )}
              </AnimatePresence>
            </div>
          </div>
        </motion.div>
      </div>
    </section>
  );
}
