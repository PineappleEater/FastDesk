import { useEffect, useRef, useState } from "react";
import {
  ChevronDown,
  ChevronLeft,
  ChevronUp,
  ClipboardList,
  FolderOpen,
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
  const [hostId, setHostId] = useState<DemoHostId>("win5090");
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
      setStatusNote(hostId === "win5090" ? "Win" : "Spotlight");
    } else if (kind === "taskmgr") {
      setTaskMgrOpen((v) => !v);
      setStatusNote(hostId === "win5090" ? c.taskMgr : c.activityMon);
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
  const activeRttStr = (telemetry?.rttMs ?? (hostId === "win5090" ? 1.2 : 3.8)).toFixed(1);
  const activeFps = telemetry?.fps ?? 120;
  const hostWallpaper = hostId === "win5090" ? "/wallpapers/win-studio.jpg" : "/wallpapers/mac-alpine.jpg";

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
            <span>{hostId === "win5090" ? c.taskMgr : c.activityMon}</span>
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
            {hostId === "win5090" ? "Win" : "⌘Space"}
          </button>
          <button type="button" onClick={() => triggerShortcut("copy")}>{c.copyBtn}</button>
          <button type="button" className={taskMgrOpen ? "active" : ""} onClick={() => triggerShortcut("taskmgr")}>
            {hostId === "win5090" ? c.taskMgr : c.activityMon}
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
    if (connectPhase !== "connecting") return null;
    return (
      <div className="mob-connect-overlay" onPointerDown={(e) => e.stopPropagation()}>
        <img src={hostWallpaper} alt="" className="mob-connect-bg" draggable={false} />
        <div className="mob-connect-scrim" />
        <div className="mob-connect-card">
          <span className="mob-connect-spinner" />
          <strong>{c.connectingTitle}</strong>
          <span className="mono">{c.connectingSub}</span>
          <div className="mob-connect-rail">
            <div className="mob-connect-bar" />
          </div>
        </div>
      </div>
    );
  }

  return (
    <section id="mobile" className="section-subtle">
      <div className="site-container mobile-editorial-grid">
        <div className="mobile-editorial-left">
          <h2 className="section-heading">{c.heading}</h2>
          <p className="section-lead">{c.lead}</p>

          <div className="mobile-form-switcher" role="tablist" aria-label="Device form factor">
            <button
              type="button"
              role="tab"
              aria-selected={formFactor === "iphone-portrait"}
              className={`hw-tab ${formFactor === "iphone-portrait" ? "active" : ""}`}
              onClick={() => setFormFactor("iphone-portrait")}
            >
              <Smartphone size={13} />
              <span>{c.formIphonePortrait}</span>
              <span className="mono hw-ratio">9:19.5</span>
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
              <Smartphone size={13} style={{ transform: "rotate(90deg)" }} />
              <span>{c.formIphoneLandscape}</span>
              <span className="mono hw-ratio">19.5:9</span>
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
              <Tablet size={13} />
              <span>{c.formIpad}</span>
              <span className="mono hw-ratio">4:3</span>
            </button>
          </div>

          <div className="mobile-sync-panel">
            <div className="sync-row">
              <span className="sync-label">{c.targetHost}</span>
              <div className="sync-segs">
                <button
                  type="button"
                  className={`sync-seg ${hostId === "win5090" ? "active" : ""}`}
                  onClick={() => {
                    if (screen === "stream" && hostId !== "win5090") {
                      connectMobileHost("win5090");
                    } else {
                      setHostId("win5090");
                    }
                  }}
                >
                  RTX-5090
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
                  MacBook Pro
                </button>
              </div>
            </div>

            {formFactor === "iphone-portrait" && (
              <div className="sync-row">
                <span className="sync-label">{c.currentScreen}</span>
                <div className="sync-segs">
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
                    {c.screenDevices}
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
                    {c.screenStream}
                  </button>
                </div>
              </div>
            )}

            <div className="sync-row">
              <span className="sync-label">{c.pointerMode}</span>
              <div className="sync-segs">
                <button
                  type="button"
                  className={`sync-seg ${touchMode === "direct" ? "active" : ""}`}
                  onClick={() => {
                    setTouchMode("direct");
                    setDragLock(false);
                  }}
                >
                  {c.modeDirect}
                </button>
                <button
                  type="button"
                  className={`sync-seg ${touchMode === "trackpad" ? "active" : ""}`}
                  onClick={() => setTouchMode("trackpad")}
                >
                  {c.modeTrackpad}
                </button>
              </div>
            </div>
          </div>

          <div className="mobile-spec-notes">
            <div className="spec-note-row">
              <strong>{c.spec1Title}</strong>
              <span>{c.spec1Desc}</span>
            </div>
            <div className="spec-note-row">
              <strong>{c.spec2Title}</strong>
              <span>{c.spec2Desc}</span>
            </div>
            <div className="spec-note-row">
              <strong>{c.spec3Title}</strong>
              <span>{c.spec3Desc}</span>
            </div>
          </div>
        </div>

        <div className="mobile-hardware-stage">
          {formFactor === "iphone-portrait" && (
            <div className="hw-iphone-portrait">
              <div className="hw-iphone-inner">
                <div className={`hw-status-bar ${screen === "stream" ? "on-dark" : ""}`}>
                  <span>01:08</span>
                  <div className="hw-dynamic-island" aria-hidden="true" />
                  <span className="mono" style={{ fontSize: 10 }}>5G</span>
                </div>

                {screen === "devices" ? (
                  <div className="mob-devices-view">
                    <div className="mob-nav-header">
                      <strong>{c.myDesktops}</strong>
                      <span className="online-pill">{c.roomReady}</span>
                    </div>

                    <div className="mob-cards-stack">
                      {(
                        [
                          {
                            id: "win5090" as const,
                            name: "RTX-5090 Workstation",
                            meta: "Windows 11 · NVENC 4:4:4",
                            badge: c.lanBadge,
                            img: "/wallpapers/win-studio.jpg",
                          },
                          {
                            id: "macm4" as const,
                            name: "MacBook Pro M4",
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
                  </div>
                ) : (
                  <div className="mob-stream-view">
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
                          {hostId === "win5090" ? "RTX-5090 Workstation" : "MacBook Pro M4"}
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

                        {connectedToastVisible && connectPhase !== "connecting" && (
                          <div className="mob-connected-toast mono">
                            <span className="status-dot-green" />
                            <span>{c.connectedToast(activeRttStr)}</span>
                          </div>
                        )}
                      </div>

                      <div className="mob-canvas-hint mono">
                        {statusNote || (touchMode === "direct" ? c.touchTip : `${c.cursorLabel} (${pxX}, ${pxY})`)}
                      </div>
                    </div>

                    {touchMode === "trackpad" && !keyboardOpen && connectPhase !== "connecting" && (
                      <div
                        ref={padRef}
                        className="mob-glass-trackpad"
                        onPointerDown={onTrackpadDown}
                        onPointerMove={onTrackpadMove}
                        onPointerUp={onTrackpadUp}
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
                      </div>
                    )}

                    {keyboardOpen && connectPhase !== "connecting" && renderGlassKeyboard(false)}

                    <div className="mob-bottom-dock-wrap">
                      {renderDockControls()}
                    </div>

                    {renderConnectingOverlay()}

                    {sheet && (
                      <div className="mob-sheet-backdrop" onClick={() => setSheet(null)}>
                        <div className="mob-sheet-panel" onClick={(e) => e.stopPropagation()}>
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
                        </div>
                      </div>
                    )}
                  </div>
                )}

                <div className={`hw-home-bar ${screen === "stream" ? "on-dark" : ""}`} aria-hidden="true" />
              </div>
            </div>
          )}

          {formFactor === "iphone-landscape" && (
            <div className="hw-iphone-landscape">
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
                    {landBarVisible ? (
                      <div className="hw-land-glass-bar">
                        <span className="status-dot-green" />
                        <span className="mono hw-glass-meta">
                          {hostId === "win5090" ? "RTX-5090" : "MacBook Pro"} · {activeFps}Hz · {chroma444 ? "4:4:4" : "4:2:0"}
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
                      </div>
                    ) : (
                      <button
                        type="button"
                        className="hw-bar-restore-pill"
                        title={c.showBar}
                        aria-label={c.showBar}
                        onClick={() => setLandBarVisible(true)}
                      >
                        <ChevronDown size={11} />
                      </button>
                    )}
                  </div>

                  {keyboardOpen && (
                    <div className="mob-land-kbd-overlay">
                      {renderGlassKeyboard(true)}
                    </div>
                  )}

                  {renderConnectingOverlay()}
                </div>
              </div>
            </div>
          )}

          {formFactor === "ipad-landscape" && (
            <div className="hw-ipad-landscape">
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
                    {landBarVisible ? (
                      <div className="hw-ipad-glass-bar">
                        <span className="status-dot-green" />
                        <span className="mono hw-glass-meta">
                          iPadOS · {hostId === "win5090" ? "RTX-5090" : "MacBook Pro"} · {activeFps}Hz · {activeRttStr}ms
                        </span>
                        <button type="button" onClick={() => setKeyboardOpen((k) => !k)}>
                          {keyboardOpen ? c.keyboardHide : c.keyboardBtn}
                        </button>
                        <button type="button" onClick={() => triggerShortcut("taskmgr")}>
                          {hostId === "win5090" ? c.taskMgr : c.activityMon}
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
                      </div>
                    ) : (
                      <button
                        type="button"
                        className="hw-bar-restore-pill"
                        title={c.showBar}
                        aria-label={c.showBar}
                        onClick={() => setLandBarVisible(true)}
                      >
                        <ChevronDown size={11} />
                      </button>
                    )}
                  </div>

                  {keyboardOpen && (
                    <div className="mob-land-kbd-overlay">
                      {renderGlassKeyboard(true)}
                    </div>
                  )}

                  {renderConnectingOverlay()}
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
