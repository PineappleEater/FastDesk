import { DesktopWorld, APP_ORDER, APP_LABELS } from "./desktop-world.js";

// ============================================================================
// Utilities
// ============================================================================
function haptic(pattern) {
  try {
    if (navigator.vibrate) navigator.vibrate(pattern);
  } catch {}
}

function clamp(v, lo, hi) {
  return Math.max(lo, Math.min(hi, v));
}

function lerp(a, b, t) {
  return a + (b - a) * t;
}

// ============================================================================
// DOM References & World
// ============================================================================
const world = new DesktopWorld();

const el = {
  app: document.getElementById("app"),
  btnBack: document.getElementById("btnBack"),
  backLabel: document.getElementById("backLabel"),
  btnOpenAiWin: document.getElementById("btnOpenAiWin"),
  btnCamResetTop: document.getElementById("btnCamResetTop"),
  subBar: document.getElementById("subBar"),
  stageWrap: document.getElementById("stageWrap"),
  stageCanvas: document.getElementById("stageCanvas"),
  bottomDeck: document.getElementById("bottomDeck"),
  toast: document.getElementById("toastBanner"),
  winPickerHud: document.getElementById("winPickerHud"),
  wpItems: document.getElementById("wpItems"),
  landBtnWin: document.getElementById("landBtnWin"),
  landBtnKey: document.getElementById("landBtnKey"),
  landBtnPoint: document.getElementById("landBtnPoint"),
  landBtnPad: document.getElementById("landBtnPad"),
  aiLiveHud: document.getElementById("aiLiveHud"),
  aiStepTitle: document.getElementById("aiStepTitle"),
  aiStepSub: document.getElementById("aiStepSub"),
  aiProgressFill: document.getElementById("aiProgressFill"),
  btnAiStop: document.getElementById("btnAiStop"),
  aiPausedHud: document.getElementById("aiPausedHud"),
  btnAiResume: document.getElementById("btnAiResume"),
  btnAiCancel: document.getElementById("btnAiCancel"),
  safetyCard: document.getElementById("safetyCard"),
  safetyTitle: document.getElementById("safetyTitle"),
  safetyDesc: document.getElementById("safetyDesc"),
  btnSafetyAllow: document.getElementById("btnSafetyAllow"),
  btnSafetyTakeover: document.getElementById("btnSafetyTakeover"),
  btnSafetyCancel: document.getElementById("btnSafetyCancel"),
  minimapWrap: document.getElementById("minimapWrap"),
  minimapCanvas: document.getElementById("minimapCanvas"),
  minimapLabel: document.getElementById("minimapLabel"),
  loupeWrap: document.getElementById("loupeWrap"),
  loupeCanvas: document.getElementById("loupeCanvas"),
  loupeSnapTag: document.getElementById("loupeSnapTag"),
  selHandleStart: document.getElementById("selHandleStart"),
  selHandleEnd: document.getElementById("selHandleEnd"),
  selActionBar: document.getElementById("selActionBar"),
  btnSelCut: document.getElementById("btnSelCut"),
  btnSelCopy: document.getElementById("btnSelCopy"),
  btnSelAll: document.getElementById("btnSelAll"),
  btnSelAskAi: document.getElementById("btnSelAskAi"),
  aiWindow: document.getElementById("aiWindow"),
  btnCloseAiWin: document.getElementById("btnCloseAiWin"),
  aiWinPip: document.getElementById("aiWinPip"),
  aiPipCanvas: document.getElementById("aiPipCanvas"),
  aiPipAppLabel: document.getElementById("aiPipAppLabel"),
  aiQuoteBox: document.getElementById("aiQuoteBox"),
  aiQuoteSource: document.getElementById("aiQuoteSource"),
  aiQuoteText: document.getElementById("aiQuoteText"),
  btnClearAiQuote: document.getElementById("btnClearAiQuote"),
  aiChatScroll: document.getElementById("aiChatScroll"),
  aiQuickPrompts: document.getElementById("aiQuickPrompts"),
  aiWinInput: document.getElementById("aiWinInput"),
  btnAiWinVoice: document.getElementById("btnAiWinVoice"),
  btnAiWinSend: document.getElementById("btnAiWinSend"),
  inputDrawer: document.getElementById("inputDrawer"),
  remoteTextInput: document.getElementById("remoteTextInput"),
  btnDictate: document.getElementById("btnDictate"),
  btnSendText: document.getElementById("btnSendText"),
  btnCloseInput: document.getElementById("btnCloseInput"),
  sessionMenuModal: document.getElementById("sessionMenuModal"),
  btnCloseSessionMenu: document.getElementById("btnCloseSessionMenu"),
  smOrientation: document.getElementById("smOrientation"),
  smOrientationState: document.getElementById("smOrientationState"),
  smPrivacy: document.getElementById("smPrivacy"),
  smPrivacyState: document.getElementById("smPrivacyState"),
  smResetDemo: document.getElementById("smResetDemo"),
  smShowGuide: document.getElementById("smShowGuide"),
  smDisconnect: document.getElementById("smDisconnect"),
  helpModal: document.getElementById("helpModal"),
  helpTitle: document.getElementById("helpTitle"),
  helpBody: document.getElementById("helpBody"),
  btnHelp: document.getElementById("btnHelp"),
  btnCloseHelp: document.getElementById("btnCloseHelp"),
  btnHelpOk: document.getElementById("btnHelpOk"),
  btnFullscreen: document.getElementById("btnFullscreen"),
};

const stageCtx = el.stageCanvas.getContext("2d");
const miniCtx = el.minimapCanvas.getContext("2d");
const loupeCtx = el.loupeCanvas.getContext("2d");
const aiPipCtx = el.aiPipCanvas.getContext("2d");

// ============================================================================
// Application State (Dedicated Prototype C)
// ============================================================================
const state = {
  readOnly: false,
  dragLock: false,
  cDrawer: "quasipad", // null | "windows" | "quasipad"
  savedDrawerBeforeInput: "quasipad",
  cPointMode: false,
  prevMultiProfile: "super", // Returned to when exiting Single-Window via top-left Back
  qpTouchHeight: 126, // User-draggable height (74..210px)
  isLandscape: false,
  landPadCollapsed: false,
  keyboardActive: false,
  aiWinOpen: false,
  aiQuote: null, // { text, source, app }
  aiChatHistory: [
    {
      role: "assistant",
      text: "你好！我是连在你 Studio PC 上的控机 AI 副驾。你可以直接在这里和我讨论代码、模型或消息，也可以随时让我接管鼠标去电脑上执行。",
      actions: [
        { label: "▶ 去修第 42 行报错并跑单测", cmd: "fix_code" },
        { label: "🏛️ 去 Rhino 导 4K 渲染图", cmd: "export_rhino" },
      ],
    },
  ],
  draggingSelHandle: null, // null | "start" | "end"
  lastPadTapTs: 0,
  lastLeftClickTs: 0,
  lastStageTapTs: 0,
  lastStageTapPos: null,

  // Camera state (in remote desktop coordinates)
  camZoom: 1.0,
  camX: 360,
  camY: 420,
  targetZoom: 1.0,
  targetX: 360,
  targetY: 420,
  savedCamBeforeInput: null,

  // Single-window smooth horizontal carousel swipe state
  carousel: {
    active: false,
    offsetPx: 0, // current rendered px offset
    targetPx: 0, // spring target px offset
    neighborApp: null,
    direction: 0, // +1 next (dragging left), -1 prev (dragging right)
    pendingCommitApp: null,
  },

  // Sticky modifiers (off | latched | locked)
  mods: { ctrl: "off", alt: "off", shift: "off" },
  lastModTap: {},

  // AI Agent Runner state
  ai: {
    running: false,
    paused: false,
    waitingSafety: false,
    steps: [],
    stepIndex: 0,
    timerId: null,
    safetyResolver: null,
    goalName: "",
  },

  // Voice capture
  recognition: null,
  listening: false,
  listenText: "",
  toastTimer: null,
};

// ============================================================================
// Toast & Guide
// ============================================================================
function showToast(msg, duration = 1850) {
  el.toast.textContent = msg;
  el.toast.classList.add("show");
  clearTimeout(state.toastTimer);
  state.toastTimer = setTimeout(() => el.toast.classList.remove("show"), duration);
}

function openHelp() {
  el.helpTitle.textContent = "FastDesk C 版 · 交互与手势说明";
  el.helpBody.innerHTML = `
    <ul>
      <li><strong>双击选字 + 拖动改选区</strong>：在<strong>微操垫上双击</strong>（或双击左键）即可选中光标处文字，屏幕两端弹出可拖动手柄微调选区，并悬浮<strong>剪切 / 复制 / 全选 / 问 AI</strong>。</li>
      <li><strong>独立 AI 对话窗</strong>：点顶栏 <strong>✨ AI</strong>（全屏按钮左侧）或选字后点<strong>问 AI</strong>，进入单独与控机 AI 沟通的窗口，聊完一键切回画面看 AI 实操。</li>
      <li><strong>双指快切单窗（类 Win11 触控板）</strong>：多窗下双指拖微操区高亮选窗，松手切单窗；单窗下双指左右滑切其他单窗、上下拖滚轮滚动。</li>
      <li><strong>微操垫拉高 & 打字清屏</strong>：拖动微操垫顶部横条可调高度（上方大字屏无黑边自适应）；调出键盘自动隐藏微操垫并温和聚焦打字区。</li>
    </ul>
  `;
  el.helpModal.classList.remove("hidden");
}

// ============================================================================
// Camera & Dynamic Super-Screen Viewport Helpers
// ============================================================================
function getStageSize() {
  return {
    w: el.stageWrap.clientWidth || 360,
    h: el.stageWrap.clientHeight || 420,
  };
}

function getBaseFit() {
  const { w: vw, h: vh } = getStageSize();
  const scale = Math.min(vw / world.width, vh / world.height);
  return { vw, vh, baseScale: scale };
}

function clampCamera(x, y, zoom) {
  const z = clamp(zoom, 1.0, 4.0);
  if (z <= 1.01) {
    return { x: world.width / 2, y: world.height / 2, z: 1.0 };
  }
  const { vw, vh, baseScale } = getBaseFit();
  const visibleW = vw / (baseScale * z);
  const visibleH = vh / (baseScale * z);
  const halfW = Math.min(world.width / 2, visibleW / 2);
  const halfH = Math.min(world.height / 2, visibleH / 2);
  return {
    x: clamp(x, halfW, world.width - halfW),
    y: clamp(y, halfH, world.height - halfH),
    z,
  };
}

function setTargetCamera(x, y, zoom) {
  const c = clampCamera(x, y, zoom);
  state.targetX = c.x;
  state.targetY = c.y;
  state.targetZoom = c.z;
}

function resetCamera(instant = false) {
  state.targetX = world.width / 2;
  state.targetY = world.height / 2;
  state.targetZoom = 1.0;
  if (instant) {
    state.camX = state.targetX;
    state.camY = state.targetY;
    state.camZoom = state.targetZoom;
  }
}

function focusOnRect(rect, desiredZoom = null, yBias = 0) {
  const cx = rect.x + rect.w * 0.5;
  const cy = rect.y + rect.h * 0.5 + yBias;
  const z = desiredZoom ?? (world.displayProfile === "native" ? 2.15 : 1.35);
  setTargetCamera(cx, cy, z);
}

function stageToRemote(sx, sy) {
  const { vw, vh, baseScale } = getBaseFit();
  const totalScale = baseScale * state.camZoom;
  const rx = state.camX + (sx - vw * 0.5) / totalScale;
  const ry = state.camY + (sy - vh * 0.5) / totalScale;
  return { x: clamp(rx, 0, world.width), y: clamp(ry, 0, world.height) };
}

function remoteToStage(rx, ry) {
  const { vw, vh, baseScale } = getBaseFit();
  const totalScale = baseScale * state.camZoom;
  const shiftX = state.carousel.active ? state.carousel.offsetPx : 0;
  return {
    x: vw * 0.5 + (rx - state.camX) * totalScale + shiftX,
    y: vh * 0.5 + (ry - state.camY) * totalScale,
  };
}

