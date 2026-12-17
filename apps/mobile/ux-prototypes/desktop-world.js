// Shared interactive simulated Remote Desktop OS (Canvas 2D)
// Supports real-time dynamic viewport aspect-ratio matching (simulating SudoVDA Super-Screen):
//   - "native": 1600x900 fixed 16:9 traditional PC screen
//   - "super":  Adaptive High-DPI Mobile Super-Screen filling 100% of remaining viewport (Portrait OR Landscape!)
//   - "window": Single-Window Spotlight filling 100% of remaining viewport (with live carousel slide support!)

export const APP_ORDER = ["vscode", "rhino", "chat"];
export const APP_LABELS = {
  vscode: "VS Code",
  rhino: "Rhino 3D",
  chat: "导师微信",
};

export class DesktopWorld {
  constructor() {
    this.displayProfile = "super"; // "native" | "super" | "window"
    this.activeApp = "vscode"; // "vscode" | "rhino" | "chat"
    this.codeScrollY = 0;
    this.codeScrollX = 0;
    this.chatScrollY = 0;
    this.privacyShield = false;

    // Offscreen backing canvas for primary framebuffer
    this.canvas = document.createElement("canvas");
    this.ctx = this.canvas.getContext("2d");
    // Secondary canvas for 1:1 smooth single-window horizontal carousel swipe!
    this.neighborCanvas = document.createElement("canvas");
    this.neighborCtx = this.neighborCanvas.getContext("2d");

    this.width = 720;
    this.height = 840;
    this.canvas.width = this.width;
    this.canvas.height = this.height;
    this.neighborCanvas.width = this.width;
    this.neighborCanvas.height = this.height;

    // Live interactive application states
    this.tabs = [
      { id: "tab_tunnel", title: "tunnel.rs", active: true },
      { id: "tab_sidecar", title: "sidecar.rs", active: false },
      { id: "tab_touch", title: "touch.rs", active: false },
      { id: "tab_readme", title: "notes.md", active: false },
    ];
    this.bugFixed = false;
    this.testsRunning = false;
    this.testsPassed = false;
    this.terminalLines = [
      "$ cargo test -p fastdesk-core --lib",
      "running 14 tests ... 1 FAILED (tunnel::lan_switch_timeout)",
      "error[E042]: timeout_ms == 0 causes zero-budget stall",
    ];

    // Rhino 3D architectural model state
    this.rhinoAngle = 0.65;
    this.rhinoPitch = 0.42;
    this.rhinoLayers = { roof: true, glass: true, shadows: false };
    this.rhinoExporting = false;
    this.rhinoExportProgress = 0;
    this.rhinoExportDone = false;

    // Rich scrollable Mentor Chat messages
    this.chatMessages = [
      { from: "mentor", text: "俊潇，上次给你的 Rhino 屋面曲率建议有空试了吗？" },
      { from: "me", text: "试过了老师，把跨度参数调顺滑了很多，光影过渡也更自然。" },
      { from: "mentor", text: "不错！另外 FastDesk 手机端那个交互原型进展怎么样？" },
      { from: "me", text: "刚和 Xuange 对齐了融合版 C，加了微操垫和双指选窗。" },
      { from: "mentor", text: "今晚组会前把 Pavilion_v4 渲染图和最新测试结果发我一眼。" },
      { from: "me", text: "收到老师，我用手机连实验室台式机马上处理。" },
    ];
    this.chatDraft = "老师，Pavilion_v4 渲染图已导好，单测正在修";
    this.chatFocused = false;

    this.toastPopups = [
      { id: "pop_update", title: "系统更新就绪", sub: "点击 × 关闭提示" },
    ];

    // Simulated Sidecar UI Automation tree + live Window Bounds + Character-Exact Text Blocks
    this.targets = [];
    this.textBlocks = [];
    this.selection = null; // { blockId, startIdx, endIdx }
    this.customCodeEdits = {}; // lineNum -> edited string (for live Cut support!)
    this.clipboardText = "";
    this.windowBounds = {}; // { vscode: {x,y,w,h}, rhino: ..., chat: ... }
    this.pickerHighlightApp = null; // Highlighted window during 2-finger window picker

    // Remote cursor state
    this.cursor = { x: 360, y: 420, visible: true };
    this.aiCursor = { x: 360, y: 420, visible: false };
    this.focusBox = null;
    this.pointAnchor = null;
    this.clickRipples = [];
    this.snapTargetId = null;

    this.lastStageW = 369;
    this.lastStageH = 440;
    this.setDisplayProfile("super", 369, 440);
  }

  // Dynamically match SudoVDA virtual screen resolution to exact remaining stage aspect ratio!
  syncViewportAspect(stageW, stageH) {
    if (!stageW || !stageH || stageW < 60 || stageH < 60) return false;
    this.lastStageW = stageW;
    this.lastStageH = stageH;
    if (this.displayProfile === "native") return false;

    const aspect = stageW / stageH;
    let newW, newH;
    if (aspect >= 1.15) {
      // Landscape remaining stage -> crisp wide high-DPI canvas (zero side black bars!)
      newH = 680;
      newW = Math.round(Math.max(760, Math.min(1320, newH * aspect)));
    } else {
      // Portrait or near-square remaining stage -> safe min logical width 720px, zero side black bars!
      newW = 720;
      newH = Math.round(Math.max(540, Math.min(1320, newW / aspect)));
    }

    if (Math.abs(newW - this.width) < 10 && Math.abs(newH - this.height) < 10) {
      return false;
    }

    const rx = this.cursor.x / Math.max(this.width, 1);
    const ry = this.cursor.y / Math.max(this.height, 1);
    this.width = newW;
    this.height = newH;
    this.canvas.width = newW;
    this.canvas.height = newH;
    this.neighborCanvas.width = newW;
    this.neighborCanvas.height = newH;
    this.cursor.x = Math.min(Math.max(rx * newW, 24), newW - 24);
    this.cursor.y = Math.min(Math.max(ry * newH, 24), newH - 24);
    return true;
  }

  setDisplayProfile(profile, stageW = this.lastStageW, stageH = this.lastStageH) {
    this.displayProfile = profile;
    this.lastStageW = stageW;
    this.lastStageH = stageH;
    if (profile === "native") {
      this.width = 1600;
      this.height = 900;
      this.canvas.width = this.width;
      this.canvas.height = this.height;
      this.neighborCanvas.width = this.width;
      this.neighborCanvas.height = this.height;
    } else {
      this.syncViewportAspect(stageW, stageH);
    }
    this.cursor.x = Math.min(Math.max(this.cursor.x, 32), this.width - 32);
    this.cursor.y = Math.min(Math.max(this.cursor.y, 32), this.height - 32);
    this.render(performance.now());
  }

  resetDemoState() {
    this.tabs = [
      { id: "tab_tunnel", title: "tunnel.rs", active: true },
      { id: "tab_sidecar", title: "sidecar.rs", active: false },
      { id: "tab_touch", title: "touch.rs", active: false },
      { id: "tab_readme", title: "notes.md", active: false },
    ];
    this.bugFixed = false;
    this.testsRunning = false;
    this.testsPassed = false;
    this.codeScrollY = 0;
    this.codeScrollX = 0;
    this.chatScrollY = 0;
    this.customCodeEdits = {};
    this.selection = null;
    this.terminalLines = [
      "$ cargo test -p fastdesk-core --lib",
      "running 14 tests ... 1 FAILED (tunnel::lan_switch_timeout)",
      "error[E042]: timeout_ms == 0 causes zero-budget stall",
    ];
    this.rhinoLayers = { roof: true, glass: true, shadows: false };
    this.rhinoExporting = false;
    this.rhinoExportProgress = 0;
    this.rhinoExportDone = false;
    this.chatDraft = "老师，Pavilion_v4 渲染图已导好，单测正在修";
    this.chatMessages = [
      { from: "mentor", text: "俊潇，上次给你的 Rhino 屋面曲率建议有空试了吗？" },
      { from: "me", text: "试过了老师，把跨度参数调顺滑了很多，光影过渡也更自然。" },
      { from: "mentor", text: "不错！另外 FastDesk 手机端那个交互原型进展怎么样？" },
      { from: "me", text: "刚和 Xuange 对齐了融合版 C，加了微操垫和双指选窗。" },
      { from: "mentor", text: "今晚组会前把 Pavilion_v4 渲染图和最新测试结果发我一眼。" },
      { from: "me", text: "收到老师，我用手机连实验室台式机马上处理。" },
    ];
    this.toastPopups = [{ id: "pop_update", title: "系统更新就绪", sub: "点击 × 关闭提示" }];
  }

  addRipple(x, y, color = "#60a5fa") {
    this.clickRipples.push({ x, y, r: 4, alpha: 0.95, color });
  }

  getTarget(id) {
    return this.targets.find((t) => t.id === id) || null;
  }

