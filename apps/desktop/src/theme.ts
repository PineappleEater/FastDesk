export interface AccentPreset {
  id: string;
  name: string;
  nameZh: string;
  nameEn: string;
  light: string;
  dark: string;
}

export const ACCENT_PRESETS: AccentPreset[] = [
  { id: "blue", name: "星河蓝", nameZh: "星河蓝", nameEn: "Star Blue", light: "#2563eb", dark: "#3b82f6" },
  { id: "indigo", name: "极光紫", nameZh: "极光紫", nameEn: "Aurora Violet", light: "#6d28d9", dark: "#8b5cf6" },
  { id: "rose", name: "玫瑰粉", nameZh: "玫瑰粉", nameEn: "Rose Pink", light: "#e11d48", dark: "#fb7185" },
  { id: "amber", name: "琥珀橙", nameZh: "琥珀橙", nameEn: "Amber Glow", light: "#d97706", dark: "#f59e0b" },
  { id: "emerald", name: "翡翠绿", nameZh: "翡翠绿", nameEn: "Emerald Green", light: "#059669", dark: "#10b981" },
  { id: "cyan", name: "海盐青", nameZh: "海盐青", nameEn: "Sea Cyan", light: "#0891b2", dark: "#22d3ee" },
  { id: "graphite", name: "石墨灰", nameZh: "石墨灰", nameEn: "Graphite", light: "#18191e", dark: "#e2e6ef" },
];

export interface SurfacePreset {
  id: string;
  nameZh: string;
  nameEn: string;
  lightMain: string;
  lightSidebar: string;
  lightSurface: string;
  darkMain: string;
  darkSidebar: string;
  darkSurface: string;
}

export const SURFACE_PRESETS: SurfacePreset[] = [
  {
    id: "default",
    nameZh: "默认纯净",
    nameEn: "Default",
    lightMain: "#ffffff",
    lightSidebar: "#f5f6f8",
    lightSurface: "#ffffff",
    darkMain: "#1d1f24",
    darkSidebar: "#18191d",
    darkSurface: "#23262d",
  },
  {
    id: "paper",
    nameZh: "暖纸米",
    nameEn: "Warm Paper",
    lightMain: "#faf6ee",
    lightSidebar: "#f1eae0",
    lightSurface: "#fffdf8",
    darkMain: "#221f1c",
    darkSidebar: "#1b1815",
    darkSurface: "#2b2723",
  },
  {
    id: "mist",
    nameZh: "冰川蓝",
    nameEn: "Glacier Mist",
    lightMain: "#f1f6fd",
    lightSidebar: "#e5eef9",
    lightSurface: "#fafcff",
    darkMain: "#151c27",
    darkSidebar: "#101620",
    darkSurface: "#1b2432",
  },
  {
    id: "sage",
    nameZh: "薄荷青",
    nameEn: "Sage Leaf",
    lightMain: "#f1f8f4",
    lightSidebar: "#e4f1ea",
    lightSurface: "#fafdfb",
    darkMain: "#14201b",
    darkSidebar: "#0f1915",
    darkSurface: "#1b2a24",
  },
  {
    id: "lavender",
    nameZh: "丁香紫",
    nameEn: "Soft Lavender",
    lightMain: "#f6f2fc",
    lightSidebar: "#ebe4f7",
    lightSurface: "#fcfaff",
    darkMain: "#1c1828",
    darkSidebar: "#151220",
    darkSurface: "#241f33",
  },
  {
    id: "blush",
    nameZh: "樱花粉",
    nameEn: "Rose Quartz",
    lightMain: "#fcf3f6",
    lightSidebar: "#f5e6eb",
    lightSurface: "#fffafb",
    darkMain: "#24181d",
    darkSidebar: "#1c1216",
    darkSurface: "#2e1f26",
  },
  {
    id: "obsidian",
    nameZh: "极夜黑",
    nameEn: "Deep Slate",
    lightMain: "#eceef3",
    lightSidebar: "#e1e5ec",
    lightSurface: "#f7f8fb",
    darkMain: "#0c0d11",
    darkSidebar: "#07080b",
    darkSurface: "#14161c",
  },
];

export const ACCENT_STORAGE_KEY = "fastdesk_accent_v1";
export const SURFACE_STORAGE_KEY = "fastdesk_surface_v1";
export const RADIUS_STORAGE_KEY = "fastdesk_ui_radius_v1";
export const RADIUS_STOPS = [0, 6, 12] as const;
export type UiRadiusStop = (typeof RADIUS_STOPS)[number];
export const DEFAULT_UI_RADIUS: UiRadiusStop = 6;