function syncStageAndSuperScreen(resetIfChanged = false) {
  const { w, h } = getStageSize();
  const dpr = Math.min(window.devicePixelRatio || 1, 3);
  if (el.stageCanvas.width !== Math.round(w * dpr) || el.stageCanvas.height !== Math.round(h * dpr)) {
    el.stageCanvas.width = Math.round(w * dpr);
    el.stageCanvas.height = Math.round(h * dpr);
    stageCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  const changed = world.syncViewportAspect(w, h);
  if (changed) {
    if (resetIfChanged || state.targetZoom <= 1.05) {
      resetCamera(true);
    } else {
      const c = clampCamera(state.targetX, state.targetY, state.targetZoom);
      state.targetX = c.x;
      state.targetY = c.y;
      state.targetZoom = c.z;
    }
  }
}

function detectOrientation() {
  const land = window.innerWidth > window.innerHeight * 1.08;
  if (land !== state.isLandscape) {
    state.isLandscape = land;
    el.app.dataset.orientation = land ? "landscape" : "portrait";
    if (land) {
      // In landscape, ensure right-side Micro-Pad is ready if not explicitly collapsed
      if (!state.cDrawer) state.cDrawer = "quasipad";
      el.app.classList.toggle("land-pad-collapsed", state.landPadCollapsed);
      renderBottomDeck();
      showToast("已切换横屏双拇指工作台（左画布 · 右微操栏）");
    } else {
      el.app.classList.remove("land-pad-collapsed");
      renderBottomDeck();
    }
    syncLandscapeButtons();
    requestAnimationFrame(() => syncStageAndSuperScreen(true));
  }
}

function syncLandscapeButtons() {
  el.landBtnPoint?.classList.toggle("active", state.cPointMode);
  el.landBtnPad?.classList.toggle("active", !state.landPadCollapsed);
}

// ============================================================================
// Top-Bar Smart Hierarchical Back & Display Profile Switching
// ============================================================================
function syncTopNavigation() {
  const isZoomed = state.camZoom > 1.07 || state.targetZoom > 1.07;
  el.btnCamResetTop.classList.toggle("zoomed", isZoomed);
  el.btnOpenAiWin.classList.toggle("busy", state.ai.running || Boolean(state.aiQuote));

  if (state.aiWinOpen) {
    el.backLabel.textContent = "返回画面";
    el.btnBack.classList.add("highlight");
  } else if (state.keyboardActive) {
    el.backLabel.textContent = "收起键盘";
    el.btnBack.classList.add("highlight");
  } else if (world.displayProfile === "window") {
    el.backLabel.textContent = "返回多窗";
    el.btnBack.classList.add("highlight");
  } else if (isZoomed) {
    el.backLabel.textContent = "退回全景";
    el.btnBack.classList.add("highlight");
  } else {
    el.backLabel.textContent = "菜单";
    el.btnBack.classList.remove("highlight");
  }
}

function setDisplayProfile(profile, silent = false) {
  if (profile === "window" && world.displayProfile !== "window") {
    state.prevMultiProfile = world.displayProfile;
  }
  const { w, h } = getStageSize();
  world.setDisplayProfile(profile, w, h);
  resetCamera(true);
  renderSubBar();
  syncTopNavigation();
  if (!silent) {
    const labels = {
      native: "原屏模式（16:9 完整桌面）",
      super: "手机大字屏（实时自适应剩余画布，零黑边）",
      window: `单窗模式：${APP_LABELS[world.activeApp]}（双指左右切窗 / 上下滚轮）`,
    };
    haptic(12);
    showToast(labels[profile]);
  }
}

function handleSmartBack() {
  haptic(12);
  if (state.aiWinOpen) {
    closeAiWindow();
    return;
  }
  if (state.keyboardActive) {
    closeInputDrawer();
    return;
  }
  if (world.displayProfile === "window") {
    setDisplayProfile(state.prevMultiProfile || "super");
    return;
  }
  if (state.camZoom > 1.07 || state.targetZoom > 1.07) {
    resetCamera();
    showToast("镜头已切回全屏");
    return;
  }
  // At root level -> open Previous-Level / Session Menu Sheet
  el.smOrientationState.textContent = state.isLandscape ? "当前横屏 · 点此切竖屏" : "当前竖屏 · 点此切横屏";
  el.smPrivacyState.textContent = world.privacyShield ? "已开启" : "已关闭";
  el.sessionMenuModal.classList.remove("hidden");
}

// ============================================================================
// Sub-Bar & Bottom Control Deck Rendering
// ============================================================================
function renderSubBar() {
  const singleHint =
    world.displayProfile === "window"
      ? `<span class="pill-toggle active" id="btnWinLabel">单窗 · ${APP_LABELS[world.activeApp]}</span>`
      : "";
  el.subBar.innerHTML = `
    <div class="seg-group">
      <button class="seg-btn warn ${world.displayProfile === "native" ? "active" : ""}" data-disp="native">原屏</button>
      <button class="seg-btn ${world.displayProfile === "super" ? "active" : ""}" data-disp="super">大字屏</button>
      <button class="seg-btn ${world.displayProfile === "window" ? "active" : ""}" data-disp="window">单窗</button>
    </div>
    ${singleHint}
    <button class="pill-toggle ${state.cPointMode ? "active" : ""}" id="btnPointSpeak">📍 指哪说哪</button>
    <button class="pill-toggle ${state.readOnly ? "readonly-on" : ""}" id="btnReadOnly">${state.readOnly ? "🔒 仅观看" : "👁 防误触"}</button>
  `;
  el.subBar.querySelectorAll("[data-disp]").forEach((b) =>
    b.addEventListener("click", () => setDisplayProfile(b.dataset.disp))
  );
  document.getElementById("btnWinLabel")?.addEventListener("click", () => {
    // Tap single-window pill cycles to next app cleanly
    const nextIdx = (APP_ORDER.indexOf(world.activeApp) + 1) % APP_ORDER.length;
    world.activeApp = APP_ORDER[nextIdx];
    haptic(10);
    renderSubBar();
    renderBottomDeck();
    showToast(`已切到单窗：${APP_LABELS[world.activeApp]}`);
  });
  document.getElementById("btnPointSpeak")?.addEventListener("click", togglePointSpeak);
  document.getElementById("btnReadOnly")?.addEventListener("click", () => {
    state.readOnly = !state.readOnly;
    haptic(12);
    renderSubBar();
    showToast(state.readOnly ? "防误触只读：可双指缩放看画面，不会误点电脑" : "已恢复操控");
  });
}

function togglePointSpeak() {
  state.cPointMode = !state.cPointMode;
  if (!state.cPointMode) world.pointAnchor = null;
  haptic(12);
  renderSubBar();
  renderBottomDeck();
  syncLandscapeButtons();
  if (state.cPointMode) showToast("轻点画面标记区域，再按住底部语音让 AI 处理");
}

function renderBottomDeck() {
  document.documentElement.style.setProperty("--qp-touch-h", `${state.qpTouchHeight}px`);

  const anchorBanner = world.pointAnchor
    ? `
      <div class="c-point-banner">
        <span>📍 已标记「${world.pointAnchor.label}」· 动嘴直接处理</span>
        <button class="chip-btn primary" id="btnRunAnchorSmart">执行</button>
      </div>`
    : "";

  const windowStrip =
    state.cDrawer === "windows"
      ? `
      <div class="c-window-strip">
        <button class="c-win-card ${world.activeApp === "vscode" ? "active" : ""}" data-cwin="vscode">💻 Code</button>
        <button class="c-win-card ${world.activeApp === "rhino" ? "active" : ""}" data-cwin="rhino">🏛️ Rhino</button>
        <button class="c-win-card ${world.activeApp === "chat" ? "active" : ""}" data-cwin="chat">💬 微信</button>
      </div>`
      : "";

  const padHint =
    world.displayProfile === "window"
      ? "单指移光标 · 双击选字 · 双指左右切窗 / 上下滚轮"
      : "单指移光标 · 双击选字 · 双指拖动高亮切单窗";

  // Exact Junxiao Micro-Pad layout:
  //   Top: Draggable Height Resize Handle
  //   Col 1 Row 1: Main Precision Touch Area
  //   Col 1 Row 2: Golden-Ratio Left (61.8%) / Right (38.2%) Click Strip (ABOVE H-scroll, LEFT of V-scroll!)
  //   Col 1 Row 3: Bottom Horizontal Scroll Rail
  //   Col 2 Rows 1-2: Right Vertical Scroll Rail
  //   Col 2 Row 3: Corner Drag-Lock
  const quasipad =
    state.cDrawer === "quasipad" || state.isLandscape
      ? `
      <div class="c-quasipad-shell">
        <div class="c-qp-resize-handle" id="cQpResizeHandle" title="上下拖动调节微操垫高度">
          <div class="c-qp-handle-bar"></div>
        </div>
        <div class="c-qp-grid">
          <div class="c-qp-touch" id="cQuasiPad">
            <div class="c-qp-glow" id="cQpGlow"></div>
            <div class="c-qp-gesture-badge hidden" id="cQpGestureBadge">双指手势</div>
            <div class="c-qp-hint">${padHint}</div>
          </div>

          <div class="c-qp-clicks">
            <button class="c-qp-btn left-key ${state.dragLock ? "holding" : ""}" id="cQpLeftBtn">
              <span>左键</span><span class="sub-tag">61.8%</span>
            </button>
            <button class="c-qp-btn right-key" id="cQpRightBtn">
              <span>右键</span><span class="sub-tag">38.2%</span>
            </button>
          </div>

          <div class="c-qp-vrail" id="cQpVRail" aria-label="上下滑动区">
            <span class="c-qp-rail-arrow">▲</span>
            <div class="c-qp-vthumb" id="cQpVThumb"></div>
            <span class="c-qp-rail-arrow">▼</span>
          </div>

          <div class="c-qp-hrail" id="cQpHRail" aria-label="左右滑动区">
            <span class="c-qp-rail-arrow">◀</span>
            <div class="c-qp-hthumb" id="cQpHThumb"></div>
            <span class="c-qp-rail-arrow">▶</span>
          </div>

          <button class="c-qp-corner ${state.dragLock ? "active" : ""}" id="cQpDragLock" title="拖拽锁定">${state.dragLock ? "锁" : "拖"}</button>
        </div>
      </div>`
      : "";

  const smartChips = getContextualChips();

  el.bottomDeck.innerHTML = `
    ${anchorBanner}
    ${windowStrip}
    ${quasipad}
    <div>
      <div class="voice-chips" id="voiceChipsRow">${smartChips}</div>
      <div class="c-capsule">
        <button class="c-wing-btn ${state.cDrawer === "windows" ? "active" : ""}" id="btnCWins">
          <span class="ico">🗂️</span><span>窗口</span>
        </button>
        <button class="ptt-btn" id="btnPtt">
          <span class="ptt-wave"><i></i><i></i><i></i><i></i></span>
          <span id="pttLabel">${world.pointAnchor ? "按住说：处理标记处" : "按住说话 · 指挥或输字"}</span>
        </button>
        <button class="c-wing-btn ${state.cDrawer === "quasipad" ? "active" : ""}" id="btnCPad">
          <span class="ico">${state.isLandscape ? "⌨️" : "🖱️"}</span><span>${state.isLandscape ? "键盘" : "微操垫"}</span>
        </button>
      </div>
    </div>
  `;

  bindVoiceDeckEvents();
  document.getElementById("btnRunAnchorSmart")?.addEventListener("click", () => {
    runAnchoredVoiceIntent(world.pointAnchor);
  });
  document.getElementById("btnCWins")?.addEventListener("click", () => {
    state.cDrawer = state.cDrawer === "windows" ? (state.isLandscape ? "quasipad" : null) : "windows";
    haptic(10);
    renderBottomDeck();
    requestAnimationFrame(() => syncStageAndSuperScreen(false));
  });
  document.getElementById("btnCPad")?.addEventListener("click", () => {
    haptic(10);
    if (state.isLandscape) {
      openInputDrawer();
      return;
    }
    state.cDrawer = state.cDrawer === "quasipad" ? null : "quasipad";
    renderBottomDeck();
    requestAnimationFrame(() => syncStageAndSuperScreen(false));
  });
  el.bottomDeck.querySelectorAll("[data-cwin]").forEach((btn) => {
    btn.addEventListener("click", () => {
      world.activeApp = btn.dataset.cwin;
      haptic(12);
      state.cDrawer = state.isLandscape ? "quasipad" : null;
      renderSubBar();
      renderBottomDeck();
      requestAnimationFrame(() => syncStageAndSuperScreen(false));
      showToast(`已切到 ${APP_LABELS[world.activeApp]}`);
    });
  });

  if (state.cDrawer === "quasipad" || state.isLandscape) {
    bindPrecisionMicroPad();
  }
}

function getContextualChips() {
  if (world.pointAnchor) {
    return `
      <button class="voice-chip" data-anchor-cmd="do">✨ “帮我把这里处理好”</button>
      <button class="voice-chip" data-cmd="msg_mentor">💬 “把结果发给导师”</button>
      <button class="voice-chip" data-clear-anchor="1">✕ 取消标记</button>
    `;
  }
  if (world.activeApp === "rhino") {
    return `
      <button class="voice-chip" data-cmd="export_rhino">✨ 导出 Rhino 4K 渲染图</button>
      <button class="voice-chip" data-cmd="msg_mentor">💬 发图给导师</button>
      <button class="voice-chip" data-open-input="1">⌨️ 调出键盘打字</button>
    `;
  }
  if (world.activeApp === "chat") {
    return `
      <button class="voice-chip" data-open-input="1">⌨️ 键盘/语音打字（自动清屏）</button>
      <button class="voice-chip" data-cmd="msg_mentor">✨ AI 拟好回复发导师</button>
      <button class="voice-chip" data-cmd="export_rhino">🏛️ 去 Rhino 导图</button>
    `;
  }
  return `
    <button class="voice-chip" data-cmd="fix_code">✨ 修第42行报错并跑单测</button>
    <button class="voice-chip" data-open-input="1">⌨️ 键盘/语音打字</button>
    <button class="voice-chip" data-cmd="export_rhino">🏛️ 导出 Rhino 4K 图</button>
  `;
}

function updateVoiceChipsOnly() {
  const row = document.getElementById("voiceChipsRow");
  if (!row) return;
  row.innerHTML = getContextualChips();
  bindVoiceChipButtons(row);
}

function bindVoiceChipButtons(scopeEl) {
  scopeEl.querySelectorAll("[data-cmd]").forEach((btn) => {
    btn.addEventListener("click", () => {
      haptic(14);
      launchAgentScript(btn.dataset.cmd);
    });
  });
  scopeEl.querySelectorAll("[data-anchor-cmd]").forEach((btn) => {
    btn.addEventListener("click", () => {
      haptic(14);
      runAnchoredVoiceIntent(world.pointAnchor);
    });
  });
  scopeEl.querySelectorAll("[data-clear-anchor]").forEach((btn) => {
    btn.addEventListener("click", () => {
      world.pointAnchor = null;
      state.cPointMode = false;
      renderSubBar();
      renderBottomDeck();
    });
  });
  scopeEl.querySelectorAll("[data-open-input]").forEach((btn) => {
    btn.addEventListener("click", () => openInputDrawer());
  });
}

function bindVoiceDeckEvents() {
  bindVoiceChipButtons(el.bottomDeck);

  const ptt = document.getElementById("btnPtt");
  if (ptt) {
    let pressed = false;
    const startListen = (e) => {
      e.preventDefault();
      if (pressed) return;
      pressed = true;
      ptt.setPointerCapture?.(e.pointerId);
      ptt.classList.add("listening");
      const lbl = document.getElementById("pttLabel");
      if (lbl) lbl.textContent = "正在听... 松手执行";
      haptic(18);
      startVoiceCapture();
    };
    const endListen = () => {
      if (!pressed) return;
      pressed = false;
      ptt.classList.remove("listening");
      const lbl = document.getElementById("pttLabel");
      if (lbl) lbl.textContent = world.pointAnchor ? "按住说：处理标记处" : "按住说话 · 指挥或输字";
      haptic(12);
      stopVoiceCaptureAndRoute();
    };
    ptt.addEventListener("pointerdown", startListen);
    ptt.addEventListener("pointerup", endListen);
    ptt.addEventListener("pointercancel", endListen);
  }
}

// ============================================================================
// Precision Micro-Pad:
//   1. Top Draggable Resize Handle (live-reflows Super-Screen with zero black bars)
//   2. 1-Finger Adaptive C/D Gain Cursor + MagStick Magnetic Snap
//   3. 2-Finger Multi-Window Task-View Picker (glowing highlight -> release into Single-Window!)
//   4. 2-Finger Single-Window Axis-Locked Gestures:
//        - Horizontal drag = 1:1 smooth live carousel switch between single windows
//        - Vertical drag   = smooth mouse-wheel scroll
//   5. Golden-Ratio 61.8% Left / 38.2% Right Click Strip (above H-scroll, left of V-scroll)
//   6. Right-Edge V-Scroll Rail & Bottom-Edge H-Scroll Rail + Corner Drag-Lock
// ============================================================================
let lastSnapId = null;

function updateWinPickerHud(activeAppId) {
  if (!activeAppId) {
    el.winPickerHud.classList.add("hidden");
    return;
  }
  el.winPickerHud.classList.remove("hidden");
  el.wpItems.innerHTML = APP_ORDER.map(
    (id) => `<span class="wp-item ${id === activeAppId ? "active" : ""}">${APP_LABELS[id]}</span>`
  ).join("");
}

function bindPrecisionMicroPad() {
  // 1. Draggable Resize Handle
  const handle = document.getElementById("cQpResizeHandle");
  if (handle) {
    let startY = null;
    let startH = state.qpTouchHeight;
    handle.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      handle.setPointerCapture?.(e.pointerId);
      startY = e.clientY;
      startH = state.qpTouchHeight;
      handle.classList.add("dragging");
      haptic(8);
    });
    handle.addEventListener("pointermove", (e) => {
      if (startY === null) return;
      const dy = startY - e.clientY; // dragging UP increases height!
      const rawH = startH + dy;
      if (rawH < 52) {
        // Pulled all the way down -> gently preview collapse
        state.qpTouchHeight = 64;
      } else {
        state.qpTouchHeight = clamp(Math.round(rawH), 74, 210);
      }
      document.documentElement.style.setProperty("--qp-touch-h", `${state.qpTouchHeight}px`);
      syncStageAndSuperScreen(false);
    });
    const endResize = (e) => {
      if (startY === null) return;
      const dy = startY - e.clientY;
      const rawH = startH + dy;
      startY = null;
      handle.classList.remove("dragging");
      if (rawH < 52) {
        state.qpTouchHeight = 126;
        state.cDrawer = null;
        haptic(12);
        renderBottomDeck();
        requestAnimationFrame(() => syncStageAndSuperScreen(false));
        showToast("已收起微操垫（大字屏自动拉长铺满）");
      } else {
        haptic(8);
        syncStageAndSuperScreen(false);
      }
    };
    handle.addEventListener("pointerup", endResize);
    handle.addEventListener("pointercancel", endResize);
  }

  // 2. Main Precision Touch Pad (1-finger cursor + 2-finger Windows-11 style gestures!)
  const pad = document.getElementById("cQuasiPad");
  const glow = document.getElementById("cQpGlow");
  const badge = document.getElementById("cQpGestureBadge");
  if (pad) {
    const padPointers = new Map();
    let single = null;
    let twoFinger = null;

    const showGlowAt = (e) => {
      if (!glow) return;
      const r = pad.getBoundingClientRect();
      glow.style.left = `${e.clientX - r.left}px`;
      glow.style.top = `${e.clientY - r.top}px`;
      glow.classList.add("active");
    };

    const setBadge = (txt) => {
      if (!badge) return;
      if (!txt) {
        badge.classList.add("hidden");
      } else {
        badge.textContent = txt;
        badge.classList.remove("hidden");
      }
    };

    pad.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      pad.setPointerCapture?.(e.pointerId);
      padPointers.set(e.pointerId, { x: e.clientX, y: e.clientY, sx: e.clientX, sy: e.clientY });

      if (padPointers.size === 1) {
        single = {
          id: e.pointerId,
          sx: e.clientX,
          sy: e.clientY,
          lx: e.clientX,
          ly: e.clientY,
          lt: performance.now(),
          moved: false,
        };
        showGlowAt(e);
      } else if (padPointers.size === 2) {
        // Enter Two-Finger Mode immediately! Cancel single-finger tap
        single = null;
        glow?.classList.remove("active");
        pad.classList.add("two-finger");
        const pts = [...padPointers.values()];
        const midX = (pts[0].x + pts[1].x) * 0.5;
        const midY = (pts[0].y + pts[1].y) * 0.5;
        const startIdx = Math.max(0, APP_ORDER.indexOf(world.activeApp));

        twoFinger = {
          mode: world.displayProfile === "window" ? "single_pending" : "picker",
          startMidX: midX,
          startMidY: midY,
          lastMidX: midX,
          lastMidY: midY,
          lastTs: performance.now(),
          startIdx,
          selectedApp: world.activeApp,
          scrollAccum: 0,
        };

        if (twoFinger.mode === "picker") {
          // Multi-window mode -> Windows 11 style live Window Picker!
          resetCamera();
          world.pickerHighlightApp = twoFinger.selectedApp;
          updateWinPickerHud(twoFinger.selectedApp);
          setBadge("双指选窗 · 滑动切换 · 松手进单窗");
          haptic(12);
        } else {
          setBadge("双指：左右切单窗 / 上下滚轮");
          haptic(8);
        }
      }
    });

    pad.addEventListener("pointermove", (e) => {
      if (!padPointers.has(e.pointerId)) return;
      padPointers.set(e.pointerId, { ...padPointers.get(e.pointerId), x: e.clientX, y: e.clientY });

      // Two-Finger Gesture Processing
      if (padPointers.size >= 2 && twoFinger) {
        const pts = [...padPointers.values()];
        const midX = (pts[0].x + pts[1].x) * 0.5;
        const midY = (pts[0].y + pts[1].y) * 0.5;
        const totalDx = midX - twoFinger.startMidX;
        const totalDy = midY - twoFinger.startMidY;
        const stepDx = midX - twoFinger.lastMidX;
        const stepDy = midY - twoFinger.lastMidY;
        twoFinger.lastMidX = midX;
        twoFinger.lastMidY = midY;
        twoFinger.lastTs = performance.now();

        if (twoFinger.mode === "picker") {
          // Spatial + sequential window picker across [vscode, rhino, chat]
          let nextApp = twoFinger.selectedApp;
          if (world.displayProfile === "native" && Math.hypot(totalDx, totalDy) > 18) {
            // In 2D native desktop: left = VS Code, top-right = Rhino, bottom-right = Chat!
            if (totalDx < -22) {
              nextApp = "vscode";
            } else if (totalDx > 22) {
              nextApp = totalDy > 26 ? "chat" : "rhino";
            } else if (totalDy > 28) {
              nextApp = "chat";
            } else if (totalDy < -28) {
              nextApp = "rhino";
            }
          } else {
            // Smooth step-based cycling every 48px horizontally OR vertically
            const primaryDelta = Math.abs(totalDx) >= Math.abs(totalDy) ? totalDx : totalDy;
            const steps = Math.round(primaryDelta / 48);
            const idx = ((twoFinger.startIdx + steps) % APP_ORDER.length + APP_ORDER.length) % APP_ORDER.length;
            nextApp = APP_ORDER[idx];
          }

          if (nextApp !== twoFinger.selectedApp) {
            twoFinger.selectedApp = nextApp;
            world.pickerHighlightApp = nextApp;
            updateWinPickerHud(nextApp);
            haptic(12);
          }
          return;
        }

        // Single-Window Mode: Axis Lock after 10px
        if (twoFinger.mode === "single_pending") {
          if (Math.hypot(totalDx, totalDy) > 10) {
            if (Math.abs(totalDx) >= Math.abs(totalDy) * 1.1) {
              twoFinger.mode = "single_swipe";
              state.carousel.active = true;
              state.carousel.offsetPx = 0;
              state.carousel.targetPx = 0;
              setBadge("◀ 双指平滑切换单窗 ▶");
            } else {
              twoFinger.mode = "single_scroll";
              setBadge("▲ 双指鼠标滚轮滚动 ▼");
            }
          }
          return;
        }

        if (twoFinger.mode === "single_swipe") {
          const { w: vw } = getStageSize();
          // 1:1 amplified carousel tracking across stage width
          const mappedOffset = clamp(totalDx * 1.85, -vw * 0.92, vw * 0.92);
          state.carousel.offsetPx = mappedOffset;
          state.carousel.targetPx = mappedOffset;

          const curIdx = APP_ORDER.indexOf(world.activeApp);
          const dir = mappedOffset < 0 ? 1 : -1;
          const neighborIdx = (curIdx + dir + APP_ORDER.length) % APP_ORDER.length;
          state.carousel.direction = dir;
          state.carousel.neighborApp = APP_ORDER[neighborIdx];

          const crossed = Math.abs(mappedOffset) > vw * 0.24;
          const nextCommit = crossed ? state.carousel.neighborApp : null;
          if (nextCommit !== state.carousel.pendingCommitApp) {
            state.carousel.pendingCommitApp = nextCommit;
            if (nextCommit) haptic(10);
          }
          setBadge(
            nextCommit
              ? `松手切到：${APP_LABELS[nextCommit]}`
              : `滑动切换：${APP_LABELS[state.carousel.neighborApp]}`
          );
          return;
        }

        if (twoFinger.mode === "single_scroll") {
          twoFinger.scrollAccum += Math.abs(stepDy);
          if (twoFinger.scrollAccum >= 30) {
            twoFinger.scrollAccum = 0;
            haptic(6);
          }
          world.scrollVertical(stepDy * 1.25);
          return;
        }
        return;
      }

      // Single-Finger Adaptive Nonlinear Cursor Control
      if (!single || single.id !== e.pointerId) return;
      showGlowAt(e);
      const now = performance.now();
      const dt = Math.max(now - single.lt, 4);
      const dx = e.clientX - single.lx;
      const dy = e.clientY - single.ly;
      single.lx = e.clientX;
      single.ly = e.clientY;
      single.lt = now;

      if (Math.hypot(e.clientX - single.sx, e.clientY - single.sy) > 14) {
        single.moved = true;
      }
      // Small deadzone keeps cursor locked on target during rapid double-tap
      if (!single.moved && Math.hypot(e.clientX - single.sx, e.clientY - single.sy) < 5) {
        return;
      }

      const speed = Math.hypot(dx, dy) / dt;
      let gain = clamp(0.55 + Math.pow(speed, 1.25) * 1.9, 0.55, 2.8);
      if (world.displayProfile === "native") gain *= 1.45;

      const near = world.findNearestTarget(world.cursor.x, world.cursor.y, 26);
      if (near && speed < 0.45) {
        gain *= 0.55;
        world.snapTargetId = near.id;
        if (lastSnapId !== near.id) {
          lastSnapId = near.id;
          haptic(8);
        }
      } else if (!near) {
        world.snapTargetId = null;
        lastSnapId = null;
      }

      world.cursor.x = clamp(world.cursor.x + dx * gain, 0, world.width);
      world.cursor.y = clamp(world.cursor.y + dy * gain, 0, world.height);

      if (state.dragLock) {
        const hit = world.hitTest(world.cursor.x, world.cursor.y);
        if (hit?.id === "rhino_viewport") {
          world.orbitRhino(dx * 1.4, dy * 1.4);
        }
      }
    });

    const endPadPointer = (e) => {
      padPointers.delete(e.pointerId);

      // Finalize Two-Finger Gesture as soon as fingers lift
      if (twoFinger && padPointers.size < 2) {
        const tf = twoFinger;
        twoFinger = null;
        pad.classList.remove("two-finger");
        setBadge(null);

        if (tf.mode === "picker") {
          const chosen = tf.selectedApp;
          world.pickerHighlightApp = null;
          updateWinPickerHud(null);
          world.activeApp = chosen;
          haptic([10, 22, 14]);
          setDisplayProfile("window", true);
          renderBottomDeck();
          showToast(`已切入单窗：${APP_LABELS[chosen]}（左上角可返回多窗）`);
        } else if (tf.mode === "single_swipe") {
          const { w: vw } = getStageSize();
          if (state.carousel.pendingCommitApp) {
            // Animate completion slide into committed neighbor window!
            const targetApp = state.carousel.pendingCommitApp;
            const slideSign = state.carousel.direction > 0 ? -1 : 1;
            state.carousel.targetPx = slideSign * vw;
            haptic([10, 18]);
            setTimeout(() => {
              world.activeApp = targetApp;
              state.carousel.active = false;
              state.carousel.offsetPx = 0;
              state.carousel.targetPx = 0;
              state.carousel.neighborApp = null;
              state.carousel.pendingCommitApp = null;
              renderSubBar();
              renderBottomDeck();
              showToast(`单窗切换：${APP_LABELS[targetApp]}`);
            }, 160);
          } else {
            // Spring smoothly back to current window
            state.carousel.targetPx = 0;
            setTimeout(() => {
              if (!twoFinger) {
                state.carousel.active = false;
                state.carousel.neighborApp = null;
              }
            }, 180);
          }
        }
        return;
      }

      if (padPointers.size === 0) {
        glow?.classList.remove("active");
        if (single && single.id === e.pointerId) {
          const wasTap = !single.moved;
          single = null;
          if (wasTap) {
            const now = performance.now();
            if (now - state.lastPadTapTs <= 420) {
              // Double-tap on Micro-Pad -> Select text under cursor with draggable handles!
              state.lastPadTapTs = 0;
              triggerTextSelectionAt(world.cursor.x, world.cursor.y);
            } else {
              state.lastPadTapTs = now;
              haptic(14);
              clickCursorWithSnap();
            }
          }
        }
      }
    };

    pad.addEventListener("pointerup", endPadPointer);
    pad.addEventListener("pointercancel", endPadPointer);
  }

  // 3. Right-Edge Vertical Scroll Rail
  const vRail = document.getElementById("cQpVRail");
  const vThumb = document.getElementById("cQpVThumb");
  if (vRail) {
    let lastY = null;
    let accum = 0;
    let thumbOffset = 0;
    vRail.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      vRail.setPointerCapture?.(e.pointerId);
      lastY = e.clientY;
      accum = 0;
      vRail.classList.add("scrolling");
      haptic(8);
    });
    vRail.addEventListener("pointermove", (e) => {
      if (lastY === null) return;
      const dy = e.clientY - lastY;
      lastY = e.clientY;
      accum += Math.abs(dy);
      if (accum >= 28) {
        accum = 0;
        haptic(6);
      }
      thumbOffset = clamp(thumbOffset + dy * 0.55, -42, 42);
      if (vThumb) vThumb.style.transform = `translateY(${thumbOffset}px)`;
      world.scrollVertical(dy);
    });
    const endV = () => {
      lastY = null;
      vRail.classList.remove("scrolling");
      thumbOffset = 0;
      if (vThumb) vThumb.style.transform = "translateY(0px)";
    };
    vRail.addEventListener("pointerup", endV);
    vRail.addEventListener("pointercancel", endV);
  }

  // 4. Bottom-Edge Horizontal Scroll Rail
  const hRail = document.getElementById("cQpHRail");
  const hThumb = document.getElementById("cQpHThumb");
  if (hRail) {
    let lastX = null;
    let accum = 0;
    let thumbOffset = 0;
    hRail.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      hRail.setPointerCapture?.(e.pointerId);
      lastX = e.clientX;
      accum = 0;
      hRail.classList.add("scrolling");
      haptic(8);
    });
    hRail.addEventListener("pointermove", (e) => {
      if (lastX === null) return;
      const dx = e.clientX - lastX;
      lastX = e.clientX;
      accum += Math.abs(dx);
      if (accum >= 28) {
        accum = 0;
        haptic(6);
      }
      thumbOffset = clamp(thumbOffset + dx * 0.55, -72, 72);
      if (hThumb) hThumb.style.transform = `translateX(${thumbOffset}px)`;
      world.scrollHorizontal(dx);
    });
    const endH = () => {
      lastX = null;
      hRail.classList.remove("scrolling");
      thumbOffset = 0;
      if (hThumb) hThumb.style.transform = "translateX(0px)";
    };
    hRail.addEventListener("pointerup", endH);
    hRail.addEventListener("pointercancel", endH);
  }

  // 5. Corner Drag-Lock
  document.getElementById("cQpDragLock")?.addEventListener("click", () => {
    state.dragLock = !state.dragLock;
    haptic(12);
    renderBottomDeck();
    showToast(state.dragLock ? "拖拽锁定：滑动微操区可框选或旋转 3D" : "已释放拖拽锁");
  });

  // 6. Golden-Ratio Left (61.8%) & Right (38.2%) Click Buttons
  const leftBtn = document.getElementById("cQpLeftBtn");
  if (leftBtn) {
    let holdTimer = null;
    let heldLong = false;
    leftBtn.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      heldLong = false;
      leftBtn.classList.add("pressed");
      holdTimer = setTimeout(() => {
        heldLong = true;
        state.dragLock = !state.dragLock;
        haptic([12, 24, 12]);
        renderBottomDeck();
        showToast(state.dragLock ? "左键长按拖拽已锁定" : "已释放左键拖拽");
      }, 320);
    });
    const endLeft = () => {
      clearTimeout(holdTimer);
      leftBtn.classList.remove("pressed");
      if (!heldLong) {
        const now = performance.now();
        if (now - state.lastLeftClickTs <= 420) {
          state.lastLeftClickTs = 0;
          triggerTextSelectionAt(world.cursor.x, world.cursor.y);
        } else {
          state.lastLeftClickTs = now;
          haptic(14);
          clickCursorWithSnap();
        }
      }
    };
    leftBtn.addEventListener("pointerup", endLeft);
    leftBtn.addEventListener("pointercancel", () => {
      clearTimeout(holdTimer);
      leftBtn.classList.remove("pressed");
    });
  }

  const rightBtn = document.getElementById("cQpRightBtn");
  if (rightBtn) {
    rightBtn.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      rightBtn.classList.add("pressed");
    });
    rightBtn.addEventListener("pointerup", () => {
      rightBtn.classList.remove("pressed");
      haptic([10, 22, 10]);
      world.addRipple(world.cursor.x, world.cursor.y, "#f59e0b");
      showToast("右键点击已触发");
    });
    rightBtn.addEventListener("pointercancel", () => rightBtn.classList.remove("pressed"));
  }
}