  findNearestTarget(x, y, maxDist = 44) {
    let best = null;
    let bestScore = Infinity;
    for (const t of this.targets) {
      if (t.kind === "canvas") continue;
      const cx = t.x + t.w * 0.5;
      const cy = t.y + t.h * 0.5;
      const dx = Math.max(t.x - x, 0, x - (t.x + t.w));
      const dy = Math.max(t.y - y, 0, y - (t.y + t.h));
      const edgeDist = Math.hypot(dx, dy);
      if (edgeDist <= maxDist) {
        const centerDist = Math.hypot(cx - x, cy - y);
        const score = edgeDist * 1.4 + centerDist * 0.12 - (t.small ? 6 : 0);
        if (score < bestScore) {
          bestScore = score;
          best = t;
        }
      }
    }
    return best;
  }

  hitTest(x, y) {
    for (let i = this.targets.length - 1; i >= 0; i--) {
      const t = this.targets[i];
      if (x >= t.x && x <= t.x + t.w && y >= t.y && y <= t.y + t.h) {
        return t;
      }
    }
    return null;
  }

  clickAt(x, y) {
    this.cursor.x = x;
    this.cursor.y = y;
    this.addRipple(x, y, "#60a5fa");
    const target = this.hitTest(x, y);
    if (!target) {
      this.chatFocused = false;
      return { hit: null, message: "点击了空白桌面" };
    }
    return this.triggerTarget(target);
  }

  triggerTarget(target) {
    if (!target) return { hit: null, message: "" };

    if (target.id.startsWith("close_tab_")) {
      const tabId = target.id.replace("close_tab_", "");
      if (this.tabs.length > 1) {
        this.tabs = this.tabs.filter((t) => t.id !== tabId);
        if (!this.tabs.some((t) => t.active) && this.tabs[0]) this.tabs[0].active = true;
        return { hit: target, message: `精准关闭标签 ${target.meta || ""}` };
      }
      return { hit: target, message: "保留最后一个标签" };
    }

    if (target.id.startsWith("select_tab_")) {
      const tabId = target.id.replace("select_tab_", "");
      this.tabs.forEach((t) => (t.active = t.id === tabId));
      this.activeApp = "vscode";
      return { hit: target, message: `切换到文件 ${target.meta || ""}` };
    }

    switch (target.id) {
      case "vscode_fix_line":
        this.activeApp = "vscode";
        this.bugFixed = true;
        this.terminalLines = [
          "$ // 已将 line 42 修改为 timeout_ms: 250",
          "$ 等待运行单测验证...",
        ];
        return { hit: target, message: "已修复第 42 行超时参数" };

      case "vscode_run_tests":
        this.activeApp = "vscode";
        this.testsRunning = true;
        this.testsPassed = false;
        this.terminalLines = ["$ cargo test -p fastdesk-core --lib", "Compiling fastdesk-core v0.3.12 ..."];
        setTimeout(() => {
          this.testsRunning = false;
          if (this.bugFixed) {
            this.testsPassed = true;
            this.terminalLines = [
              "$ cargo test -p fastdesk-core --lib",
              "test tunnel::lan_switch_timeout ... ok (1.2 ms)",
              "test result: ok. 14 passed; 0 failed ✓",
            ];
          } else {
            this.terminalLines = [
              "$ cargo test -p fastdesk-core --lib",
              "FAILED: tunnel::lan_switch_timeout (line 42 仍为 0)",
              "提示：点击第 42 行红色报错先修复",
            ];
          }
        }, 700);
        return { hit: target, message: "正在运行单元测试..." };

      case "rhino_layer_roof":
        this.activeApp = "rhino";
        this.rhinoLayers.roof = !this.rhinoLayers.roof;
        return { hit: target, message: `屋面曲面图层：${this.rhinoLayers.roof ? "显示" : "隐藏"}` };

      case "rhino_layer_glass":
        this.activeApp = "rhino";
        this.rhinoLayers.glass = !this.rhinoLayers.glass;
        return { hit: target, message: `玻璃幕墙图层：${this.rhinoLayers.glass ? "显示" : "隐藏"}` };

      case "rhino_layer_shadows":
        this.activeApp = "rhino";
        this.rhinoLayers.shadows = !this.rhinoLayers.shadows;
        return { hit: target, message: `光追阴影：${this.rhinoLayers.shadows ? "开启" : "关闭"}` };

      case "rhino_export":
        this.activeApp = "rhino";
        if (!this.rhinoExporting) {
          this.rhinoExporting = true;
          this.rhinoExportProgress = 0.08;
          this.rhinoExportDone = false;
        }
        return { hit: target, message: "开始导出 4K 渲染图 Pavilion_v4.png" };

      case "chat_input":
        this.activeApp = "chat";
        this.chatFocused = true;
        return { hit: target, openInput: false, message: "已定位输入框（双击可选字，点 ⌨️ 才弹键盘）" };

      case "chat_send":
        this.activeApp = "chat";
        if (this.chatDraft.trim()) {
          this.chatMessages.push({ from: "me", text: this.chatDraft.trim().replace(/\n+/g, " / ") });
          this.chatDraft = "";
          this.chatFocused = false;
          this.chatScrollY = 0; // Snap to newest message
          return { hit: target, message: "消息已发送给导师" };
        }
        return { hit: target, openInput: false, message: "输入框为空（点 ⌨️ 可输入内容）" };

      case "close_pop_update":
        this.toastPopups = [];
        return { hit: target, message: "精准点中 18px 关闭按钮！" };

      case "task_vscode":
        this.activeApp = "vscode";
        return { hit: target, message: "切换到 VS Code" };

      case "task_rhino":
        this.activeApp = "rhino";
        return { hit: target, message: "切换到 Rhino 3D" };

      case "task_chat":
        this.activeApp = "chat";
        return { hit: target, message: "切换到 导师微信" };

      default:
        if (target.app) this.activeApp = target.app;
        return { hit: target, message: `点击了 ${target.label}` };
    }
  }

  insertText(text) {
    if (this.activeApp === "vscode" && !this.chatFocused) {
      const base =
        this.customCodeEdits[42] !== undefined
          ? this.customCodeEdits[42]
          : this.bugFixed
            ? "    timeout_ms: 250, // ✓ 已修复：热切换保持 0 黑屏且不卡死"
            : "    timeout_ms: 0,   // ⚠ 报错：零超时导致局域网切换卡死";
      this.customCodeEdits[42] = base + text.replace(/\n/g, " ");
      return "已注入到 VS Code 第 42 行";
    }
    this.activeApp = "chat";
    this.chatFocused = true;
    this.chatDraft = this.chatDraft ? this.chatDraft + text : text;
    return "已注入到微信输入框";
  }

  remoteBackspace() {
    // If text is currently selected, delete selected text directly!
    if (this.selection) {
      const deleted = this.cutSelection();
      return deleted ? `已删除选中：“${deleted.slice(0, 10)}”` : "";
    }
    if (this.activeApp === "vscode" && !this.chatFocused) {
      const base =
        this.customCodeEdits[42] !== undefined
          ? this.customCodeEdits[42]
          : this.bugFixed
            ? "    timeout_ms: 250, // ✓ 已修复：热切换保持 0 黑屏且不卡死"
            : "    timeout_ms: 0,   // ⚠ 报错：零超时导致局域网切换卡死";
      if (!base.length) return "VS Code 当前行已空";
      const chars = Array.from(base);
      const removed = chars.pop();
      this.customCodeEdits[42] = chars.join("");
      return `远端删字：⌫ ${removed}`;
    }
    if (!this.chatDraft.length) return "电脑输入框已清空";
    const chars = Array.from(this.chatDraft);
    const removed = chars.pop();
    this.chatDraft = chars.join("");
    this.chatFocused = true;
    return `远端删字：⌫ ${removed === "\n" ? "换行" : removed}`;
  }

  remoteNewline() {
    if (this.activeApp === "chat" || this.chatFocused) {
      this.chatFocused = true;
      this.chatDraft += "\n";
      return "已在远端输入框换行 ↵";
    }
    return "已向远端发送 Enter ↵";
  }

  orbitRhino(dx, dy) {
    this.rhinoAngle += dx * 0.012;
    this.rhinoPitch = Math.max(0.12, Math.min(1.15, this.rhinoPitch + dy * 0.008));
  }

  scrollVertical(dy) {
    if (this.activeApp === "rhino") {
      this.rhinoPitch = Math.max(0.12, Math.min(1.15, this.rhinoPitch + dy * 0.006));
      return "Rhino 俯仰视角";
    }
    if (this.activeApp === "chat") {
      this.chatScrollY = Math.max(0, Math.min(220, this.chatScrollY - dy * 1.1));
      return "聊天记录滚动";
    }
    this.codeScrollY = Math.max(0, Math.min(280, this.codeScrollY + dy * 1.15));
    return "代码上下滚动";
  }

  scrollHorizontal(dx) {
    if (this.activeApp === "rhino") {
      this.rhinoAngle += dx * 0.016;
      return "Rhino 水平旋转";
    }
    this.codeScrollX = Math.max(0, Math.min(340, this.codeScrollX + dx * 1.3));
    return "代码左右平移";
  }

  register(id, label, app, kind, x, y, w, h, extra = {}) {
    if (this._suppressRegister) return;
    this.targets.push({ id, label, app, kind, x, y, w, h, ...extra });
  }