export function normalizeRadius(raw?: number | string | null): UiRadiusStop {
  const n = typeof raw === "number" ? raw : Number(raw);
  if (!Number.isFinite(n)) return DEFAULT_UI_RADIUS;
  let best: UiRadiusStop = DEFAULT_UI_RADIUS;
  let bestDist = Infinity;
  for (const stop of RADIUS_STOPS) {
    const d = Math.abs(n - stop);
    if (d < bestDist) {
      bestDist = d;
      best = stop;
    }
  }
  return best;
}

export function loadSavedRadius(): number {
  try {
    const raw = localStorage.getItem(RADIUS_STORAGE_KEY);
    if (raw === null || raw.trim() === "") return DEFAULT_UI_RADIUS;
    return normalizeRadius(raw);
  } catch {
    return DEFAULT_UI_RADIUS;
  }
}

export function saveRadiusLocal(raw: number): number {
  const clean = normalizeRadius(raw);
  try {
    localStorage.setItem(RADIUS_STORAGE_KEY, String(clean));
  } catch {
    // ignore
  }
  return clean;
}

export function applyRadiusTokens(rawRadius: number): void {
  if (typeof document === "undefined") return;
  const r = normalizeRadius(rawRadius);
  const root = document.documentElement.style;
  const card = r;
  const modal = r === 0 ? 0 : Math.min(20, Math.round(r * 1.35));
  const tile = r === 0 ? 0 : Math.max(1, Math.round(r * 0.85));
  const control = r === 0 ? 0 : Math.max(1, Math.round(r * 0.72));
  const sm = r === 0 ? 0 : Math.max(1, Math.round(r * 0.52));
  root.setProperty("--radius-card", `${card}px`);
  root.setProperty("--radius-modal", `${modal}px`);
  root.setProperty("--radius-tile", `${tile}px`);
  root.setProperty("--radius-control", `${control}px`);
  root.setProperty("--radius-sm", `${sm}px`);
}

export function normalizeAccent(raw?: string | null): string {
  const clean = (raw ?? "").trim().toLowerCase();
  if (ACCENT_PRESETS.some((p) => p.id === clean)) {
    return clean;
  }
  if (/^#[0-9a-f]{6}$/.test(clean)) {
    return clean;
  }
  return "blue";
}

export function loadSavedAccent(): string {
  try {
    return normalizeAccent(localStorage.getItem(ACCENT_STORAGE_KEY));
  } catch {
    return "blue";
  }
}

export function saveAccentLocal(accent: string): string {
  const norm = normalizeAccent(accent);
  try {
    localStorage.setItem(ACCENT_STORAGE_KEY, norm);
  } catch {
    // ignore
  }
  return norm;
}

export function resolveAccentHex(accent: string, theme: "light" | "dark"): string {
  const norm = normalizeAccent(accent);
  const preset = ACCENT_PRESETS.find((p) => p.id === norm);
  if (preset) {
    return theme === "dark" ? preset.dark : preset.light;
  }
  return norm;
}

export function normalizeSurface(raw?: string | null): string {
  const clean = (raw ?? "").trim().toLowerCase();
  if (SURFACE_PRESETS.some((p) => p.id === clean)) {
    return clean;
  }
  if (/^#[0-9a-f]{6}$/.test(clean)) {
    return clean;
  }
  return "default";
}

export function loadSavedSurface(): string {
  try {
    return normalizeSurface(localStorage.getItem(SURFACE_STORAGE_KEY));
  } catch {
    return "default";
  }
}

export function saveSurfaceLocal(surface: string): string {
  const norm = normalizeSurface(surface);
  try {
    localStorage.setItem(SURFACE_STORAGE_KEY, norm);
  } catch {
    // ignore
  }
  return norm;
}

export function resolveSurfaceHex(surface: string, theme: "light" | "dark"): string {
  const norm = normalizeSurface(surface);
  const preset = SURFACE_PRESETS.find((p) => p.id === norm);
  if (preset) {
    return theme === "dark" ? preset.darkMain : preset.lightMain;
  }
  return norm;
}