function clickCursorWithSnap() {
  if (world.selection) {
    world.clearSelection();
    syncSelectionOverlay();
  }
  if (world.snapTargetId) {
    const st = world.getTarget(world.snapTargetId);
    if (st) {
      world.cursor.x = st.x + st.w * 0.5;
      world.cursor.y = st.y + st.h * 0.5;
    }
  }
  performClickAt(world.cursor.x, world.cursor.y);
}

// ============================================================================
// Text Selection, Draggable End Handles & Floating Context Menu
// ============================================================================
function triggerTextSelectionAt(rx, ry) {
  // Close keyboard if Tap 1 of a double-tap happened to focus chat_input
  if (state.keyboardActive) closeInputDrawer();
  world.render(performance.now());
  const metrics = world.selectWordAt(rx, ry);
  if (!metrics) {
    haptic(10);
    showToast("当前窗口暂无可选文字（试试 VS Code 代码或微信消息）");
    return;
  }
  haptic([10, 22, 10]);
  // Move cursor gently to end of selection and sync DOM handles
  world.cursor.x = metrics.endX;
  world.cursor.y = metrics.topY + metrics.h * 0.5;
  syncSelectionOverlay();
  showToast(`已选中：“${metrics.text.slice(0, 20)}${metrics.text.length > 20 ? "…" : ""}” · 可拖动两端圆柄调整`);
}