  registerTextBlock(ctx, id, app, label, text, x, topY, height, font, clipRect = null) {
    if (this._suppressRegister || !text || !text.length) return;
    ctx.save();
    ctx.font = font;
    const offsets = new Array(text.length + 1);
    offsets[0] = 0;
    for (let i = 1; i <= text.length; i++) {
      offsets[i] = ctx.measureText(text.slice(0, i)).width;
    }
    ctx.restore();
    const w = offsets[text.length];
    this.textBlocks.push({
      id,
      app,
      label,
      text,
      x,
      y: topY,
      w,
      h: height,
      offsets,
      clipRect,
    });
  }

  getTextBlock(id) {
    return this.textBlocks.find((b) => b.id === id) || null;
  }

  charIndexAtX(block, rx) {
    const rel = rx - block.x;
    if (rel <= 0) return 0;
    const offsets = block.offsets;
    if (rel >= offsets[offsets.length - 1]) return block.text.length;
    let bestIdx = 0;
    let bestDist = Infinity;
    for (let i = 0; i < offsets.length; i++) {
      const d = Math.abs(offsets[i] - rel);
      if (d < bestDist) {
        bestDist = d;
        bestIdx = i;
      }
    }
    return bestIdx;
  }

  selectWordAt(rx, ry) {
    if (!this.textBlocks.length) return null;
    // Prefer block directly containing (rx, ry), else nearest block within generous tolerance
    let best = null;
    let bestDist = Infinity;
    for (const b of this.textBlocks) {
      if (b.clipRect) {
        if (b.y + b.h < b.clipRect.y || b.y > b.clipRect.y + b.clipRect.h) continue;
      }
      const dx = Math.max(b.x - rx, 0, rx - (b.x + b.w));
      const dy = Math.max(b.y - ry, 0, ry - (b.y + b.h));
      const dist = Math.hypot(dx, dy * 1.6);
      if (dist < bestDist) {
        bestDist = dist;
        best = b;
      }
    }
    if (!best) return null;

    // Locate clicked character index and expand to natural word / semantic token
    const idx = Math.min(Math.max(0, this.charIndexAtX(best, rx)), Math.max(0, best.text.length - 1));
    const txt = best.text;
    let s = idx;
    let e = Math.min(txt.length, idx + 1);

    const isAsciiWord = (ch) => /[A-Za-z0-9_.:/-]/.test(ch);
    const isSpace = (ch) => /\s/.test(ch);

    if (isAsciiWord(txt[idx])) {
      while (s > 0 && isAsciiWord(txt[s - 1])) s--;
      while (e < txt.length && isAsciiWord(txt[e])) e++;
    } else if (!isSpace(txt[idx])) {
      // Chinese / punctuation phrase: select a comfortable 4-8 char chunk around cursor
      s = Math.max(0, idx - 2);
      e = Math.min(txt.length, idx + 4);
      while (s > 0 && !/[\s，。！？、；：（）()\/]/.test(txt[s - 1]) && idx - s < 5) s--;
      while (e < txt.length && !/[\s，。！？、；：（）()\/]/.test(txt[e]) && e - idx < 6) e++;
    } else {
      // Clicked whitespace: select trimmed non-empty span
      s = txt.search(/\S/);
      if (s < 0) s = 0;
      e = Math.min(txt.length, s + Math.min(14, txt.length - s));
    }

    if (e <= s) e = Math.min(txt.length, s + 1);
    this.selection = { blockId: best.id, startIdx: s, endIdx: e };
    return this.getSelectionMetrics();
  }

  updateSelectionHandle(which, rx) {
    if (!this.selection) return null;
    const block = this.getTextBlock(this.selection.blockId);
    if (!block) return null;
    const idx = this.charIndexAtX(block, rx);
    let { startIdx, endIdx } = this.selection;
    if (which === "start") {
      if (idx < endIdx) {
        startIdx = idx;
      } else {
        startIdx = Math.max(0, endIdx - 1);
      }
    } else {
      if (idx > startIdx) {
        endIdx = idx;
      } else {
        endIdx = Math.min(block.text.length, startIdx + 1);
      }
    }
    const changed = startIdx !== this.selection.startIdx || endIdx !== this.selection.endIdx;
    this.selection.startIdx = startIdx;
    this.selection.endIdx = endIdx;
    return { changed, metrics: this.getSelectionMetrics() };
  }

  selectAllInSelection() {
    if (!this.selection) return null;
    const block = this.getTextBlock(this.selection.blockId);
    if (!block) return null;
    this.selection.startIdx = 0;
    this.selection.endIdx = block.text.length;
    return this.getSelectionMetrics();
  }

  cutSelection() {
    const m = this.getSelectionMetrics();
    if (!m) return null;
    this.clipboardText = m.text;
    const b = m.block;
    const nextText = b.text.slice(0, this.selection.startIdx) + b.text.slice(this.selection.endIdx);

    if (b.id.startsWith("code_line_")) {
      const lineNum = Number(b.id.replace("code_line_", ""));
      this.customCodeEdits[lineNum] = nextText;
    } else if (b.id === "chat_draft_text") {
      this.chatDraft = nextText;
    } else if (b.id.startsWith("chat_msg_")) {
      const msgIdx = Number(b.id.replace("chat_msg_", ""));
      if (this.chatMessages[msgIdx]) {
        this.chatMessages[msgIdx].text = nextText || "（已剪切）";
      }
    } else if (b.id.startsWith("term_line_")) {
      const tIdx = Number(b.id.replace("term_line_", ""));
      if (this.terminalLines[tIdx]) {
        this.terminalLines[tIdx] = nextText || "$ ";
      }
    }
    this.selection = null;
    return m.text;
  }

  copySelection() {
    const m = this.getSelectionMetrics();
    if (!m) return null;
    this.clipboardText = m.text;
    return m.text;
  }

  clearSelection() {
    this.selection = null;
  }

  getSelectionMetrics() {
    if (!this.selection) return null;
    const block = this.getTextBlock(this.selection.blockId);
    if (!block) return null;
    const s = Math.max(0, Math.min(this.selection.startIdx, block.text.length - 1));
    const e = Math.max(s + 1, Math.min(this.selection.endIdx, block.text.length));
    const rawStartX = block.x + block.offsets[s];
    const rawEndX = block.x + block.offsets[e];
    let startX = rawStartX;
    let endX = rawEndX;
    if (block.clipRect) {
      startX = Math.max(block.clipRect.x, Math.min(block.clipRect.x + block.clipRect.w, rawStartX));
      endX = Math.max(startX + 4, Math.min(block.clipRect.x + block.clipRect.w, rawEndX));
    }
    return {
      block,
      text: block.text.slice(s, e),
      startIdx: s,
      endIdx: e,
      x: startX,
      y: block.y,
      w: Math.max(8, endX - startX),
      h: block.h,
      startX,
      endX,
      topY: block.y,
      bottomY: block.y + block.h,
    };
  }

  drawWallpaper(ctx, W, H) {
    const bg = ctx.createLinearGradient(0, 0, W, H);
    bg.addColorStop(0, "#0b1326");
    bg.addColorStop(0.5, "#111b35");
    bg.addColorStop(1, "#090f1f");
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, W, H);