export function resolveSurfacePair(
  surface: string,
  theme: "light" | "dark"
): { main: string; sidebar: string } {
  const norm = normalizeSurface(surface);
  const preset = SURFACE_PRESETS.find((p) => p.id === norm);
  if (preset) {
    return theme === "dark"
      ? { main: preset.darkMain, sidebar: preset.darkSidebar }
      : { main: preset.lightMain, sidebar: preset.lightSidebar };
  }
  const rgb = hexToRgb(norm);
  const isDark = relativeLuminance(rgb[0], rgb[1], rgb[2]) < 0.34;
  const sidebar = isDark
    ? rgbToHex(mixRgb(rgb, [0, 0, 0], 0.24))
    : rgbToHex(mixRgb(rgb, [15, 23, 42], 0.055));
  return { main: norm, sidebar };
}

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace("#", "");
  if (clean.length !== 6) return [37, 99, 235];
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  return [
    Number.isFinite(r) ? r : 37,
    Number.isFinite(g) ? g : 99,
    Number.isFinite(b) ? b : 235,
  ];
}

function clampByte(v: number): number {
  return Math.max(0, Math.min(255, Math.round(v)));
}

function rgbToHex([r, g, b]: [number, number, number]): string {
  const h = (n: number) => clampByte(n).toString(16).padStart(2, "0");
  return `#${h(r)}${h(g)}${h(b)}`;
}

function rgbaStr([r, g, b]: [number, number, number], a: number): string {
  return `rgba(${clampByte(r)}, ${clampByte(g)}, ${clampByte(b)}, ${a})`;
}

function mixRgb(
  a: [number, number, number],
  b: [number, number, number],
  t: number
): [number, number, number] {
  return [
    clampByte(a[0] + (b[0] - a[0]) * t),
    clampByte(a[1] + (b[1] - a[1]) * t),
    clampByte(a[2] + (b[2] - a[2]) * t),
  ];
}

function relativeLuminance(r: number, g: number, b: number): number {
  const toLin = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * toLin(r) + 0.7152 * toLin(g) + 0.0722 * toLin(b);
}

export function readableAccentFg(hex: string): string {
  const [r, g, b] = hexToRgb(hex);
  // Dark text for bright accents (e.g. dark-mode cyan/graphite or pale custom hexes)
  return relativeLuminance(r, g, b) > 0.48 ? "#16181d" : "#ffffff";
}

export function applyAccentTokens(accent: string, theme: "light" | "dark"): void {
  if (typeof document === "undefined") return;
  const norm = normalizeAccent(accent);
  const hex = resolveAccentHex(norm, theme);
  const [r, g, b] = hexToRgb(hex);
  const fg = readableAccentFg(hex);
  const root = document.documentElement.style;

  const softAlpha = theme === "dark" ? 0.18 : 0.11;
  const borderAlpha = theme === "dark" ? 0.36 : 0.28;
  const shadowAlpha = theme === "dark" ? 0.34 : 0.26;

  root.setProperty("--accent", hex);
  root.setProperty("--accent-soft", `rgba(${r}, ${g}, ${b}, ${softAlpha})`);
  root.setProperty("--accent-border", `rgba(${r}, ${g}, ${b}, ${borderAlpha})`);
  root.setProperty("--accent-shadow", `rgba(${r}, ${g}, ${b}, ${shadowAlpha})`);
  root.setProperty("--accent-fg", fg);
  root.setProperty("--switch-on", hex);

  if (norm === "graphite") {
    root.setProperty("--pill-bg", theme === "dark" ? "#eef0f4" : "#18191e");
    root.setProperty("--pill-text", theme === "dark" ? "#16181d" : "#ffffff");
  } else {
    root.setProperty("--pill-bg", hex);
    root.setProperty("--pill-text", fg);
  }
}

const SURFACE_CSS_VARS = [
  "--bg-sidebar",
  "--bg-main",
  "--bg-surface",
  "--bg-subtle",
  "--bg-hover",
  "--bg-active",
  "--border",
  "--border-strong",
  "--text-1",
  "--text-2",
  "--text-3",
  "--drawer-bg",
  "--topbar-bg",
  "--topbar-border",
  "--glass-bg",
  "--glass-sub-bg",
  "--capsule-glass-bg",
  "--c-canvas-bg",
  "--c-grid-line",
  "--c-wire-muted",
  "--c-wire-probe",
  "--c-wire-win",
  "--lg-track-bg",
  "--lg-track-border",
  "--lg-hover-bg",
  "--lg-active-bg",
  "--lg-active-rim",
  "--liquid-pill-bg",
  "--liquid-pill-hover",
  "--liquid-well-bg",
];