function syncSelectionOverlay() {
  const m = world.getSelectionMetrics();
  if (!m || state.carousel.active || world.pickerHighlightApp || state.aiWinOpen) {
    el.selHandleStart.classList.add("hidden");
    el.selHandleEnd.classList.add("hidden");
    el.selActionBar.classList.add("hidden");
    return;
  }

  const { w: vw, h: vh } = getStageSize();
  const pStart = remoteToStage(m.startX, m.topY);
  const pEnd = remoteToStage(m.endX, m.bottomY);

  // Start handle sits at top-left edge; End handle sits at bottom-right edge
  el.selHandleStart.style.left = `${clamp(pStart.x, 10, vw - 10)}px`;
  el.selHandleStart.style.top = `${clamp(pStart.y, 26, vh - 12)}px`;
  el.selHandleStart.classList.remove("hidden");

  el.selHandleEnd.style.left = `${clamp(pEnd.x, 10, vw - 10)}px`;
  el.selHandleEnd.style.top = `${clamp(pEnd.y, 12, vh - 26)}px`;
  el.selHandleEnd.classList.remove("hidden");

  // Position floating action bar cleanly above (or below if near top edge)
  const midX = clamp((pStart.x + pEnd.x) * 0.5, 118, vw - 118);
  const flipBelow = pStart.y < 76;
  el.selActionBar.style.left = `${midX}px`;
  if (flipBelow) {
    el.selActionBar.style.top = `${Math.min(vh - 12, pEnd.y + 52)}px`;
    el.selActionBar.style.transform = "translate(-50%, 0)";
  } else {
    el.selActionBar.style.top = `${Math.max(44, pStart.y - 34)}px`;
    el.selActionBar.style.transform = "translate(-50%, -100%)";
  }
  el.selActionBar.classList.remove("hidden");
}

function bindSelectionHandle(handleEl, which) {
  let activeId = null;
  handleEl.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    e.stopPropagation();
    activeId = e.pointerId;
    state.draggingSelHandle = which;
    handleEl.setPointerCapture?.(e.pointerId);
    handleEl.classList.add("dragging");
    haptic(10);
  });
  handleEl.addEventListener("pointermove", (e) => {
    if (activeId !== e.pointerId) return;
    e.preventDefault();
    e.stopPropagation();
    const rect = el.stageCanvas.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;
    const rem = stageToRemote(sx, sy);
    const res = world.updateSelectionHandle(which, rem.x);
    if (res?.changed) {
      haptic(5); // Ultra-crisp character-boundary micro-detent!
    }
    if (res?.metrics) {
      const m = res.metrics;
      const focusX = which === "start" ? m.startX : m.endX;
      const focusY = m.topY + m.h * 0.5;
      updateLoupeDisplay(sx, sy, focusX, focusY, { label: `选字：${m.text.slice(0, 12)}` });
      syncSelectionOverlay();
    }
  });
  const endDrag = (e) => {
    if (activeId !== e.pointerId) return;
    activeId = null;
    state.draggingSelHandle = null;
    handleEl.classList.remove("dragging");
    hideLoupe();
    const m = world.getSelectionMetrics();
    if (m) showToast(`已选 ${m.text.length} 字：“${m.text.slice(0, 18)}${m.text.length > 18 ? "…" : ""}”`);
  };
  handleEl.addEventListener("pointerup", endDrag);
  handleEl.addEventListener("pointercancel", endDrag);
}

