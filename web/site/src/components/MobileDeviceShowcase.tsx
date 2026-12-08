import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ChevronDown,
  ChevronLeft,
  ChevronUp,
  ClipboardList,
  FolderOpen,
  Hand,
  Keyboard,
  Laptop,
  Layers,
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

const KEY_ROWS = [
  ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
  ["a", "s", "d", "f", "g", "h", "j", "k", "l"],
  ["z", "x", "c", "v", "b", "n", "m"],
];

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
  const [typedText, setTypedText] = useState("");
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
  const timersRef = useRef<number[]>([]);
  const dragState = useRef<{ active: boolean; lx: number; ly: number }>({
    active: false,
    lx: 0,
    ly: 0,
  });

  function clearMobTimers() {
    timersRef.current.forEach((id) => window.clearTimeout(id));
    timersRef.current = [];
  }

  useEffect(() => {
    return () => clearMobTimers();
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

  function connectMobileHost(targetHost?: DemoHostId) {
    clearMobTimers();
    const resolved = targetHost ?? hostId;
    if (resolved !== hostId) {
      setHostId(resolved);
    }
    setStartMenuOpen(false);
    setTaskMgrOpen(false);
    setSheet(null);
    setKeyboardOpen(false);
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
    bumpActivity();
    if (touchMode === "direct") {
      const rect = screenRef.current.getBoundingClientRect();
      const nx = clamp(((e.clientX - rect.left) / rect.width) * 100, 3, 97);
      const ny = clamp(((e.clientY - rect.top) / rect.height) * 100, 5, 95);
      setCursorPct({ x: nx, y: ny });
      setClickRipple({ x: nx, y: ny, key: Date.now() });
      setStatusNote(`Tap (${Math.round((nx / 100) * 2560)}, ${Math.round((ny / 100) * 1600)})`);
    } else {
      dragState.current = { active: true, lx: e.clientX, ly: e.clientY };
    }
  }

  function onScreenPointerMove(e: React.PointerEvent<HTMLDivElement>) {
    if (touchMode !== "trackpad" || !dragState.current.active || !screenRef.current) return;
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

  function triggerShortcut(kind: "win" | "esc" | "copy" | "taskmgr") {
    bumpActivity();
    if (kind === "win") {
      setStartMenuOpen((v) => !v);
      setStatusNote(hostId === "win_pc" ? "Win" : "Spotlight");
    } else if (kind === "taskmgr") {
      setTaskMgrOpen((v) => !v);
      setStatusNote(hostId === "win_pc" ? c.taskMgr : c.activityMon);
    } else if (kind === "esc") {
      setStartMenuOpen(false);
      setTaskMgrOpen(false);
      setStatusNote("Esc");
    } else {
      setStatusNote(c.copyBtn);
    }
  }

  function pressKey(k: string) {
    bumpActivity();
    if (k === "BACK") {
      setTypedText((prev) => prev.slice(0, -1));
    } else if (k === "ENTER") {
      setStatusNote(typedText ? `Run: ${typedText}` : "Return");
      setTypedText("");
    } else if (k === "SPACE") {
      setTypedText((prev) => (prev.length < 28 ? `${prev} ` : prev));
    } else {
      setTypedText((prev) => (prev.length < 28 ? `${prev}${k}` : prev));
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
          onClick={() => {
            setKeyboardOpen((v) => !v);
            setSheet(null);
          }}
        >
          <Keyboard size={12} />
          <span>{keyboardOpen ? c.keyboardHide : c.keyboardBtn}</span>
        </button>

        <button
          type="button"
          className={`mob-dock-pill ${touchMode === "trackpad" ? "active" : ""}`}
          onClick={() => {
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
            className={`mob-dock-pill ${taskMgrOpen ? "active" : ""}`}
            onClick={() => triggerShortcut("taskmgr")}
          >
            <span>{hostId === "win_pc" ? c.taskMgr : c.activityMon}</span>
          </button>
        )}
      </div>
    );
  }

  function renderGlassKeyboard(showDismiss?: boolean) {
    return (
      <div className="mob-glass-keyboard" onPointerDown={(e) => e.stopPropagation()}>
        <div className="mob-kbd-shortcuts">
          <button type="button" onClick={() => triggerShortcut("esc")}>Esc</button>
          <button type="button" className={startMenuOpen ? "active" : ""} onClick={() => triggerShortcut("win")}>
            {hostId === "win_pc" ? "Win" : "⌘Space"}
          </button>
          <button type="button" onClick={() => triggerShortcut("copy")}>{c.copyBtn}</button>
          <button type="button" className={taskMgrOpen ? "active" : ""} onClick={() => triggerShortcut("taskmgr")}>
            {hostId === "win_pc" ? c.taskMgr : c.activityMon}
          </button>
        </div>

        <div className="mob-kbd-rows">
          {KEY_ROWS.map((row, idx) => (
            <div key={idx} className="mob-kbd-row">
              {row.map((ch) => (
                <button key={ch} type="button" className="mob-key" onClick={() => pressKey(ch)}>
                  {ch}
                </button>
              ))}
              {idx === 2 && (
                <button type="button" className="mob-key action" onClick={() => pressKey("BACK")}>
                  {c.clearKey}
                </button>
              )}
            </div>
          ))}
          <div className="mob-kbd-row bottom">
            <button type="button" className="mob-key space" onClick={() => pressKey("SPACE")}>
              {c.spaceKey}
            </button>
            <button type="button" className="mob-key return" onClick={() => pressKey("ENTER")}>
              {c.enterKey}
            </button>
            {showDismiss && (
              <button
                type="button"
                className="mob-key action"
                onClick={() => setKeyboardOpen(false)}
              >
                {c.keyboardHide}
              </button>
            )}
          </div>
        </div>
      </div>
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
                <Layers size={15} />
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
                          className="mob-stream-view"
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
                                      setStatusNote(c.leftClick);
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
                                      setStatusNote(c.rightClick);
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
                                key="mob-kbd-portrait"
                                initial={{ opacity: 0, y: 14 }}
                                animate={{ opacity: 1, y: 0 }}
                                exit={{ opacity: 0, y: 12 }}
                                transition={SPRING_PANEL}
                              >
                                {renderGlassKeyboard(false)}
                              </motion.div>
                            )}
                          </AnimatePresence>

                          <div className="mob-bottom-dock-wrap">
                            {renderDockControls()}
                          </div>

                          {renderConnectingOverlay()}

                          <AnimatePresence>
                            {sheet && (
                              <motion.div
                                key="mob-sheet"
                                className="mob-sheet-backdrop"
                                onClick={() => setSheet(null)}
                                initial={{ opacity: 0 }}
                                animate={{ opacity: 1 }}
                                exit={{ opacity: 0 }}
                                transition={{ duration: 0.18 }}
                              >
                                <motion.div
                                  className="mob-sheet-panel"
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
                        </motion.div>
                      )}
                    </AnimatePresence>

                    <div className={`hw-home-bar ${screen === "stream" ? "on-dark" : ""}`} aria-hidden="true" />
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
                      ref={screenRef}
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
                              <button type="button" onClick={() => setKeyboardOpen((k) => !k)}>
                                {keyboardOpen ? c.keyboardHide : c.keyboardBtn}
                              </button>
                              <button
                                type="button"
                                onClick={() => setTouchMode((m) => (m === "direct" ? "trackpad" : "direct"))}
                              >
                                {touchMode === "direct" ? c.modeDirect : c.modeTrackpad}
                              </button>
                              <button type="button" onClick={() => setChroma444((v) => !v)}>
                                {chroma444 ? c.landscapeSwitch420 : c.landscapeSwitch444}
                              </button>
                              <button type="button" onClick={() => setPrivacyScreen((v) => !v)}>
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

                      <AnimatePresence>
                        {keyboardOpen && (
                          <motion.div
                            key="land-kbd"
                            className="mob-land-kbd-overlay"
                            initial={{ opacity: 0, y: 12, scale: 0.97 }}
                            animate={{ opacity: 1, y: 0, scale: 1 }}
                            exit={{ opacity: 0, y: 10, scale: 0.97 }}
                            transition={SPRING_PANEL}
                          >
                            {renderGlassKeyboard(true)}
                          </motion.div>
                        )}
                      </AnimatePresence>

                      {renderConnectingOverlay()}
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
                      ref={screenRef}
                      className="hw-ipad-canvas"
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
                                iPadOS · {hostId === "win_pc" ? "Studio PC" : "Mac Studio"} · {activeFps}Hz · {activeRttStr}ms
                              </span>
                              <button type="button" onClick={() => setKeyboardOpen((k) => !k)}>
                                {keyboardOpen ? c.keyboardHide : c.keyboardBtn}
                              </button>
                              <button type="button" onClick={() => triggerShortcut("taskmgr")}>
                                {hostId === "win_pc" ? c.taskMgr : c.activityMon}
                              </button>
                              <button type="button" onClick={() => setPrivacyScreen((v) => !v)}>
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
                        {keyboardOpen && (
                          <motion.div
                            key="ipad-kbd"
                            className="mob-land-kbd-overlay"
                            initial={{ opacity: 0, y: 12, scale: 0.97 }}
                            animate={{ opacity: 1, y: 0, scale: 1 }}
                            exit={{ opacity: 0, y: 10, scale: 0.97 }}
                            transition={SPRING_PANEL}
                          >
                            {renderGlassKeyboard(true)}
                          </motion.div>
                        )}
                      </AnimatePresence>

                      {renderConnectingOverlay()}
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
                onClick={() => setFormFactor("iphone-portrait")}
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

              <AnimatePresence>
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
              </AnimatePresence>
            </div>
          </div>
        </motion.div>
      </div>
    </section>
  );
}