export function applySurfaceTokens(surface: string, theme: "light" | "dark"): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement.style;
  const norm = normalizeSurface(surface);

  if (norm === "default") {
    for (const key of SURFACE_CSS_VARS) {
      root.removeProperty(key);
    }
    return;
  }

  const preset = SURFACE_PRESETS.find((p) => p.id === norm);
  let mainRgb: [number, number, number];
  let sidebarRgb: [number, number, number];
  let surfaceRgb: [number, number, number];

  if (preset) {
    mainRgb = hexToRgb(theme === "dark" ? preset.darkMain : preset.lightMain);
    sidebarRgb = hexToRgb(theme === "dark" ? preset.darkSidebar : preset.lightSidebar);
    surfaceRgb = hexToRgb(theme === "dark" ? preset.darkSurface : preset.lightSurface);
  } else {
    mainRgb = hexToRgb(norm);
    const darkHex = relativeLuminance(mainRgb[0], mainRgb[1], mainRgb[2]) < 0.34;
    if (darkHex) {
      sidebarRgb = mixRgb(mainRgb, [0, 0, 0], 0.24);
      surfaceRgb = mixRgb(mainRgb, [255, 255, 255], 0.055);
    } else {
      sidebarRgb = mixRgb(mainRgb, [15, 23, 42], 0.055);
      surfaceRgb = mixRgb(mainRgb, [255, 255, 255], 0.65);
    }
  }

  const isDarkSurface = relativeLuminance(mainRgb[0], mainRgb[1], mainRgb[2]) < 0.34;
  if (isDarkSurface) {
    const subtleRgb = mixRgb(mainRgb, [255, 255, 255], 0.085);
    const hoverRgb = mixRgb(mainRgb, [255, 255, 255], 0.125);
    const activeRgb = mixRgb(mainRgb, [255, 255, 255], 0.175);
    const borderRgb = mixRgb(mainRgb, [255, 255, 255], 0.13);
    const borderStrongRgb = mixRgb(mainRgb, [255, 255, 255], 0.22);
    const glassTop = mixRgb(surfaceRgb, [255, 255, 255], 0.05);
    const glassBot = mixRgb(mainRgb, [0, 0, 0], 0.12);

    root.setProperty("--bg-sidebar", rgbToHex(sidebarRgb));
    root.setProperty("--bg-main", rgbToHex(mainRgb));
    root.setProperty("--bg-surface", rgbToHex(surfaceRgb));
    root.setProperty("--bg-subtle", rgbToHex(subtleRgb));
    root.setProperty("--bg-hover", rgbToHex(hoverRgb));
    root.setProperty("--bg-active", rgbToHex(activeRgb));
    root.setProperty("--border", rgbToHex(borderRgb));
    root.setProperty("--border-strong", rgbToHex(borderStrongRgb));
    root.setProperty("--text-1", "#eef0f4");
    root.setProperty("--text-2", "#a5acb9");
    root.setProperty("--text-3", "#788090");
    root.setProperty("--drawer-bg", rgbaStr(surfaceRgb, 0.86));
    root.setProperty("--topbar-bg", rgbaStr(sidebarRgb, 0.82));
    root.setProperty("--topbar-border", "rgba(255, 255, 255, 0.10)");
    root.setProperty(
      "--glass-bg",
      `linear-gradient(180deg, ${rgbaStr(glassTop, 0.90)} 0%, ${rgbaStr(glassBot, 0.86)} 100%)`
    );
    root.setProperty(
      "--glass-sub-bg",
      `linear-gradient(180deg, ${rgbaStr(glassTop, 0.93)} 0%, ${rgbaStr(glassBot, 0.89)} 100%)`
    );
    root.setProperty(
      "--capsule-glass-bg",
      `linear-gradient(180deg, ${rgbaStr(surfaceRgb, 0.95)} 0%, ${rgbaStr(mainRgb, 0.93)} 48%, ${rgbaStr(sidebarRgb, 0.92)} 100%)`
    );
    root.setProperty("--c-canvas-bg", rgbaStr(mainRgb, 0.91));
    root.setProperty("--c-grid-line", "rgba(255, 255, 255, 0.035)");
    root.setProperty("--c-wire-muted", "rgba(255, 255, 255, 0.12)");
    root.setProperty("--c-wire-probe", "rgba(255, 255, 255, 0.36)");
    root.setProperty("--c-wire-win", "#eef0f4");
    root.setProperty("--lg-track-bg", "rgba(255, 255, 255, 0.08)");
    root.setProperty("--lg-track-border", "rgba(255, 255, 255, 0.12)");
    root.setProperty("--lg-hover-bg", "rgba(255, 255, 255, 0.12)");
    root.setProperty(
      "--lg-active-bg",
      "linear-gradient(180deg, rgba(255, 255, 255, 0.24) 0%, rgba(255, 255, 255, 0.14) 100%)"
    );
    root.setProperty("--lg-active-rim", "rgba(255, 255, 255, 0.26)");
    root.setProperty("--liquid-pill-bg", "rgba(255, 255, 255, 0.09)");
    root.setProperty("--liquid-pill-hover", "rgba(255, 255, 255, 0.16)");
    root.setProperty("--liquid-well-bg", "rgba(0, 0, 0, 0.26)");
  } else {
    const subtleRgb = mixRgb(mainRgb, [15, 23, 42], 0.048);
    const hoverRgb = mixRgb(mainRgb, [15, 23, 42], 0.082);
    const activeRgb = mixRgb(mainRgb, [15, 23, 42], 0.12);
    const borderRgb = mixRgb(mainRgb, [15, 23, 42], 0.105);
    const borderStrongRgb = mixRgb(mainRgb, [15, 23, 42], 0.185);
    const glassBot = mixRgb(mainRgb, [15, 23, 42], 0.04);

    root.setProperty("--bg-sidebar", rgbToHex(sidebarRgb));
    root.setProperty("--bg-main", rgbToHex(mainRgb));
    root.setProperty("--bg-surface", rgbToHex(surfaceRgb));
    root.setProperty("--bg-subtle", rgbToHex(subtleRgb));
    root.setProperty("--bg-hover", rgbToHex(hoverRgb));
    root.setProperty("--bg-active", rgbToHex(activeRgb));
    root.setProperty("--border", rgbToHex(borderRgb));
    root.setProperty("--border-strong", rgbToHex(borderStrongRgb));
    root.setProperty("--text-1", "#16181d");
    root.setProperty("--text-2", "#4b5260");
    root.setProperty("--text-3", "#747b89");
    root.setProperty("--drawer-bg", rgbaStr(surfaceRgb, 0.86));
    root.setProperty("--topbar-bg", rgbaStr(sidebarRgb, 0.84));
    root.setProperty("--topbar-border", "rgba(15, 23, 42, 0.08)");
    root.setProperty(
      "--glass-bg",
      `linear-gradient(180deg, ${rgbaStr(surfaceRgb, 0.88)} 0%, ${rgbaStr(glassBot, 0.80)} 100%)`
    );
    root.setProperty(
      "--glass-sub-bg",
      `linear-gradient(180deg, ${rgbaStr(surfaceRgb, 0.92)} 0%, ${rgbaStr(glassBot, 0.85)} 100%)`
    );
    root.setProperty(
      "--capsule-glass-bg",
      `linear-gradient(180deg, ${rgbaStr(surfaceRgb, 0.95)} 0%, ${rgbaStr(mainRgb, 0.91)} 48%, ${rgbaStr(sidebarRgb, 0.90)} 100%)`
    );
    root.setProperty("--c-canvas-bg", rgbaStr(mainRgb, 0.92));
    root.setProperty("--c-grid-line", "rgba(15, 23, 42, 0.032)");
    root.setProperty("--c-wire-muted", "rgba(15, 23, 42, 0.10)");
    root.setProperty("--c-wire-probe", "rgba(15, 23, 42, 0.34)");
    root.setProperty("--c-wire-win", "#181a20");
    root.setProperty("--lg-track-bg", "rgba(15, 23, 42, 0.055)");
    root.setProperty("--lg-track-border", "rgba(15, 23, 42, 0.08)");
    root.setProperty("--lg-hover-bg", "rgba(255, 255, 255, 0.56)");
    root.setProperty(
      "--lg-active-bg",
      `linear-gradient(180deg, rgba(255, 255, 255, 0.97) 0%, ${rgbaStr(mainRgb, 0.90)} 100%)`
    );
    root.setProperty("--lg-active-rim", "rgba(255, 255, 255, 0.95)");
    root.setProperty("--liquid-pill-bg", "rgba(255, 255, 255, 0.64)");
    root.setProperty("--liquid-pill-hover", "rgba(255, 255, 255, 0.88)");
    root.setProperty("--liquid-well-bg", "rgba(15, 23, 42, 0.055)");
  }
}