bindSelectionHandle(el.selHandleStart, "start");
bindSelectionHandle(el.selHandleEnd, "end");

el.btnSelCut.addEventListener("click", (e) => {
  e.stopPropagation();
  const cut = world.cutSelection();
  if (!cut) return;
  try { navigator.clipboard?.writeText?.(cut); } catch {}
  haptic([10, 18]);
  syncSelectionOverlay();
  showToast(`已剪切并写入跨端剪贴板：“${cut.slice(0, 18)}${cut.length > 18 ? "…" : ""}”`);
});

el.btnSelCopy.addEventListener("click", (e) => {
  e.stopPropagation();
  const copied = world.copySelection();
  if (!copied) return;
  try { navigator.clipboard?.writeText?.(copied); } catch {}
  haptic(14);
  world.clearSelection();
  syncSelectionOverlay();
  showToast(`已复制到跨端剪贴板：“${copied.slice(0, 18)}${copied.length > 18 ? "…" : ""}”`);
});

el.btnSelAll.addEventListener("click", (e) => {
  e.stopPropagation();
  const m = world.selectAllInSelection();
  if (!m) return;
  haptic(12);
  syncSelectionOverlay();
  showToast(`已全选当前行/段落（${m.text.length} 字）`);
});

el.btnSelAskAi.addEventListener("click", (e) => {
  e.stopPropagation();
  const m = world.getSelectionMetrics();
  if (!m) return;
  haptic([12, 24]);
  const quote = { text: m.text, source: m.block.label, app: m.block.app };
  world.clearSelection();
  syncSelectionOverlay();
  openAiWindow(quote);
});

// ============================================================================
// Dedicated Standalone AI Copilot Window (Chat + Live Computer-Use Handoff)
// ============================================================================
function openAiWindow(quote = null) {
  if (state.keyboardActive) closeInputDrawer();
  state.aiWinOpen = true;
  if (quote) state.aiQuote = quote;
  el.aiWindow.classList.remove("hidden");
  el.aiPipAppLabel.textContent = `当前前台：${APP_LABELS[world.activeApp]}（${world.displayProfile === "window" ? "单窗" : world.displayProfile === "super" ? "大字屏" : "原屏"}）`;
  renderAiQuote();
  renderAiChat();
  renderAiQuickPrompts();
  syncTopNavigation();
  haptic(12);
}

function closeAiWindow() {
  state.aiWinOpen = false;
  el.aiWindow.classList.add("hidden");
  el.aiWinInput.blur();
  syncTopNavigation();
}

function renderAiQuote() {
  if (!state.aiQuote) {
    el.aiQuoteBox.classList.add("hidden");
    return;
  }
  el.aiQuoteSource.textContent = `已引用 · ${state.aiQuote.source}`;
  el.aiQuoteText.textContent = state.aiQuote.text;
  el.aiQuoteBox.classList.remove("hidden");
}

function renderAiQuickPrompts() {
  let prompts = [];
  if (state.aiQuote) {
    if (state.aiQuote.app === "vscode") {
      prompts = [
        "解释这段报错并直接帮我修好",
        "改完后帮我顺手跑一遍单测",
        "总结这段逻辑发给导师",
      ];
    } else if (state.aiQuote.app === "chat") {
      prompts = [
        "帮我拟一段专业礼貌的回复填入微信",
        "按老师说的去导出 Rhino 4K 渲染图",
        "把这段要点整理成待办",
      ];
    } else {
      prompts = ["解释选中的内容", "帮我在电脑上直接处理"];
    }
  } else {
    prompts = [
      "看看 VS Code 报错并直接帮我修好",
      "把 Rhino 建筑模型开阴影导出 4K 图",
      "帮我起草一条进展汇报发给导师",
    ];
  }

  el.aiQuickPrompts.innerHTML = prompts
    .map((p) => `<button class="voice-chip" data-aiprompt="${p}">✨ ${p}</button>`)
    .join("");
  el.aiQuickPrompts.querySelectorAll("[data-aiprompt]").forEach((btn) => {
    btn.addEventListener("click", () => {
      haptic(12);
      sendAiWindowMessage(btn.dataset.aiprompt);
    });
  });
}

function renderAiChat() {
  el.aiChatScroll.innerHTML = state.aiChatHistory
    .map((msg, idx) => {
      const quoteHtml = msg.quote
        ? `<div class="ai-msg-quote">${msg.quote.source}：${msg.quote.text}</div>`
        : "";
      const actionsHtml = msg.actions?.length
        ? `<div class="ai-msg-actions">${msg.actions
            .map(
              (a, ai) =>
                `<button class="ai-exec-btn" data-msg-idx="${idx}" data-act-idx="${ai}">${a.label}</button>`
            )
            .join("")}</div>`
        : "";
      return `<div class="ai-msg ${msg.role}">${quoteHtml}<div>${msg.text}</div>${actionsHtml}</div>`;
    })
    .join("");

  el.aiChatScroll.querySelectorAll(".ai-exec-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const m = state.aiChatHistory[Number(btn.dataset.msgIdx)];
      const act = m?.actions?.[Number(btn.dataset.actIdx)];
      if (!act) return;
      haptic(15);
      if (act.cmd) {
        closeAiWindow();
        launchAgentScript(act.cmd, act.payload || "");
      } else if (act.copyText) {
        world.clipboardText = act.copyText;
        try { navigator.clipboard?.writeText?.(act.copyText); } catch {}
        showToast("已写入跨端剪贴板");
      }
    });
  });

  el.aiChatScroll.scrollTop = el.aiChatScroll.scrollHeight;
}

function sendAiWindowMessage(rawText) {
  const text = rawText.trim();
  if (!text) return;
  const quote = state.aiQuote;
  state.aiChatHistory.push({ role: "user", text, quote });
  state.aiQuote = null;
  renderAiQuote();
  renderAiChat();
  renderAiQuickPrompts();

  // Generate grounded, actionable Computer-Use AI response
  const combined = `${text} ${quote?.text || ""}`.toLowerCase();
  let reply = "";
  let actions = [];

  if (combined.includes("timeout") || combined.includes("报错") || combined.includes("修") || combined.includes("单测") || combined.includes("code") || combined.includes("error")) {
    reply =
      "已定位到 `tunnel.rs` 第 42 行：`timeout_ms: 0` 会让局域网热切换在等待直连握手时进入零预算卡死。建议改为 `250ms` 并立即跑 `cargo test -p fastdesk-core --lib` 验证。";
    actions = [
      { label: "▶ 切回画面让 AI 自动修复并跑单测", cmd: "fix_code" },
      { label: "📋 复制修复代码", copyText: "timeout_ms: 250," },
    ];
  } else if (combined.includes("rhino") || combined.includes("渲染") || combined.includes("4k") || combined.includes("模型") || combined.includes("pavilion")) {
    reply =
      "已读取 Studio PC 上的 Rhino 8 `Pavilion_v4.3dm` 状态：当前「光追阴影」图层还未勾选。我可以自动切过去开启阴影并导出 4K PNG（覆盖旧图前会向你弹确认卡）。";
    actions = [
      { label: "▶ 切回画面让 AI 开阴影并导 4K 图", cmd: "export_rhino" },
    ];
  } else if (combined.includes("导师") || combined.includes("回复") || combined.includes("微信") || combined.includes("老师") || combined.includes("汇报")) {
    const draft = "老师您好，Pavilion_v4 渲染图和最新核心单测都已跑通，马上发到共享盘请您过目。";
    reply = `为你拟好了一条简明回复：\n“${draft}”\n需要我切回电脑直接填入微信输入框并等你确认发送吗？`;
    actions = [
      { label: "▶ 让 AI 填入微信并等我确认发送", cmd: "msg_mentor", payload: draft },
      { label: "📋 仅复制这段回复", copyText: draft },
    ];
  } else {
    reply = quote
      ? `关于你选中的「${quote.text.slice(0, 28)}」：我已结合电脑当前上下文理解。你可以继续追问细节，或直接点下方让我去电脑上帮你执行。`
      : "收到！你可以让我直接接管 Studio PC 执行操作，或切回画面双击任意文字再「问 AI」。";
    actions = [
      { label: "▶ 去修代码并跑单测", cmd: "fix_code" },
      { label: "🏛️ 去 Rhino 导 4K 图", cmd: "export_rhino" },
      { label: "💬 去微信起草回复", cmd: "msg_mentor" },
    ];
  }

  setTimeout(() => {
    state.aiChatHistory.push({ role: "assistant", text: reply, actions });
    haptic(10);
    renderAiChat();
  }, 260);
}

el.btnOpenAiWin.addEventListener("click", () => openAiWindow(null));
el.btnCloseAiWin.addEventListener("click", closeAiWindow);
el.aiWinPip.addEventListener("click", closeAiWindow);
el.btnClearAiQuote.addEventListener("click", () => {
  state.aiQuote = null;
  renderAiQuote();
  renderAiQuickPrompts();
});
el.btnAiWinSend.addEventListener("click", () => {
  const v = el.aiWinInput.value;
  el.aiWinInput.value = "";
  haptic(12);
  sendAiWindowMessage(v);
});
el.aiWinInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") el.btnAiWinSend.click();
});
el.btnAiWinVoice.addEventListener("click", () => {
  haptic(14);
  el.aiWinInput.value = state.aiQuote
    ? "解释一下这段内容，并帮我在电脑上直接处理好"
    : "帮我检查一下 VS Code 里的报错并直接修好跑单测";
  showToast("语音已转写，点「发送」交给控机 AI");
});

// ============================================================================
// Direct Canvas Touch / Shift-Loupe / Pinch-Zoom / Point-and-Speak
// ============================================================================
const activePointers = new Map();
let loupeTimer = null;
let loupeActive = false;
let pointerDownInfo = null;
let pinchPrevDist = null;
let pinchPrevMid = null;
let orbitingRhino = false;

function performClickAt(rx, ry) {
  const res = world.clickAt(rx, ry);
  // NEVER auto-open keyboard on single click! Only update chips in-place without rebuilding Micro-Pad DOM!
  if (res.message) {
    showToast(res.message);
  }
  if (!state.keyboardActive) updateVoiceChipsOnly();
}

function updateLoupeDisplay(stageX, stageY, remoteX, remoteY, snappedTarget) {
  const { w: vw } = getStageSize();
  const lx = clamp(stageX, 66, vw - 66);
  const ly = Math.max(68, stageY - 94);
  el.loupeWrap.style.left = `${lx}px`;
  el.loupeWrap.style.top = `${ly}px`;
  el.loupeWrap.classList.remove("hidden");
  el.loupeWrap.classList.toggle("snapped", Boolean(snappedTarget));

  if (snappedTarget) {
    el.loupeSnapTag.textContent = `磁吸 · ${snappedTarget.label}`;
    el.loupeSnapTag.classList.remove("hidden");
  } else {
    el.loupeSnapTag.classList.add("hidden");
  }

  const srcHalf = world.displayProfile === "native" ? 42 : 34;
  loupeCtx.fillStyle = "#080c14";
  loupeCtx.fillRect(0, 0, 160, 160);
  loupeCtx.drawImage(
    world.canvas,
    remoteX - srcHalf,
    remoteY - srcHalf,
    srcHalf * 2,
    srcHalf * 2,
    0,
    0,
    160,
    160
  );
}

function hideLoupe() {
  clearTimeout(loupeTimer);
  loupeTimer = null;
  loupeActive = false;
  lastSnapId = null;
  world.snapTargetId = null;
  el.loupeWrap.classList.add("hidden");
}

function computeSnappedPoint(rx, ry) {
  const snapRadius = world.displayProfile === "native" ? 36 : 26;
  const near = world.findNearestTarget(rx, ry, snapRadius);
  if (!near) {
    world.snapTargetId = null;
    lastSnapId = null;
    return { x: rx, y: ry, target: null };
  }
  const cx = near.x + near.w * 0.5;
  const cy = near.y + near.h * 0.5;
  const pull = near.small ? 0.78 : 0.45;
  const sx = lerp(rx, cx, pull);
  const sy = lerp(ry, cy, pull);
  world.snapTargetId = near.id;
  if (lastSnapId !== near.id) {
    lastSnapId = near.id;
    haptic(8);
  }
  return { x: sx, y: sy, target: near };
}