    const rad = ctx.createRadialGradient(W * 0.55, H * 0.42, 20, W * 0.55, H * 0.42, Math.max(W, H) * 0.55);
    rad.addColorStop(0, "rgba(59, 130, 246, 0.24)");
    rad.addColorStop(0.5, "rgba(99, 102, 241, 0.09)");
    rad.addColorStop(1, "rgba(0, 0, 0, 0)");
    ctx.fillStyle = rad;
    ctx.fillRect(0, 0, W, H);
  }

  // Render an arbitrary single app into neighborCanvas for smooth 1:1 horizontal swipe transition!
  renderNeighborApp(appId, nowMs) {
    const ctx = this.neighborCtx;
    const W = this.width;
    const H = this.height;
    this._suppressRegister = true;
    this.drawWallpaper(ctx, W, H);
    const scale = W > H ? 1.26 : 1.38;
    if (appId === "vscode") {
      this.drawVSCode(ctx, 12, 12, W - 24, H - 24, scale, nowMs);
    } else if (appId === "rhino") {
      this.drawRhino(ctx, 12, 12, W - 24, H - 24, scale, nowMs);
    } else {
      this.drawChat(ctx, 12, 12, W - 24, H - 24, scale, nowMs);
    }
    this._suppressRegister = false;
    return this.neighborCanvas;
  }

  render(nowMs) {
    const ctx = this.ctx;
    const W = this.width;
    const H = this.height;
    this.targets = [];
    this.textBlocks = [];
    this.windowBounds = {};
    this._suppressRegister = false;

    // Advance Rhino animation & export progress
    this.rhinoAngle += 0.004;
    if (this.rhinoExporting) {
      this.rhinoExportProgress = Math.min(1, this.rhinoExportProgress + 0.015);
      if (this.rhinoExportProgress >= 1) {
        this.rhinoExporting = false;
        this.rhinoExportDone = true;
      }
    }

    this.drawWallpaper(ctx, W, H);

    if (this.displayProfile === "native") {
      this.renderNativeDesktop(ctx, W, H, nowMs);
    } else if (this.displayProfile === "super") {
      this.renderSuperScreen(ctx, W, H, nowMs);
    } else {
      this.renderSingleWindow(ctx, W, H, nowMs);
    }

    // Two-Finger Window Picker Spotlight Overlay (Windows 11 Task-View feel!)
    if (this.pickerHighlightApp) {
      const b = this.windowBounds[this.pickerHighlightApp];
      ctx.save();
      if (b) {
        // Dim everything OUTSIDE the selected window rectangle
        ctx.fillStyle = "rgba(4, 7, 15, 0.52)";
        ctx.beginPath();
        ctx.rect(0, 0, W, H);
        ctx.rect(b.x, b.y, b.w, b.h);
        ctx.fill("evenodd");

        // Bright glowing selection frame + corner brackets
        const pad = 4;
        this.roundRect(ctx, b.x - pad, b.y - pad, b.w + pad * 2, b.h + pad * 2, 16);
        ctx.lineWidth = this.displayProfile === "native" ? 6 : 4.5;
        ctx.strokeStyle = "#38bdf8";
        ctx.shadowColor = "#3b82f6";
        ctx.shadowBlur = 26;
        ctx.stroke();

        // Floating pill label at top center of selected window
        const badgeText = `松手进入单窗 · ${APP_LABELS[this.pickerHighlightApp]}`;
        const fs = this.displayProfile === "native" ? 22 : 18;
        ctx.shadowBlur = 0;
        ctx.font = `700 ${fs}px sans-serif`;
        const tw = ctx.measureText(badgeText).width + 28;
        const bh = fs + 18;
        const bx = b.x + (b.w - tw) * 0.5;
        const by = Math.max(12, b.y + 14);
        this.roundRect(ctx, bx, by, tw, bh, 999);
        ctx.fillStyle = "rgba(37, 99, 235, 0.94)";
        ctx.fill();
        ctx.fillStyle = "#ffffff";
        ctx.textAlign = "center";
        ctx.fillText(badgeText, bx + tw * 0.5, by + bh * 0.68);
        ctx.textAlign = "left";
      } else {
        // Window is currently off-screen in stacked super-screen -> centered spotlight preview banner
        ctx.fillStyle = "rgba(4, 7, 15, 0.6)";
        ctx.fillRect(0, 0, W, H);
        const bw = Math.min(420, W - 48);
        const bh = 110;
        const bx = (W - bw) / 2;
        const by = (H - bh) / 2;
        this.roundRect(ctx, bx, by, bw, bh, 20);
        ctx.fillStyle = "rgba(18, 27, 48, 0.96)";
        ctx.fill();
        ctx.lineWidth = 4;
        ctx.strokeStyle = "#38bdf8";
        ctx.stroke();
        ctx.fillStyle = "#fff";
        ctx.font = "700 24px sans-serif";
        ctx.textAlign = "center";
        ctx.fillText(`松手切入单窗 · ${APP_LABELS[this.pickerHighlightApp]}`, W / 2, by + 52);
        ctx.fillStyle = "#93c5fd";
        ctx.font = "500 16px sans-serif";
        ctx.fillText("（后台运行中 · 释放即全屏聚焦）", W / 2, by + 84);
        ctx.textAlign = "left";
      }
      ctx.restore();
    }

    // Draw click ripples
    for (let i = this.clickRipples.length - 1; i >= 0; i--) {
      const rp = this.clickRipples[i];
      rp.r += 2.2;
      rp.alpha -= 0.045;
      if (rp.alpha <= 0) {
        this.clickRipples.splice(i, 1);
        continue;
      }
      ctx.save();
      ctx.beginPath();
      ctx.arc(rp.x, rp.y, rp.r, 0, Math.PI * 2);
      ctx.strokeStyle = rp.color;
      ctx.globalAlpha = rp.alpha;
      ctx.lineWidth = this.displayProfile === "native" ? 3 : 2.2;
      ctx.stroke();
      ctx.restore();
    }

    // Draw Mode C Point-and-Speak spatial anchor
    if (this.pointAnchor) {
      const age = (nowMs - this.pointAnchor.ts) / 1000;
      const pulse = 1 + Math.sin(age * 6) * 0.14;
      ctx.save();
      ctx.beginPath();
      ctx.arc(this.pointAnchor.x, this.pointAnchor.y, 18 * pulse, 0, Math.PI * 2);
      ctx.fillStyle = "rgba(59, 130, 246, 0.22)";
      ctx.fill();
      ctx.lineWidth = 2.5;
      ctx.strokeStyle = "#60a5fa";
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(this.pointAnchor.x, this.pointAnchor.y, 5, 0, Math.PI * 2);
      ctx.fillStyle = "#fff";
      ctx.fill();
      ctx.restore();
    }

    // Draw AI Focus Bounding Box
    if (this.focusBox) {
      const fb = this.focusBox;
      ctx.save();
      const pad = 8;
      this.roundRect(ctx, fb.x - pad, fb.y - pad, fb.w + pad * 2, fb.h + pad * 2, 12);
      ctx.fillStyle = "rgba(99, 102, 241, 0.14)";
      ctx.fill();
      ctx.lineWidth = this.displayProfile === "native" ? 3.5 : 2.5;
      ctx.strokeStyle = fb.color || "#818cf8";
      ctx.shadowColor = fb.color || "#818cf8";
      ctx.shadowBlur = 16;
      ctx.stroke();
      ctx.restore();
    }

    // Draw Text Selection Highlight Rectangle (Crisp cobalt selection over exact substring!)
    if (this.selection) {
      const m = this.getSelectionMetrics();
      if (m) {
        ctx.save();
        this.roundRect(ctx, m.x - 2, m.y - 1, m.w + 4, m.h + 2, 5);
        ctx.fillStyle = "rgba(56, 189, 248, 0.34)";
        ctx.fill();
        ctx.strokeStyle = "rgba(125, 211, 252, 0.92)";
        ctx.lineWidth = this.displayProfile === "native" ? 2 : 1.6;
        ctx.stroke();
        ctx.restore();
      }
    }

    // Draw Magnetic Snap Highlight Ring
    if (this.snapTargetId) {
      const st = this.getTarget(this.snapTargetId);
      if (st) {
        ctx.save();
        this.roundRect(ctx, st.x - 3, st.y - 3, st.w + 6, st.h + 6, 8);
        ctx.strokeStyle = "rgba(96, 165, 250, 0.95)";
        ctx.lineWidth = this.displayProfile === "native" ? 2.5 : 2;
        ctx.fillStyle = "rgba(59, 130, 246, 0.18)";
        ctx.fill();
        ctx.stroke();
        ctx.restore();
      }
    }

    // Privacy shield subtle badge on desktop corner if toggled
    if (this.privacyShield) {
      ctx.save();
      const pw = 188;
      const ph = 28;
      this.roundRect(ctx, W - pw - 14, 10, pw, ph, 999);
      ctx.fillStyle = "rgba(16, 185, 129, 0.24)";
      ctx.fill();
      ctx.strokeStyle = "rgba(52, 211, 153, 0.7)";
      ctx.lineWidth = 1.2;
      ctx.stroke();
      ctx.fillStyle = "#a7f3d0";
      ctx.font = "600 13px sans-serif";
      ctx.fillText("🛡️ 主机物理屏已黑幕防窥", W - pw - 2, 29);
      ctx.restore();
    }

    // Draw AI Cursor or Remote User Cursor
    if (this.aiCursor.visible) {
      this.drawCursor(ctx, this.aiCursor.x, this.aiCursor.y, true);
    } else if (this.cursor.visible && !this.pickerHighlightApp) {
      this.drawCursor(ctx, this.cursor.x, this.cursor.y, false);
    }
  }

  // Layout 1: Traditional 1600x900 16:9 Windows Desktop
  renderNativeDesktop(ctx, W, H, nowMs) {
    this.windowBounds.vscode = { x: 28, y: 28, w: 760, h: 770 };
    this.windowBounds.rhino = { x: 812, y: 28, w: 760, h: 440 };
    this.windowBounds.chat = { x: 812, y: 488, w: 760, h: 260 };

    this.drawVSCode(ctx, 28, 28, 760, 770, 1.0, nowMs);
    this.drawRhino(ctx, 812, 28, 760, 440, 1.0, nowMs);
    this.drawChat(ctx, 812, 488, 760, 260, 1.0, nowMs);

    if (this.toastPopups.length > 0) {
      const px = W - 296;
      const py = 762;
      ctx.save();
      this.roundRect(ctx, px, py, 272, 74, 12);
      ctx.fillStyle = "rgba(22, 27, 42, 0.96)";
      ctx.fill();
      ctx.strokeStyle = "rgba(255,255,255,0.22)";
      ctx.lineWidth = 1;
      ctx.stroke();

      ctx.fillStyle = "#f8fafc";
      ctx.font = "600 13px sans-serif";
      ctx.fillText(this.toastPopups[0].title, px + 14, py + 28);
      ctx.fillStyle = "#94a3b8";
      ctx.font = "12px sans-serif";
      ctx.fillText(this.toastPopups[0].sub, px + 14, py + 50);

      const cx = px + 246;
      const cy = py + 10;
      ctx.fillStyle = "rgba(255,255,255,0.12)";
      this.roundRect(ctx, cx, cy, 18, 18, 4);
      ctx.fill();
      ctx.fillStyle = "#e2e8f0";
      ctx.font = "700 12px sans-serif";
      ctx.fillText("×", cx + 5, cy + 13);
      this.register("close_pop_update", "关闭弹窗 ×", "sys", "close", cx, cy, 18, 18, { small: true });
      ctx.restore();
    }

    this.drawTaskbar(ctx, W, H, 1.0);
  }

  // Layout 2: Dynamic Aspect-Ratio Adaptive Mobile Super-Screen (Portrait OR Landscape!)
  renderSuperScreen(ctx, W, H, nowMs) {
    const isWide = W / H >= 1.15;
    const tbScale = isWide ? 1.05 : 1.2;
    const tbH = 44 * tbScale;

    if (isWide) {
      // Landscape Super-Screen: High-DPI 2-Column Adaptive Workspace (Zero black bars!)
      const pad = 12;
      const topH = 38;
      ctx.fillStyle = "rgba(12, 16, 28, 0.85)";
      ctx.fillRect(0, 0, W, topH);
      ctx.fillStyle = "#93c5fd";
      ctx.font = "700 15px sans-serif";
      ctx.fillText(`超级屏 · 实时适配 ${W}×${H} (200% DPI)`, 16, 24);

      const bodyY = topH + 10;
      const bodyH = H - bodyY - tbH - 10;
      const leftW = Math.round((W - pad * 3) * 0.58);
      const rightW = W - pad * 3 - leftW;
      const rightX = pad * 2 + leftW;
      const rTopH = Math.round(bodyH * 0.52);
      const rBotH = bodyH - rTopH - 10;

      this.windowBounds.vscode = { x: pad, y: bodyY, w: leftW, h: bodyH };
      this.windowBounds.rhino = { x: rightX, y: bodyY, w: rightW, h: rTopH };
      this.windowBounds.chat = { x: rightX, y: bodyY + rTopH + 10, w: rightW, h: rBotH };

      this.drawVSCode(ctx, pad, bodyY, leftW, bodyH, 1.08, nowMs);
      this.drawRhino(ctx, rightX, bodyY, rightW, rTopH, 1.0, nowMs);
      this.drawChat(ctx, rightX, bodyY + rTopH + 10, rightW, rBotH, 1.04, nowMs);
      this.drawTaskbar(ctx, W, H, tbScale);
      return;
    }

    // Portrait / Near-Square Dynamic Super-Screen (Adapts seamlessly as Micro-Pad resizes!)
    const headerH = 40;
    ctx.fillStyle = "rgba(12, 16, 28, 0.9)";
    ctx.fillRect(0, 0, W, headerH);
    ctx.fillStyle = "#93c5fd";
    ctx.font = "700 16px sans-serif";
    ctx.fillText(`超级屏 · 动态适配 ${W}×${H} (225% DPI)`, 16, 26);

    const availY = headerH + 10;
    const availH = H - availY - tbH - 10;
    const pad = 14;

    if (availH < 560) {
      // Compact vertical space (Micro-Pad expanded tall!): Show top-left & top-right or 2-row balanced so zero crowding!
      const topH = Math.round(availH * 0.62);
      const botH = availH - topH - 10;
      const primary = this.activeApp;
      const secondary = primary === "chat" ? "rhino" : "chat";

      this.windowBounds[primary] = { x: pad, y: availY, w: W - pad * 2, h: topH };
      this.windowBounds[secondary] = { x: pad, y: availY + topH + 10, w: W - pad * 2, h: botH };
      this.drawAppById(ctx, primary, pad, availY, W - pad * 2, topH, 1.18, nowMs);
      this.drawAppById(ctx, secondary, pad, availY + topH + 10, W - pad * 2, botH, 1.12, nowMs);
    } else {
      // Generous portrait space: Show active main window + split bottom preview of the OTHER two windows so ALL 3 are visible & selectable!
      const topH = Math.round(availH * 0.57);
      const botY = availY + topH + 10;
      const botH = availH - topH - 10;
      const primary = this.activeApp;
      const others = APP_ORDER.filter((id) => id !== primary);
      const halfW = Math.round((W - pad * 3) / 2);

      this.windowBounds[primary] = { x: pad, y: availY, w: W - pad * 2, h: topH };
      this.windowBounds[others[0]] = { x: pad, y: botY, w: halfW, h: botH };
      this.windowBounds[others[1]] = { x: pad * 2 + halfW, y: botY, w: W - pad * 3 - halfW, h: botH };

      this.drawAppById(ctx, primary, pad, availY, W - pad * 2, topH, 1.28, nowMs);
      this.drawAppById(ctx, others[0], pad, botY, halfW, botH, 0.92, nowMs);
      this.drawAppById(ctx, others[1], pad * 2 + halfW, botY, W - pad * 3 - halfW, botH, 0.92, nowMs);
    }

    this.drawTaskbar(ctx, W, H, tbScale);
  }

  // Layout 3: Single-Window Spotlight (100% canvas dedicated to active app)
  renderSingleWindow(ctx, W, H, nowMs) {
    const scale = W > H ? 1.26 : 1.38;
    const rect = { x: 12, y: 12, w: W - 24, h: H - 24 };
    this.windowBounds[this.activeApp] = rect;
    this.drawAppById(ctx, this.activeApp, rect.x, rect.y, rect.w, rect.h, scale, nowMs);
  }

  drawAppById(ctx, appId, x, y, w, h, s, nowMs) {
    if (appId === "vscode") this.drawVSCode(ctx, x, y, w, h, s, nowMs);
    else if (appId === "rhino") this.drawRhino(ctx, x, y, w, h, s, nowMs);
    else this.drawChat(ctx, x, y, w, h, s, nowMs);
  }

  drawVSCode(ctx, x, y, w, h, s, nowMs) {
    ctx.save();
    this.roundRect(ctx, x, y, w, h, 14);
    ctx.fillStyle = "#141923";
    ctx.fill();
    ctx.strokeStyle = this.activeApp === "vscode" ? "rgba(96, 165, 250, 0.58)" : "rgba(255,255,255,0.14)";
    ctx.lineWidth = 1.5;
    ctx.stroke();
    ctx.clip();

    const th = 34 * s;
    ctx.fillStyle = "#1c2333";
    ctx.fillRect(x, y, w, th);
    const dots = ["#ef4444", "#f59e0b", "#22c55e"];
    dots.forEach((c, idx) => {
      ctx.beginPath();
      ctx.arc(x + 16 * s + idx * 14 * s, y + th / 2, 4.5 * s, 0, Math.PI * 2);
      ctx.fillStyle = c;
      ctx.fill();
    });
    ctx.fillStyle = "#cbd5e1";
    ctx.font = `600 ${12.5 * s}px sans-serif`;
    ctx.fillText("VS Code — FastDesk", x + 60 * s, y + th * 0.64);

    const runW = Math.min(86 * s, w * 0.28);
    const runH = 22 * s;
    const runX = x + w - runW - 10 * s;
    const runY = y + (th - runH) / 2;
    this.roundRect(ctx, runX, runY, runW, runH, 6 * s);
    ctx.fillStyle = this.testsRunning ? "#d97706" : this.testsPassed ? "#16a34a" : "#2563eb";
    ctx.fill();
    ctx.fillStyle = "#fff";
    ctx.font = `700 ${11 * s}px sans-serif`;
    ctx.textAlign = "center";
    ctx.fillText(this.testsRunning ? "运行中" : this.testsPassed ? "✓ 通过" : "▶ 单测", runX + runW / 2, runY + runH * 0.68);
    ctx.textAlign = "left";
    this.register("vscode_run_tests", "运行单测 ▶", "vscode", "button", runX, runY, runW, runH, { small: s <= 1.05 });

    const tabH = 30 * s;
    const tabY = y + th;
    ctx.fillStyle = "#111622";
    ctx.fillRect(x, tabY, w, tabH);
    let curX = x + 6 * s;
    for (const tab of this.tabs) {
      const tabW = Math.min(138 * s, (w - 16 * s) / Math.max(this.tabs.length, 1));
      ctx.fillStyle = tab.active ? "#182032" : "transparent";
      ctx.fillRect(curX, tabY, tabW, tabH);
      if (tab.active) {
        ctx.fillStyle = "#3b82f6";
        ctx.fillRect(curX, tabY, tabW, 2.5 * s);
      }
      ctx.fillStyle = tab.active ? "#f8fafc" : "#94a3b8";
      ctx.font = `500 ${11.5 * s}px monospace`;
      ctx.fillText(tab.title, curX + 8 * s, tabY + tabH * 0.65);
      this.register(`select_tab_${tab.id}`, `标签 ${tab.title}`, "vscode", "tab", curX, tabY, Math.max(12, tabW - 22 * s), tabH, { meta: tab.title });

      const closeSize = 16 * s;
      const closeX = curX + tabW - closeSize - 4 * s;
      const closeY = tabY + (tabH - closeSize) / 2;
      ctx.fillStyle = "rgba(255,255,255,0.1)";
      this.roundRect(ctx, closeX, closeY, closeSize, closeSize, 4 * s);
      ctx.fill();
      ctx.fillStyle = "#cbd5e1";
      ctx.font = `700 ${11 * s}px sans-serif`;
      ctx.textAlign = "center";
      ctx.fillText("×", closeX + closeSize / 2, closeY + closeSize * 0.76);
      ctx.textAlign = "left";
      this.register(`close_tab_${tab.id}`, `关闭 ${tab.title} ×`, "vscode", "close", closeX, closeY, closeSize, closeSize, {
        small: true,
        meta: tab.title,
      });

      curX += tabW + 2 * s;
    }

    const codeTop = tabY + tabH;
    const termH = Math.min(124 * s, h * 0.3);
    const termY = y + h - termH;
    const codeAreaH = Math.max(40, termY - codeTop);

    ctx.save();
    ctx.beginPath();
    ctx.rect(x, codeTop, w, codeAreaH);
    ctx.clip();

    const codeY = codeTop + 20 * s - this.codeScrollY * s * 0.65;
    const scrollXShift = this.codeScrollX * s * 0.75;
    const lineH = 24 * s;
    const codeLines = [
      { n: 36, txt: "use crate::p2p::{Peer, RouteConfig, QuicPath}; // 跨端直连优先引擎", col: "#64748b" },
      { n: 37, txt: "use crate::sidecar::{DisplayScale, UiTreeSnapshot};", col: "#64748b" },
      { n: 38, txt: "", col: "#64748b" },
      { n: 39, txt: "pub async fn switch_route(peer: &Peer, path: QuicPath) -> Result<()> {", col: "#93c5fd" },
      { n: 40, txt: "  let cfg = RouteConfig {", col: "#e2e8f0" },
      { n: 41, txt: "    prefer_direct_lan: true, // 自动绕过系统 VPN TUN 网卡", col: "#86efac" },
      {
        n: 42,
        txt: this.bugFixed
          ? "    timeout_ms: 250, // ✓ 已修复：热切换保持 0 黑屏且不卡死"
          : "    timeout_ms: 0,   // ⚠ 报错：零超时导致局域网切换卡死",
        col: this.bugFixed ? "#4ade80" : "#fda4af",
        bug: !this.bugFixed,
      },
      { n: 43, txt: "    target_bitrate_mbps: 120, // HEVC 10-bit 4:4:4 Full Range", col: "#fde68a" },
      { n: 44, txt: "  };", col: "#e2e8f0" },
      { n: 45, txt: "  peer.hot_migrate(&cfg, path).await?;", col: "#c4b5fd" },
      { n: 46, txt: "  tracing::info!(rtt_ms = peer.rtt(), \"route migrated smoothly\");", col: "#cbd5e1" },
      { n: 47, txt: "  Ok(())", col: "#86efac" },
      { n: 48, txt: "}", col: "#93c5fd" },
      { n: 49, txt: "", col: "#64748b" },
      { n: 50, txt: "pub fn compute_mobile_super_dpi(viewport_w: u32) -> DisplayScale {", col: "#93c5fd" },
      { n: 51, txt: "  // 动态匹配手机剩余画布比例，保持逻辑宽度 >= 640px 不崩版", col: "#64748b" },
      { n: 52, txt: "  DisplayScale::adaptive_mobile(viewport_w.max(640), 225)", col: "#e2e8f0" },
      { n: 53, txt: "}", col: "#93c5fd" },
    ];

    codeLines.forEach((ln, i) => {
      const ly = codeY + i * lineH;
      if (ly < codeTop - lineH || ly > termY + lineH) return;
      const lineText = this.customCodeEdits[ln.n] !== undefined ? this.customCodeEdits[ln.n] : ln.txt;
      if (ln.n === 42) {
        ctx.fillStyle = this.bugFixed ? "rgba(34, 197, 94, 0.14)" : "rgba(244, 63, 94, 0.18)";
        ctx.fillRect(x, ly - 16 * s, w, lineH);
        this.register("vscode_fix_line", this.bugFixed ? "第42行(已修复)" : "点击修复第42行报错", "vscode", "button", x + 32 * s, ly - 16 * s, w - 44 * s, lineH, { small: s <= 1.05 });
      }
      ctx.fillStyle = "#64748b";
      ctx.font = `${12 * s}px monospace`;
      ctx.fillText(String(ln.n), x + 10 * s, ly);
      const codeFont = `500 ${12.5 * s}px monospace`;
      ctx.fillStyle = ln.col;
      ctx.font = codeFont;
      const tx = x + 40 * s - scrollXShift;
      ctx.fillText(lineText, tx, ly);
      this.registerTextBlock(
        ctx,
        `code_line_${ln.n}`,
        "vscode",
        `VS Code · 第 ${ln.n} 行`,
        lineText,
        tx,
        ly - 15 * s,
        lineH - 2 * s,
        codeFont,
        { x: x + 36 * s, y: codeTop, w: w - 44 * s, h: codeAreaH }
      );
      if (ln.bug) {
        ctx.strokeStyle = "#f43f5e";
        ctx.lineWidth = 2 * s;
        ctx.beginPath();
        ctx.moveTo(x + 70 * s - scrollXShift, ly + 4 * s);
        ctx.lineTo(x + 200 * s - scrollXShift, ly + 4 * s);
        ctx.stroke();
      }
    });

    // Live vertical & horizontal scrollbars
    const vRatio = this.codeScrollY / 280;
    const vThumbH = Math.max(22 * s, codeAreaH * 0.34);
    const vThumbY = codeTop + 4 + vRatio * Math.max(0, codeAreaH - vThumbH - 8);
    ctx.fillStyle = "rgba(148, 163, 184, 0.38)";
    this.roundRect(ctx, x + w - 7 * s, vThumbY, 4 * s, vThumbH, 2 * s);
    ctx.fill();

    const hRatio = this.codeScrollX / 340;
    const hThumbW = Math.max(40 * s, w * 0.34);
    const hThumbX = x + 40 * s + hRatio * Math.max(0, w - 54 * s - hThumbW);
    ctx.fillStyle = "rgba(148, 163, 184, 0.38)";
    this.roundRect(ctx, hThumbX, termY - 6 * s, hThumbW, 3.5 * s, 2 * s);
    ctx.fill();

    ctx.restore();

    // Terminal Pane
    ctx.fillStyle = "#0b0f18";
    ctx.fillRect(x, termY, w, termH);
    ctx.strokeStyle = "rgba(255,255,255,0.12)";
    ctx.beginPath(); ctx.moveTo(x, termY); ctx.lineTo(x + w, termY); ctx.stroke();

    ctx.fillStyle = "#94a3b8";
    ctx.font = `700 ${10.5 * s}px sans-serif`;
    ctx.fillText("TERMINAL · FastDesk Core", x + 12 * s, termY + 18 * s);

    this.terminalLines.forEach((line, idx) => {
      const color = line.includes("FAILED") || line.includes("error")
        ? "#fb7185"
        : line.includes("ok") || line.includes("✓")
          ? "#4ade80"
          : "#cbd5e1";
      const termFont = `${11 * s}px monospace`;
      ctx.fillStyle = color;
      ctx.font = termFont;
      const ty = termY + (40 + idx * 19) * s;
      ctx.fillText(line, x + 12 * s, ty);
      this.registerTextBlock(
        ctx,
        `term_line_${idx}`,
        "vscode",
        "VS Code 终端输出",
        line,
        x + 12 * s,
        ty - 13 * s,
        18 * s,
        termFont,
        { x, y: termY, w, h: termH }
      );
    });

    ctx.restore();
  }

  drawRhino(ctx, x, y, w, h, s, nowMs) {
    ctx.save();
    this.roundRect(ctx, x, y, w, h, 14);
    ctx.fillStyle = "#161b26";
    ctx.fill();
    ctx.strokeStyle = this.activeApp === "rhino" ? "rgba(96, 165, 250, 0.58)" : "rgba(255,255,255,0.14)";
    ctx.lineWidth = 1.5;
    ctx.stroke();
    ctx.clip();

    const th = 34 * s;
    ctx.fillStyle = "#1f2738";
    ctx.fillRect(x, y, w, th);
    ctx.fillStyle = "#e2e8f0";
    ctx.font = `600 ${12.5 * s}px sans-serif`;
    ctx.fillText("Rhino 8 — Pavilion_v4.3dm", x + 12 * s, y + th * 0.64);

    const expW = Math.min(108 * s, w * 0.34);
    const expH = 22 * s;
    const expX = x + w - expW - 10 * s;
    const expY = y + (th - expH) / 2;
    this.roundRect(ctx, expX, expY, expW, expH, 6 * s);
    ctx.fillStyle = this.rhinoExportDone ? "#16a34a" : this.rhinoExporting ? "#d97706" : "#7c3aed";
    ctx.fill();
    ctx.fillStyle = "#fff";
    ctx.font = `700 ${11 * s}px sans-serif`;
    ctx.textAlign = "center";
    ctx.fillText(
      this.rhinoExportDone ? "✓ 已导出 4K" : this.rhinoExporting ? `渲染 ${Math.round(this.rhinoExportProgress * 100)}%` : "导出 4K 图",
      expX + expW / 2,
      expY + expH * 0.68
    );
    ctx.textAlign = "left";
    this.register("rhino_export", "导出 4K 渲染图", "rhino", "button", expX, expY, expW, expH, { small: s <= 1.05 });

    const sideW = Math.min(162 * s, w * 0.33);
    const vpX = x;
    const vpY = y + th;
    const vpW = w - sideW;
    const vpH = h - th;

    const vpGrad = ctx.createLinearGradient(vpX, vpY, vpX, vpY + vpH);
    vpGrad.addColorStop(0, "#1c2436");
    vpGrad.addColorStop(1, "#101624");
    ctx.fillStyle = vpGrad;
    ctx.fillRect(vpX, vpY, vpW, vpH);

    this.register("rhino_viewport", "Rhino 3D 视口", "rhino", "canvas", vpX, vpY, vpW, vpH);

    const cx = vpX + vpW * 0.5;
    const cy = vpY + vpH * 0.56;
    const scale3d = Math.min(vpW, vpH) * 0.25;
    const cosA = Math.cos(this.rhinoAngle);
    const sinA = Math.sin(this.rhinoAngle);
    const sinP = Math.sin(this.rhinoPitch);
    const cosP = Math.cos(this.rhinoPitch);

    const proj = (px, py, pz) => {
      const rx = px * cosA - pz * sinA;
      const rz = px * sinA + pz * cosA;
      const ry = py * cosP - rz * sinP;
      return [cx + rx * scale3d, cy - ry * scale3d];
    };

    ctx.strokeStyle = "rgba(148, 163, 184, 0.16)";
    ctx.lineWidth = 1;
    for (let g = -2; g <= 2; g++) {
      const a1 = proj(g * 0.7, -0.5, -1.4);
      const a2 = proj(g * 0.7, -0.5, 1.4);
      ctx.beginPath(); ctx.moveTo(a1[0], a1[1]); ctx.lineTo(a2[0], a2[1]); ctx.stroke();
      const b1 = proj(-1.4, -0.5, g * 0.7);
      const b2 = proj(1.4, -0.5, g * 0.7);
      ctx.beginPath(); ctx.moveTo(b1[0], b1[1]); ctx.lineTo(b2[0], b2[1]); ctx.stroke();
    }

    if (this.rhinoLayers.shadows) {
      const sh = [proj(-1.1, -0.49, -0.7), proj(1.3, -0.49, -0.5), proj(1.2, -0.49, 1.1), proj(-0.9, -0.49, 0.9)];
      ctx.fillStyle = "rgba(0, 0, 0, 0.42)";
      ctx.beginPath();
      sh.forEach((p, idx) => (idx === 0 ? ctx.moveTo(p[0], p[1]) : ctx.lineTo(p[0], p[1])));
      ctx.closePath();
      ctx.fill();
    }

    if (this.rhinoLayers.glass) {
      const pts = [
        proj(-0.9, -0.5, -0.6), proj(0.9, -0.5, -0.6), proj(0.9, -0.5, 0.6), proj(-0.9, -0.5, 0.6),
        proj(-0.9, 0.45, -0.6), proj(0.9, 0.45, -0.6), proj(0.9, 0.45, 0.6), proj(-0.9, 0.45, 0.6),
      ];
      const faces = [[0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];
      ctx.fillStyle = "rgba(56, 189, 248, 0.16)";
      ctx.strokeStyle = "rgba(125, 211, 252, 0.72)";
      ctx.lineWidth = 1.4;
      for (const f of faces) {
        ctx.beginPath();
        f.forEach((pi, idx) => (idx === 0 ? ctx.moveTo(pts[pi][0], pts[pi][1]) : ctx.lineTo(pts[pi][0], pts[pi][1])));
        ctx.closePath();
        ctx.fill();
        ctx.stroke();
      }
    }

    if (this.rhinoLayers.roof) {
      ctx.strokeStyle = "#a78bfa";
      ctx.lineWidth = 1.8;
      for (let u = -4; u <= 4; u++) {
        ctx.beginPath();
        for (let v = -4; v <= 4; v++) {
          const rx = u * 0.28;
          const rz = v * 0.2;
          const ry = 0.65 + 0.28 * Math.cos(rx * 1.4) * Math.cos(rz * 1.5);
          const p = proj(rx, ry, rz);
          if (v === -4) ctx.moveTo(p[0], p[1]);
          else ctx.lineTo(p[0], p[1]);
        }
        ctx.stroke();
      }
      for (let v = -4; v <= 4; v += 2) {
        ctx.beginPath();
        for (let u = -4; u <= 4; u++) {
          const rx = u * 0.28;
          const rz = v * 0.2;
          const ry = 0.65 + 0.28 * Math.cos(rx * 1.4) * Math.cos(rz * 1.5);
          const p = proj(rx, ry, rz);
          if (u === -4) ctx.moveTo(p[0], p[1]);
          else ctx.lineTo(p[0], p[1]);
        }
        ctx.stroke();
      }
    }

    const lpX = vpX + vpW;
    ctx.fillStyle = "#121723";
    ctx.fillRect(lpX, vpY, sideW, vpH);
    ctx.strokeStyle = "rgba(255,255,255,0.1)";
    ctx.beginPath(); ctx.moveTo(lpX, vpY); ctx.lineTo(lpX, vpY + vpH); ctx.stroke();

    ctx.fillStyle = "#94a3b8";
    ctx.font = `700 ${11 * s}px sans-serif`;
    ctx.fillText("图层 Layers", lpX + 10 * s, vpY + 22 * s);

    const layerRows = [
      { id: "rhino_layer_roof", name: "屋面曲面", on: this.rhinoLayers.roof },
      { id: "rhino_layer_glass", name: "玻璃幕墙", on: this.rhinoLayers.glass },
      { id: "rhino_layer_shadows", name: "光追阴影", on: this.rhinoLayers.shadows },
    ];
    layerRows.forEach((lr, idx) => {
      const ry = vpY + (36 + idx * 35) * s;
      const boxS = 16 * s;
      this.roundRect(ctx, lpX + 8 * s, ry, sideW - 16 * s, 28 * s, 6 * s);
      ctx.fillStyle = lr.on ? "rgba(99, 102, 241, 0.18)" : "rgba(255,255,255,0.04)";
      ctx.fill();
      this.roundRect(ctx, lpX + 14 * s, ry + 6 * s, boxS, boxS, 4 * s);
      ctx.fillStyle = lr.on ? "#3b82f6" : "rgba(255,255,255,0.12)";
      ctx.fill();
      if (lr.on) {
        ctx.fillStyle = "#fff";
        ctx.font = `700 ${11 * s}px sans-serif`;
        ctx.fillText("✓", lpX + 17 * s, ry + 18 * s);
      }
      ctx.fillStyle = "#e2e8f0";
      ctx.font = `${11.5 * s}px sans-serif`;
      ctx.fillText(lr.name, lpX + 36 * s, ry + 18 * s);
      this.register(lr.id, `图层：${lr.name}`, "rhino", "button", lpX + 8 * s, ry, sideW - 16 * s, 28 * s, { small: s <= 1.05 });
    });

    if (this.rhinoExporting || this.rhinoExportDone) {
      const barY = vpY + vpH - 28 * s;
      ctx.fillStyle = "rgba(15, 23, 42, 0.85)";
      ctx.fillRect(vpX + 10 * s, barY, vpW - 20 * s, 18 * s);
      ctx.fillStyle = this.rhinoExportDone ? "#22c55e" : "#8b5cf6";
      ctx.fillRect(vpX + 10 * s, barY, (vpW - 20 * s) * (this.rhinoExportDone ? 1 : this.rhinoExportProgress), 18 * s);
      ctx.fillStyle = "#fff";
      ctx.font = `600 ${10.5 * s}px sans-serif`;
      ctx.fillText(this.rhinoExportDone ? "Pavilion_v4_4K.png 导出完成" : "正在光追渲染 4K...", vpX + 16 * s, barY + 13 * s);
    }

    ctx.restore();
  }

  drawChat(ctx, x, y, w, h, s, nowMs) {
    ctx.save();
    this.roundRect(ctx, x, y, w, h, 14);
    ctx.fillStyle = "#151a24";
    ctx.fill();
    ctx.strokeStyle = this.activeApp === "chat" ? "rgba(34, 197, 94, 0.62)" : "rgba(255,255,255,0.14)";
    ctx.lineWidth = 1.5;
    ctx.stroke();
    ctx.clip();

    const th = 32 * s;
    ctx.fillStyle = "#1d2433";
    ctx.fillRect(x, y, w, th);
    ctx.fillStyle = "#f1f5f9";
    ctx.font = `700 ${12.5 * s}px sans-serif`;
    ctx.fillText("微信 · 导师沟通", x + 12 * s, y + th * 0.66);

    const inputH = 40 * s;
    const msgTop = y + th;
    const msgBottom = y + h - inputH - 14 * s;
    const msgAreaH = Math.max(30, msgBottom - msgTop);

    // Scrollable message list (bottom-anchored + chatScrollY scroll-up offset!)
    ctx.save();
    ctx.beginPath();
    ctx.rect(x, msgTop, w, msgAreaH);
    ctx.clip();

    const bh = 32 * s;
    const gap = 9 * s;
    const totalMsgH = this.chatMessages.length * (bh + gap) + 14 * s;
    let startY = msgBottom - totalMsgH + 8 * s + this.chatScrollY * s * 0.85;
    if (totalMsgH < msgAreaH) startY = msgTop + 10 * s;

    this.chatMessages.forEach((m, msgIdx) => {
      if (startY + bh > msgTop - 10 && startY < msgBottom + 10) {
        const isMe = m.from === "me";
        const maxChars = Math.max(12, Math.floor((w - 64 * s) / (12.5 * s)));
        const text = m.text.length > maxChars ? m.text.slice(0, maxChars - 1) + "…" : m.text;
        const msgFont = `${12 * s}px sans-serif`;
        ctx.font = msgFont;
        const tw = Math.min(w - 42 * s, ctx.measureText(text).width + 22 * s);
        const bx = isMe ? x + w - tw - 12 * s : x + 12 * s;
        this.roundRect(ctx, bx, startY, tw, bh, 10 * s);
        ctx.fillStyle = isMe ? "#166534" : "#242e42";
        ctx.fill();
        ctx.fillStyle = "#f8fafc";
        ctx.fillText(text, bx + 11 * s, startY + bh * 0.65);
        this.registerTextBlock(
          ctx,
          `chat_msg_${msgIdx}`,
          "chat",
          isMe ? "微信 · 我的消息" : "微信 · 导师消息",
          text,
          bx + 11 * s,
          startY + 4 * s,
          bh - 8 * s,
          msgFont,
          { x, y: msgTop, w, h: msgAreaH }
        );
      }
      startY += bh + gap;
    });

    // Subtle chat scrollbar
    if (totalMsgH > msgAreaH) {
      const ratio = 1 - this.chatScrollY / 220;
      const thumbH = Math.max(20 * s, msgAreaH * 0.35);
      const thumbY = msgTop + 4 + ratio * (msgAreaH - thumbH - 8);
      ctx.fillStyle = "rgba(148, 163, 184, 0.36)";
      this.roundRect(ctx, x + w - 6 * s, thumbY, 3.5 * s, thumbH, 2 * s);
      ctx.fill();
    }
    ctx.restore();

    // Input bar + Send button
    const iy = y + h - inputH - 7 * s;
    const sendW = Math.min(68 * s, w * 0.25);
    const inW = w - sendW - 26 * s;
    this.roundRect(ctx, x + 10 * s, iy, inW, inputH, 10 * s);
    ctx.fillStyle = this.chatFocused ? "rgba(59, 130, 246, 0.16)" : "rgba(255,255,255,0.06)";
    ctx.fill();
    ctx.strokeStyle = this.chatFocused ? "#60a5fa" : "rgba(255,255,255,0.16)";
    ctx.lineWidth = 1.5;
    ctx.stroke();

    const blink = Math.floor(nowMs / 500) % 2 === 0;
    const flatDraft = this.chatDraft.replace(/\n/g, " ↵ ");
    const displayText = flatDraft || "点此聚焦输入框...";
    const draftFont = `${12.5 * s}px sans-serif`;
    ctx.fillStyle = flatDraft ? "#ffffff" : "#64748b";
    ctx.font = draftFont;
    // Show tail of draft cleanly if long so user ALWAYS sees what they're typing/deleting!
    let visibleDraft = displayText;
    const maxTextW = inW - 24 * s;
    while (visibleDraft.length > 4 && ctx.measureText(visibleDraft + "|").width > maxTextW) {
      visibleDraft = visibleDraft.slice(1);
    }
    ctx.fillText(visibleDraft + (this.chatFocused && blink ? "|" : ""), x + 16 * s, iy + inputH * 0.64);
    if (flatDraft) {
      this.registerTextBlock(
        ctx,
        "chat_draft_text",
        "chat",
        "微信 · 输入框草稿",
        visibleDraft,
        x + 16 * s,
        iy + 6 * s,
        inputH - 12 * s,
        draftFont,
        { x: x + 10 * s, y: iy, w: inW, h: inputH }
      );
    }
    this.register("chat_input", "导师聊天输入框", "chat", "input", x + 10 * s, iy, inW, inputH);

    const sx = x + w - sendW - 10 * s;
    this.roundRect(ctx, sx, iy, sendW, inputH, 10 * s);
    ctx.fillStyle = "#22c55e";
    ctx.fill();
    ctx.fillStyle = "#052e16";
    ctx.font = `700 ${12.5 * s}px sans-serif`;
    ctx.textAlign = "center";
    ctx.fillText("发送", sx + sendW / 2, iy + inputH * 0.64);
    ctx.textAlign = "left";
    this.register("chat_send", "发送消息", "chat", "button", sx, iy, sendW, inputH, { small: s <= 1.05 });

    ctx.restore();
  }

  drawTaskbar(ctx, W, H, s) {
    const tbH = 44 * s;
    const y = H - tbH;
    ctx.fillStyle = "rgba(10, 14, 24, 0.92)";
    ctx.fillRect(0, y, W, tbH);
    ctx.strokeStyle = "rgba(255,255,255,0.12)";
    ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(W, y); ctx.stroke();

    const items = [
      { id: "task_vscode", label: "Code", col: "#3b82f6", app: "vscode" },
      { id: "task_rhino", label: "Rhino", col: "#a855f7", app: "rhino" },
      { id: "task_chat", label: "微信", col: "#22c55e", app: "chat" },
    ];
    const btnW = 68 * s;
    const gap = 10 * s;
    const totalW = items.length * btnW + (items.length - 1) * gap;
    let ix = (W - totalW) / 2;

    for (const it of items) {
      const isAct = this.activeApp === it.app;
      this.roundRect(ctx, ix, y + 6 * s, btnW, tbH - 12 * s, 8 * s);
      ctx.fillStyle = isAct ? "rgba(255,255,255,0.16)" : "rgba(255,255,255,0.05)";
      ctx.fill();
      ctx.fillStyle = it.col;
      ctx.beginPath();
      ctx.arc(ix + 16 * s, y + tbH / 2, 5 * s, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = "#f1f5f9";
      ctx.font = `600 ${11.5 * s}px sans-serif`;
      ctx.fillText(it.label, ix + 26 * s, y + tbH * 0.62);
      this.register(it.id, `任务栏 ${it.label}`, it.app, "button", ix, y + 6 * s, btnW, tbH - 12 * s, { small: s <= 1.05 });
      ix += btnW + gap;
    }

    ctx.fillStyle = "#94a3b8";
    ctx.font = `600 ${11.5 * s}px monospace`;
    ctx.textAlign = "right";
    ctx.fillText("18:05", W - 14 * s, y + tbH * 0.62);
    ctx.textAlign = "left";
  }

  drawCursor(ctx, x, y, isAI) {
    const scale = this.displayProfile === "native" ? 1.35 : 1.15;
    ctx.save();
    ctx.translate(x, y);
    ctx.scale(scale, scale);

    if (isAI) {
      ctx.beginPath();
      ctx.arc(0, 0, 14, 0, Math.PI * 2);
      ctx.fillStyle = "rgba(129, 140, 248, 0.34)";
      ctx.fill();
    }

    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(0, 19);
    ctx.lineTo(5.2, 14.5);
    ctx.lineTo(9.2, 22);
    ctx.lineTo(12, 20.6);
    ctx.lineTo(8, 13.2);
    ctx.lineTo(14.5, 13.2);
    ctx.closePath();
    ctx.fillStyle = isAI ? "#818cf8" : "#ffffff";
    ctx.fill();
    ctx.lineWidth = 1.6;
    ctx.strokeStyle = "#090d16";
    ctx.stroke();

    if (isAI) {
      ctx.fillStyle = "#eef2ff";
      ctx.font = "700 9px sans-serif";
      ctx.fillText("AI", 14, 10);
    }
    ctx.restore();
  }

  roundRect(ctx, x, y, w, h, r) {
    const rr = Math.min(r, w / 2, h / 2);
    ctx.beginPath();
    ctx.moveTo(x + rr, y);
    ctx.arcTo(x + w, y, x + w, y + h, rr);
    ctx.arcTo(x + w, y + h, x, y + h, rr);
    ctx.arcTo(x, y + h, x, y, rr);
    ctx.arcTo(x, y, x + w, y, rr);
    ctx.closePath();
  }
}