el.stageCanvas.addEventListener("pointerdown", (e) => {
  e.preventDefault();
  el.stageCanvas.setPointerCapture?.(e.pointerId);
  const rect = el.stageCanvas.getBoundingClientRect();
  const sx = e.clientX - rect.left;
  const sy = e.clientY - rect.top;
  activePointers.set(e.pointerId, { x: sx, y: sy });

  if (state.ai.running && !state.ai.paused && !state.ai.waitingSafety) {
    pauseAIForTakeover(false);
    activePointers.clear();
    return;
  }

  if (activePointers.size === 2) {
    hideLoupe();
    orbitingRhino = false;
    const pts = [...activePointers.values()];
    pinchPrevDist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
    pinchPrevMid = { x: (pts[0].x + pts[1].x) * 0.5, y: (pts[0].y + pts[1].y) * 0.5 };
    return;
  }

  const rem = stageToRemote(sx, sy);
  pointerDownInfo = {
    id: e.pointerId,
    startX: sx,
    startY: sy,
    lastX: sx,
    lastY: sy,
    downTs: performance.now(),
    moved: false,
    remoteX: rem.x,
    remoteY: rem.y,
  };

  if (state.readOnly) return;

  const hitNow = world.hitTest(rem.x, rem.y);
  orbitingRhino = hitNow?.id === "rhino_viewport" && !state.cPointMode;

  if (!state.cPointMode && !orbitingRhino) {
    loupeTimer = setTimeout(() => {
      if (!pointerDownInfo || activePointers.size !== 1) return;
      loupeActive = true;
      haptic(10);
      const r0 = stageToRemote(pointerDownInfo.lastX, pointerDownInfo.lastY);
      const snapped = computeSnappedPoint(r0.x, r0.y);
      pointerDownInfo.remoteX = snapped.x;
      pointerDownInfo.remoteY = snapped.y;
      world.cursor.x = snapped.x;
      world.cursor.y = snapped.y;
      updateLoupeDisplay(pointerDownInfo.lastX, pointerDownInfo.lastY, snapped.x, snapped.y, snapped.target);
    }, 150);
  }
});

el.stageCanvas.addEventListener("pointermove", (e) => {
  if (!activePointers.has(e.pointerId)) return;
  const rect = el.stageCanvas.getBoundingClientRect();
  const sx = e.clientX - rect.left;
  const sy = e.clientY - rect.top;
  activePointers.set(e.pointerId, { x: sx, y: sy });

  if (activePointers.size === 2) {
    const pts = [...activePointers.values()];
    const dist = Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
    const mid = { x: (pts[0].x + pts[1].x) * 0.5, y: (pts[0].y + pts[1].y) * 0.5 };
    if (pinchPrevDist && pinchPrevMid) {
      const ratio = dist / Math.max(pinchPrevDist, 10);
      const { baseScale } = getBaseFit();
      const totalScale = baseScale * state.camZoom;
      const panDx = (mid.x - pinchPrevMid.x) / totalScale;
      const panDy = (mid.y - pinchPrevMid.y) / totalScale;
      const next = clampCamera(state.camX - panDx, state.camY - panDy, state.camZoom * ratio);
      state.camX = state.targetX = next.x;
      state.camY = state.targetY = next.y;
      state.camZoom = state.targetZoom = next.z;
    }
    pinchPrevDist = dist;
    pinchPrevMid = mid;
    return;
  }

  if (!pointerDownInfo || pointerDownInfo.id !== e.pointerId) return;
  const dx = sx - pointerDownInfo.lastX;
  const dy = sy - pointerDownInfo.lastY;
  pointerDownInfo.lastX = sx;
  pointerDownInfo.lastY = sy;

  if (Math.hypot(sx - pointerDownInfo.startX, sy - pointerDownInfo.startY) > 9) {
    pointerDownInfo.moved = true;
  }

  if (state.readOnly) {
    if (state.camZoom > 1.02) {
      const { baseScale } = getBaseFit();
      const s = baseScale * state.camZoom;
      const next = clampCamera(state.camX - dx / s, state.camY - dy / s, state.camZoom);
      state.camX = state.targetX = next.x;
      state.camY = state.targetY = next.y;
    }
    return;
  }

  if (orbitingRhino && pointerDownInfo.moved) {
    hideLoupe();
    world.orbitRhino(dx, dy);
    return;
  }

  if (loupeActive) {
    const { baseScale } = getBaseFit();
    const fineScale = baseScale * state.camZoom;
    const rawX = clamp(pointerDownInfo.remoteX + (dx * 0.45) / fineScale, 0, world.width);
    const rawY = clamp(pointerDownInfo.remoteY + (dy * 0.45) / fineScale, 0, world.height);
    const snapped = computeSnappedPoint(rawX, rawY);
    pointerDownInfo.remoteX = rawX;
    pointerDownInfo.remoteY = rawY;
    world.cursor.x = snapped.x;
    world.cursor.y = snapped.y;
    updateLoupeDisplay(sx, sy, snapped.x, snapped.y, snapped.target);
    return;
  }

  if (pointerDownInfo.moved && state.camZoom > 1.05) {
    hideLoupe();
    const { baseScale } = getBaseFit();
    const s = baseScale * state.camZoom;
    const next = clampCamera(state.camX - dx / s, state.camY - dy / s, state.camZoom);
    state.camX = state.targetX = next.x;
    state.camY = state.targetY = next.y;
  }
});

function handleStagePointerEnd(e) {
  activePointers.delete(e.pointerId);
  if (activePointers.size < 2) {
    pinchPrevDist = null;
    pinchPrevMid = null;
  }
  if (!pointerDownInfo || pointerDownInfo.id !== e.pointerId) return;

  const info = pointerDownInfo;
  pointerDownInfo = null;

  if (state.readOnly) {
    hideLoupe();
    if (!info.moved) showToast("防误触仅观看模式（点顶部按钮可解除）");
    return;
  }

  if (state.cPointMode && !info.moved) {
    hideLoupe();
    const rem = stageToRemote(info.lastX, info.lastY);
    const snapped = computeSnappedPoint(rem.x, rem.y);
    const hit = snapped.target || world.hitTest(rem.x, rem.y);
    const app = hit?.app || (rem.x < world.width * 0.5 ? "vscode" : rem.y < world.height * 0.55 ? "rhino" : "chat");
    const appNames = { vscode: "VS Code 代码区", rhino: "Rhino 3D 模型区", chat: "导师微信区", sys: "系统提示" };
    world.pointAnchor = {
      x: snapped.x,
      y: snapped.y,
      app,
      label: hit ? hit.label : appNames[app] || "选中区域",
      ts: performance.now(),
    };
    world.snapTargetId = null;
    haptic([10, 24, 10]);
    renderBottomDeck();
    showToast(`已标记「${world.pointAnchor.label}」，现在按住底部说话`);
    return;
  }

  if (loupeActive) {
    const clickX = world.cursor.x;
    const clickY = world.cursor.y;
    hideLoupe();
    haptic(15);
    performClickAt(clickX, clickY);
    return;
  }

  hideLoupe();

  if (!info.moved && performance.now() - info.downTs < 300) {
    const now = performance.now();
    const rem = stageToRemote(info.lastX, info.lastY);
    const prevPos = state.lastStageTapPos;
    const isDoubleTap =
      prevPos &&
      now - state.lastStageTapTs <= 380 &&
      Math.hypot(info.lastX - prevPos.x, info.lastY - prevPos.y) < 30;

    if (isDoubleTap) {
      state.lastStageTapTs = 0;
      state.lastStageTapPos = null;
      world.cursor.x = rem.x;
      world.cursor.y = rem.y;
      triggerTextSelectionAt(rem.x, rem.y);
      return;
    }

    state.lastStageTapTs = now;
    state.lastStageTapPos = { x: info.lastX, y: info.lastY };

    if (world.selection) {
      world.clearSelection();
      syncSelectionOverlay();
      return;
    }
    const snapped = computeSnappedPoint(rem.x, rem.y);
    world.snapTargetId = null;
    haptic(12);
    performClickAt(snapped.x, snapped.y);
  }
  orbitingRhino = false;
}

el.stageCanvas.addEventListener("pointerup", handleStagePointerEnd);
el.stageCanvas.addEventListener("pointercancel", handleStagePointerEnd);

// ============================================================================
// Keyboard-Active Clean Canvas Mode & Multi-Line + Sentinel Remote Backspace
//   - Triggered ONLY intentionally (never ambushes you when clicking an input!)
//   - Phone Return key = Newline (\n) inside compose box (or remote Enter when empty)
//   - Dedicated "发送" button commits composed text to remote PC
//   - Phone Delete (⌫) on empty compose box uses zero-width sentinel to delete
//     characters directly on the remote PC!
// ============================================================================
const COMPOSE_SENTINEL = "\u200B";
let resettingSentinel = false;
let suppressKeydownBackspace = false;

function getComposeText() {
  return el.remoteTextInput.value.replace(/\u200B/g, "");
}

function autoResizeComposeBox() {
  el.remoteTextInput.style.height = "auto";
  const nextH = clamp(el.remoteTextInput.scrollHeight, 39, 92);
  el.remoteTextInput.style.height = `${nextH}px`;
}

function syncComposePlaceholder() {
  const row = document.getElementById("composeRow");
  if (!row) return;
  row.classList.toggle("is-empty", getComposeText().length === 0);
}

function resetComposeSentinel() {
  resettingSentinel = true;
  el.remoteTextInput.value = COMPOSE_SENTINEL;
  try {
    el.remoteTextInput.setSelectionRange(1, 1);
  } catch {}
  autoResizeComposeBox();
  syncComposePlaceholder();
  resettingSentinel = false;
}

function openInputDrawer() {
  if (state.keyboardActive) return;
  state.keyboardActive = true;
  state.savedDrawerBeforeInput = state.cDrawer;
  state.savedCamBeforeInput = { x: state.targetX, y: state.targetY, z: state.targetZoom };

  el.app.classList.add("keyboard-active");
  el.inputDrawer.classList.remove("hidden");
  syncTopNavigation();

  requestAnimationFrame(() => {
    syncStageAndSuperScreen(true);
    world.render(performance.now());

    // Gentle contextual focus on typing area (never suffocatingly close!)
    const focusTarget =
      (world.chatFocused ? world.getTarget("chat_input") : null) ||
      (world.activeApp === "vscode" ? world.getTarget("vscode_fix_line") : world.getTarget("chat_input")) ||
      world.windowBounds[world.activeApp];

    if (focusTarget) {
      const gentleZoom = world.displayProfile === "native" ? 1.55 : 1.14;
      const yBias = world.displayProfile === "native" ? -42 : -24;
      focusOnRect(focusTarget, gentleZoom, yBias);
    }
    showToast("回车换行 · 空框按 ⌫ 删电脑文字 · 点发送注入");
  });

  setTimeout(() => {
    resetComposeSentinel();
    el.remoteTextInput.focus();
  }, 80);
}

function closeInputDrawer() {
  if (!state.keyboardActive) return;
  state.keyboardActive = false;
  el.app.classList.remove("keyboard-active");
  el.inputDrawer.classList.add("hidden");
  el.remoteTextInput.value = "";
  el.remoteTextInput.blur();
  state.cDrawer = state.savedDrawerBeforeInput;
  renderBottomDeck();
  syncTopNavigation();

  requestAnimationFrame(() => {
    syncStageAndSuperScreen(true);
    if (state.savedCamBeforeInput && !state.ai.running) {
      setTargetCamera(state.savedCamBeforeInput.x, state.savedCamBeforeInput.y, state.savedCamBeforeInput.z);
    }
    state.savedCamBeforeInput = null;
  });
}

el.btnCloseInput.addEventListener("click", closeInputDrawer);

el.btnSendText.addEventListener("click", () => {
  const txt = getComposeText();
  if (!txt) {
    // Empty compose + tap Send -> send remote newline or submit chat if draft exists
    haptic(12);
    const msg = world.remoteNewline();
    showToast(msg);
    resetComposeSentinel();
    el.remoteTextInput.focus();
    return;
  }
  resetComposeSentinel();
  haptic(14);
  const res = world.insertText(txt);
  showToast(`${res}：“${txt.replace(/\n/g, " ↵ ").slice(0, 22)}”`);
  el.remoteTextInput.focus();
});

// Multi-line textarea:
//   - Enter key on phone keyboard inserts newline (\n) naturally inside textarea
//     (and if box was empty, forwards remote Enter/Newline directly to PC!)
//   - Backspace key when compose box is empty deletes sentinel -> forwards remote Backspace to PC!
el.remoteTextInput.addEventListener("keydown", (e) => {
  if (e.key === "Backspace" && getComposeText().length === 0) {
    // Desktop / hardware keyboard direct Backspace when empty
    e.preventDefault();
    suppressKeydownBackspace = true;
    const msg = world.remoteBackspace();
    haptic(6);
    if (msg) showToast(msg, 900);
    resetComposeSentinel();
    setTimeout(() => { suppressKeydownBackspace = false; }, 30);
  }
});

el.remoteTextInput.addEventListener("input", (e) => {
  if (resettingSentinel) return;
  const raw = el.remoteTextInput.value;

  // Case 1: Phone IME Backspace deleted our invisible sentinel on an empty compose box!
  if (raw.length === 0 || (!raw.includes(COMPOSE_SENTINEL) && e.inputType === "deleteContentBackward")) {
    if (!suppressKeydownBackspace && raw.length === 0) {
      const msg = world.remoteBackspace();
      haptic(6);
      if (msg) showToast(msg, 900);
    }
    resetComposeSentinel();
    return;
  }

  // Never interrupt mid-syllable Chinese Pinyin IME composition!
  if (e.isComposing) {
    syncComposePlaceholder();
    autoResizeComposeBox();
    return;
  }

  // Case 2: Phone keyboard Enter pressed while compose box was otherwise empty -> send newline to PC!
  const real = getComposeText();
  if (real === "\n" && e.inputType === "insertLineBreak") {
    const msg = world.remoteNewline();
    haptic(8);
    showToast(msg, 900);
    resetComposeSentinel();
    return;
  }

  // Ensure sentinel stays anchored at index 0 while composing multi-line text
  if (!raw.startsWith(COMPOSE_SENTINEL)) {
    const pos = el.remoteTextInput.selectionStart || raw.length;
    resettingSentinel = true;
    el.remoteTextInput.value = COMPOSE_SENTINEL + raw.replace(/\u200B/g, "");
    try {
      el.remoteTextInput.setSelectionRange(pos + 1, pos + 1);
    } catch {}
    resettingSentinel = false;
  }

  syncComposePlaceholder();
  autoResizeComposeBox();
});

el.btnDictate.addEventListener("click", () => {
  haptic(15);
  const sample = "老师您好，Pavilion_v4 渲染图已导出。\n单测也已全部跑通！";
  resettingSentinel = true;
  el.remoteTextInput.value = COMPOSE_SENTINEL + sample;
  autoResizeComposeBox();
  syncComposePlaceholder();
  resettingSentinel = false;
  el.remoteTextInput.focus();
  showToast("语音已转写（支持多行），点「发送」注入电脑");
});

document.querySelectorAll(".mod-key[data-mod]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const m = btn.dataset.mod;
    const now = performance.now();
    const prevTap = state.lastModTap[m] || 0;
    state.lastModTap[m] = now;
    if (state.mods[m] === "off") {
      state.mods[m] = "latched";
      showToast(`${m.toUpperCase()} 单次锁存`);
    } else if (state.mods[m] === "latched" && now - prevTap < 550) {
      state.mods[m] = "locked";
      showToast(`${m.toUpperCase()} 持续锁定`);
    } else {
      state.mods[m] = "off";
    }
    btn.classList.toggle("latched", state.mods[m] === "latched");
    btn.classList.toggle("locked", state.mods[m] === "locked");
    haptic(10);
  });
});

document.querySelectorAll(".mod-key[data-key], .mod-key[data-macro]").forEach((btn) => {
  btn.addEventListener("click", () => {
    haptic(12);
    const label = btn.textContent.trim();
    const macro = btn.dataset.macro;
    Object.keys(state.mods).forEach((m) => {
      if (state.mods[m] === "latched") {
        state.mods[m] = "off";
        document.querySelector(`.mod-key[data-mod="${m}"]`)?.classList.remove("latched");
      }
    });
    if (macro === "del_remote") {
      const msg = world.remoteBackspace();
      if (msg) showToast(msg, 900);
      el.remoteTextInput.focus();
      return;
    }
    if (macro === "paste" && world.clipboardText) {
      resettingSentinel = true;
      el.remoteTextInput.value = COMPOSE_SENTINEL + getComposeText() + world.clipboardText;
      autoResizeComposeBox();
      resettingSentinel = false;
      el.remoteTextInput.focus();
      showToast(`已粘贴：“${world.clipboardText.slice(0, 18)}”`);
      return;
    }
    showToast(`已发送快捷键：${label}`);
  });
});

// ============================================================================
// Voice Capture & AI MCP Agent Runner
// ============================================================================
function startVoiceCapture() {
  state.listening = true;
  state.listenText = "";
  const SR = window.SpeechRecognition || window.webkitSpeechRecognition;
  if (!SR) return;
  try {
    const rec = new SR();
    rec.lang = "zh-CN";
    rec.interimResults = true;
    rec.continuous = false;
    rec.onresult = (ev) => {
      let txt = "";
      for (let i = 0; i < ev.results.length; i++) txt += ev.results[i][0].transcript;
      state.listenText = txt.trim();
      const lbl = document.getElementById("pttLabel");
      if (lbl && state.listenText) lbl.textContent = `“${state.listenText}”`;
    };
    rec.onerror = () => {};
    rec.start();
    state.recognition = rec;
  } catch {}
}

function stopVoiceCaptureAndRoute() {
  state.listening = false;
  try { state.recognition?.stop(); } catch {}
  state.recognition = null;

  const spoken = state.listenText;
  if (world.pointAnchor) {
    runAnchoredVoiceIntent(world.pointAnchor, spoken);
    return;
  }
  if (spoken) {
    showToast(`识别指令：“${spoken}”`);
    routeNaturalLanguageCommand(spoken);
    return;
  }
  if (!world.bugFixed) {
    showToast("语音模拟：“帮我修一下第 42 行报错并跑单测”");
    launchAgentScript("fix_code");
  } else if (!world.rhinoExportDone) {
    showToast("语音模拟：“把 Rhino 模型开启阴影并导出 4K 图”");
    launchAgentScript("export_rhino");
  } else {
    showToast("语音模拟：“给导师发消息说模型和测试都好了”");
    launchAgentScript("msg_mentor");
  }
}

function routeNaturalLanguageCommand(text) {
  const t = text.toLowerCase();
  if (t.includes("rhino") || t.includes("渲染") || t.includes("导出") || t.includes("模型") || t.includes("阴影")) {
    launchAgentScript("export_rhino");
  } else if (t.includes("导师") || t.includes("微信") || t.includes("发送") || t.includes("消息") || t.includes("回复")) {
    launchAgentScript("msg_mentor", text);
  } else if (t.includes("代码") || t.includes("报错") || t.includes("测试") || t.includes("修")) {
    launchAgentScript("fix_code");
  } else {
    launchAgentScript("fix_code");
  }
}

function runAnchoredVoiceIntent(anchor, spoken = "") {
  if (!anchor) return;
  world.pointAnchor = null;
  state.cPointMode = false;
  renderSubBar();
  renderBottomDeck();
  syncLandscapeButtons();

  if (anchor.app === "rhino") {
    showToast(spoken ? `针对 Rhino：“${spoken}”` : "针对你指的 Rhino 区域：开启阴影并导出 4K 图");
    launchAgentScript("export_rhino");
  } else if (anchor.app === "chat") {
    showToast(spoken ? `针对聊天框：“${spoken}”` : "针对你指的导师聊天框：起草并确认发送");
    launchAgentScript("msg_mentor", spoken);
  } else {
    showToast(spoken ? `针对代码区：“${spoken}”` : "针对你指的代码位置：自动修复并跑测试");
    launchAgentScript("fix_code");
  }
}

function launchAgentScript(scriptId, customText = "") {
  stopAI(true);
  closeInputDrawer();

  let steps = [];
  let goalName = "";

  if (scriptId === "fix_code") {
    goalName = "修复第 42 行报错并运行单测";
    steps = [
      {
        title: "切到 VS Code · 定位第 42 行报错",
        sub: "MCP 读取错误堆栈，镜头平滑聚焦",
        prepare: () => { world.activeApp = "vscode"; world.codeScrollY = 0; },
        targetId: "vscode_fix_line",
        zoom: 1.95,
        duration: 1200,
        action: () => world.triggerTarget(world.getTarget("vscode_fix_line")),
      },
      {
        title: "点击运行单元测试 ▶",
        sub: "验证超时修复是否通过",
        targetId: "vscode_run_tests",
        zoom: 2.1,
        duration: 1300,
        action: () => world.triggerTarget(world.getTarget("vscode_run_tests")),
      },
      {
        title: "查看终端结果 · 14 项测试全绿",
        sub: "完成！镜头即将退回舒适视角",
        customRect: () => ({
          x: 24,
          y: world.height * 0.56,
          w: world.width * 0.8,
          h: 120,
        }),
        zoom: 1.65,
        duration: 1500,
        action: () => {},
      },
    ];
  } else if (scriptId === "export_rhino") {
    goalName = "Rhino 开启阴影并导出 4K 渲染图";
    steps = [
      {
        title: "切到 Rhino 8 · 开启光追阴影图层",
        sub: "镜头平滑跟焦图层面板",
        prepare: () => { world.activeApp = "rhino"; },
        targetId: "rhino_layer_shadows",
        zoom: 2.0,
        duration: 1150,
        action: () => {
          if (!world.rhinoLayers.shadows) world.triggerTarget(world.getTarget("rhino_layer_shadows"));
        },
      },
      {
        title: "准备导出 4K 渲染图（将覆盖旧文件）",
        sub: "等待你的确认",
        targetId: "rhino_export",
        zoom: 2.05,
        duration: 950,
        safety: {
          title: "AI 准备导出并覆盖 Pavilion_v4_4K.png",
          desc: "将使用当前光追阴影视角输出 3840×2160 PNG 到桌面。",
        },
        action: () => world.triggerTarget(world.getTarget("rhino_export")),
      },
      {
        title: "渲染导出中 · 镜头切回 3D 建筑全览",
        sub: "可随时拖动旋转模型",
        targetId: "rhino_viewport",
        zoom: 1.45,
        duration: 1400,
        action: () => {},
      },
    ];
  } else {
    const reply =
      customText && customText.length > 4
        ? customText
        : "老师您好，Pavilion_v4 渲染图和 14 项核心单测已全部通过，文件已同步。";
    goalName = "给导师发微信更新进展";
    steps = [
      {
        title: "切到微信 · 镜头聚焦导师聊天框",
        sub: "通过 Sidecar 直接键入文字",
        prepare: () => { world.activeApp = "chat"; },
        targetId: "chat_input",
        zoom: 1.85,
        duration: 1100,
        action: () => {
          world.chatFocused = true;
          world.chatDraft = reply;
        },
      },
      {
        title: "准备点击「发送」· 等待人工确认",
        sub: "对外消息默认先确认一眼",
        targetId: "chat_send",
        zoom: 2.0,
        duration: 900,
        safety: {
          title: "AI 准备发送微信消息给「导师」",
          desc: `“${reply}”`,
        },
        action: () => world.triggerTarget(world.getTarget("chat_send")),
      },
    ];
  }

  state.ai.running = true;
  state.ai.paused = false;
  state.ai.waitingSafety = false;
  state.ai.steps = steps;
  state.ai.stepIndex = 0;
  state.ai.goalName = goalName;
  world.aiCursor.visible = true;
  el.aiLiveHud.classList.remove("hidden");
  el.aiPausedHud.classList.add("hidden");
  el.safetyCard.classList.add("hidden");
  runCurrentAIStep();
}

function runCurrentAIStep() {
  if (!state.ai.running || state.ai.paused) return;
  const idx = state.ai.stepIndex;
  const steps = state.ai.steps;
  if (idx >= steps.length) {
    finishAI("AI 已完成：" + state.ai.goalName);
    return;
  }

  const step = steps[idx];
  if (step.prepare) {
    step.prepare();
    world.render(performance.now());
  }

  el.aiStepTitle.textContent = step.title;
  el.aiStepSub.textContent = step.sub;
  el.aiProgressFill.style.width = `${Math.round(((idx + 0.35) / steps.length) * 100)}%`;

  let rect = null;
  if (step.targetId) {
    const t = world.getTarget(step.targetId);
    if (t) rect = { x: t.x, y: t.y, w: t.w, h: t.h };
  }
  if (!rect && step.customRect) rect = step.customRect();
  if (!rect) {
    state.ai.stepIndex++;
    state.ai.timerId = setTimeout(runCurrentAIStep, 300);
    return;
  }

  world.focusBox = { ...rect, color: "#818cf8" };
  const targetZoom = world.displayProfile === "native" ? step.zoom : Math.min(step.zoom * 0.68, 1.38);
  focusOnRect(rect, targetZoom, 18);
  animateAICursorTo(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, 500);

  state.ai.timerId = setTimeout(() => {
    if (!state.ai.running || state.ai.paused) return;
    if (step.safety) {
      state.ai.waitingSafety = true;
      el.aiLiveHud.classList.add("hidden");
      el.safetyTitle.textContent = step.safety.title;
      el.safetyDesc.textContent = step.safety.desc;
      el.safetyCard.classList.remove("hidden");
      haptic([16, 40, 16]);
      state.ai.safetyResolver = (decision) => {
        el.safetyCard.classList.add("hidden");
        state.ai.waitingSafety = false;
        if (decision === "allow") {
          haptic(18);
          el.aiLiveHud.classList.remove("hidden");
          world.addRipple(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, "#22c55e");
          step.action?.();
          el.aiProgressFill.style.width = `${Math.round(((idx + 1) / steps.length) * 100)}%`;
          state.ai.stepIndex++;
          state.ai.timerId = setTimeout(runCurrentAIStep, 520);
        } else if (decision === "takeover") {
          pauseAIForTakeover(true);
        } else {
          stopAI(false);
          showToast("已取消该操作");
        }
      };
      return;
    }

    haptic(10);
    world.addRipple(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, "#818cf8");
    step.action?.();
    el.aiProgressFill.style.width = `${Math.round(((idx + 1) / steps.length) * 100)}%`;
    state.ai.stepIndex++;
    state.ai.timerId = setTimeout(runCurrentAIStep, Math.max(420, step.duration - 540));
  }, 600);
}

function animateAICursorTo(tx, ty, durationMs) {
  const sx = world.aiCursor.x;
  const sy = world.aiCursor.y;
  const start = performance.now();
  function tick(now) {
    const p = clamp((now - start) / durationMs, 0, 1);
    const e = 1 - Math.pow(1 - p, 3);
    world.aiCursor.x = lerp(sx, tx, e);
    world.aiCursor.y = lerp(sy, ty, e);
    if (p < 1 && state.ai.running && !state.ai.paused) requestAnimationFrame(tick);
  }
  requestAnimationFrame(tick);
}

function pauseAIForTakeover(openTextIfChat = false) {
  clearTimeout(state.ai.timerId);
  state.ai.paused = true;
  state.ai.waitingSafety = false;
  el.aiLiveHud.classList.add("hidden");
  el.safetyCard.classList.add("hidden");
  el.aiPausedHud.classList.remove("hidden");
  world.cursor.x = world.aiCursor.x;
  world.cursor.y = world.aiCursor.y;
  world.aiCursor.visible = false;
  haptic([14, 30, 14]);
  showToast("已交回给你控制 · 画面保持聚焦");
  if (openTextIfChat && world.activeApp === "chat") openInputDrawer();
}

function resumeAI() {
  if (!state.ai.running) return;
  state.ai.paused = false;
  world.aiCursor.visible = true;
  el.aiPausedHud.classList.add("hidden");
  el.aiLiveHud.classList.remove("hidden");
  haptic(12);
  runCurrentAIStep();
}

function finishAI(msg) {
  stopAI(false);
  haptic([12, 35, 18]);
  showToast(msg, 2200);
  setTimeout(() => { if (!state.ai.running) resetCamera(); }, 850);
}

function stopAI(silent = false) {
  clearTimeout(state.ai.timerId);
  state.ai.running = false;
  state.ai.paused = false;
  state.ai.waitingSafety = false;
  state.ai.safetyResolver = null;
  world.aiCursor.visible = false;
  world.focusBox = null;
  el.aiLiveHud.classList.add("hidden");
  el.aiPausedHud.classList.add("hidden");
  el.safetyCard.classList.add("hidden");
  if (!silent) haptic(10);
}

// ============================================================================
// Global Controls, Session Menu, Landscape Left Pill & 120Hz Render Loop
// ============================================================================
el.btnBack.addEventListener("click", handleSmartBack);

el.btnCamResetTop.addEventListener("click", () => {
  haptic(12);
  if (state.camZoom > 1.05 || state.targetZoom > 1.05) {
    resetCamera();
    showToast("镜头已切回全屏");
  } else {
    resetCamera(true);
    showToast("当前已在全屏镜头视角");
  }
});

el.btnHelp.addEventListener("click", () => { haptic(10); openHelp(); });
el.btnCloseHelp.addEventListener("click", () => el.helpModal.classList.add("hidden"));
el.btnHelpOk.addEventListener("click", () => el.helpModal.classList.add("hidden"));
el.helpModal.addEventListener("click", (e) => {
  if (e.target === el.helpModal) el.helpModal.classList.add("hidden");
});

el.btnCloseSessionMenu.addEventListener("click", () => el.sessionMenuModal.classList.add("hidden"));
el.sessionMenuModal.addEventListener("click", (e) => {
  if (e.target === el.sessionMenuModal) el.sessionMenuModal.classList.add("hidden");
});
el.smOrientation.addEventListener("click", async () => {
  el.sessionMenuModal.classList.add("hidden");
  haptic(12);
  const wantLandscape = !state.isLandscape;
  try {
    if (!document.fullscreenElement) {
      await document.documentElement.requestFullscreen();
    }
    if (screen.orientation?.lock) {
      await screen.orientation.lock(wantLandscape ? "landscape" : "portrait");
      return;
    }
  } catch {}
  showToast("请打开手机系统「自动旋转」并横握手机即可自动切换横屏工作台");
});

el.smPrivacy.addEventListener("click", () => {
  world.privacyShield = !world.privacyShield;
  el.smPrivacyState.textContent = world.privacyShield ? "已开启" : "已关闭";
  haptic(12);
  showToast(world.privacyShield ? "已开启远端物理防窥黑幕" : "已关闭防窥黑幕");
});
el.smResetDemo.addEventListener("click", () => {
  stopAI(true);
  world.resetDemoState();
  resetCamera();
  el.sessionMenuModal.classList.add("hidden");
  haptic(12);
  showToast("演示桌面任务已重置");
});
el.smShowGuide.addEventListener("click", () => {
  el.sessionMenuModal.classList.add("hidden");
  openHelp();
});
el.smDisconnect.addEventListener("click", () => {
  el.sessionMenuModal.classList.add("hidden");
  haptic([12, 24]);
  showToast("（原型演示）此处将返回上一级设备列表页");
});

// Landscape left-thumb floating pill bindings
el.landBtnWin?.addEventListener("click", () => {
  const nextIdx = (APP_ORDER.indexOf(world.activeApp) + 1) % APP_ORDER.length;
  world.activeApp = APP_ORDER[nextIdx];
  haptic(12);
  renderSubBar();
  renderBottomDeck();
  showToast(`快速切窗：${APP_LABELS[world.activeApp]}`);
});
el.landBtnKey?.addEventListener("click", () => openInputDrawer());
el.landBtnPoint?.addEventListener("click", togglePointSpeak);
el.landBtnPad?.addEventListener("click", () => {
  state.landPadCollapsed = !state.landPadCollapsed;
  el.app.classList.toggle("land-pad-collapsed", state.landPadCollapsed);
  haptic(12);
  syncLandscapeButtons();
  requestAnimationFrame(() => syncStageAndSuperScreen(true));
  showToast(state.landPadCollapsed ? "已收起右侧微操栏（全宽画布）" : "已展开右侧微操栏");
});

el.btnFullscreen.addEventListener("click", async () => {
  haptic(12);
  try {
    if (!document.fullscreenElement) {
      await document.documentElement.requestFullscreen();
      showToast("已进入全屏沉浸模式");
    } else {
      await document.exitFullscreen();
    }
  } catch {
    showToast("可点浏览器菜单「添加到主屏幕」获得全屏体验");
  }
});

el.btnAiStop.addEventListener("click", () => pauseAIForTakeover(false));
el.btnAiResume.addEventListener("click", resumeAI);
el.btnAiCancel.addEventListener("click", () => {
  stopAI(false);
  resetCamera();
  showToast("已结束 AI 任务");
});
el.btnSafetyAllow.addEventListener("click", () => state.ai.safetyResolver?.("allow"));
el.btnSafetyTakeover.addEventListener("click", () => state.ai.safetyResolver?.("takeover"));
el.btnSafetyCancel.addEventListener("click", () => state.ai.safetyResolver?.("cancel"));
el.minimapWrap.addEventListener("click", () => {
  haptic(12);
  resetCamera();
  showToast("镜头已切回全屏");
});

window.addEventListener("resize", () => {
  detectOrientation();
  syncStageAndSuperScreen(false);
});
window.addEventListener("orientationchange", () => {
  setTimeout(() => {
    detectOrientation();
    syncStageAndSuperScreen(true);
  }, 120);
});

if (typeof ResizeObserver !== "undefined") {
  new ResizeObserver(() => syncStageAndSuperScreen(false)).observe(el.stageWrap);
}
document.addEventListener("contextmenu", (e) => e.preventDefault());

function frameLoop(nowMs) {
  // 1. Smooth spring camera interpolation
  state.camX = lerp(state.camX, state.targetX, 0.14);
  state.camY = lerp(state.camY, state.targetY, 0.14);
  state.camZoom = lerp(state.camZoom, state.targetZoom, 0.14);

  // Smooth carousel offset interpolation when releasing swipe
  if (state.carousel.active && Math.abs(state.carousel.offsetPx - state.carousel.targetPx) > 0.5) {
    state.carousel.offsetPx = lerp(state.carousel.offsetPx, state.carousel.targetPx, 0.24);
  }

  syncTopNavigation();

  // 2. Render primary remote desktop framebuffer
  world.render(nowMs);

  // 3. Composite onto stage canvas (including 1:1 Single-Window Carousel Neighbor!)
  const { vw, vh, baseScale } = getBaseFit();
  stageCtx.fillStyle = "#04060a";
  stageCtx.fillRect(0, 0, vw, vh);

  const totalScale = baseScale * state.camZoom;
  const drawW = world.width * totalScale;
  const drawH = world.height * totalScale;
  const shiftX = state.carousel.active ? state.carousel.offsetPx : 0;
  const drawX = vw * 0.5 - state.camX * totalScale + shiftX;
  const drawY = vh * 0.5 - state.camY * totalScale;

  stageCtx.save();
  stageCtx.shadowColor = "rgba(0,0,0,0.65)";
  stageCtx.shadowBlur = 20;
  stageCtx.drawImage(world.canvas, drawX, drawY, drawW, drawH);
  stageCtx.restore();

  stageCtx.strokeStyle = "rgba(255,255,255,0.14)";
  stageCtx.lineWidth = 1;
  stageCtx.strokeRect(drawX + 0.5, drawY + 0.5, drawW - 1, drawH - 1);

  // Render incoming neighbor window seamlessly during Two-Finger Single-Window Swipe!
  if (state.carousel.active && state.carousel.neighborApp && Math.abs(shiftX) > 2) {
    const neighborCanvas = world.renderNeighborApp(state.carousel.neighborApp, nowMs);
    const gap = 18;
    const nx = state.carousel.direction > 0 ? drawX + drawW + gap : drawX - drawW - gap;
    stageCtx.drawImage(neighborCanvas, nx, drawY, drawW, drawH);
    stageCtx.strokeStyle = "rgba(96, 165, 250, 0.5)";
    stageCtx.lineWidth = 1.5;
    stageCtx.strokeRect(nx + 0.5, drawY + 0.5, drawW - 1, drawH - 1);
  }

  // 4. Sync Text Selection DOM Handles + Action Bar at 120Hz
  syncSelectionOverlay();

  // 5. Refresh live desktop thumbnail inside Dedicated AI Window when open
  if (state.aiWinOpen) {
    aiPipCtx.clearRect(0, 0, el.aiPipCanvas.width, el.aiPipCanvas.height);
    aiPipCtx.drawImage(world.canvas, 0, 0, el.aiPipCanvas.width, el.aiPipCanvas.height);
  }

  // 6. Mini-Map Radar
  const showMini = (state.camZoom > 1.07 || state.ai.running) && !state.carousel.active;
  el.minimapWrap.classList.toggle("hidden", !showMini);
  if (showMini) {
    const mw = 128;
    const mh = Math.max(48, Math.round((mw * world.height) / world.width));
    if (el.minimapCanvas.height !== mh) {
      el.minimapCanvas.height = mh;
      el.minimapCanvas.style.height = `${Math.round((96 * world.height) / world.width)}px`;
    }
    miniCtx.clearRect(0, 0, mw, mh);
    miniCtx.drawImage(world.canvas, 0, 0, mw, mh);

    const visW = vw / totalScale;
    const visH = vh / totalScale;
    const rx = ((state.camX - visW / 2) / world.width) * mw;
    const ry = ((state.camY - visH / 2) / world.height) * mh;
    const rw = (visW / world.width) * mw;
    const rh = (visH / world.height) * mh;
    miniCtx.strokeStyle = state.ai.running ? "#a78bfa" : "#60a5fa";
    miniCtx.lineWidth = 2;
    miniCtx.fillStyle = state.ai.running ? "rgba(139,92,246,0.22)" : "rgba(59,130,246,0.2)";
    miniCtx.fillRect(rx, ry, rw, rh);
    miniCtx.strokeRect(rx, ry, rw, rh);
    el.minimapLabel.textContent = `${state.camZoom.toFixed(1)}× · 复位`;
  }

  requestAnimationFrame(frameLoop);
}

// Boot
detectOrientation();
renderSubBar();
renderBottomDeck();
syncLandscapeButtons();
requestAnimationFrame(() => {
  syncStageAndSuperScreen(true);
  syncTopNavigation();
});
requestAnimationFrame(frameLoop);
