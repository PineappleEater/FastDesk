export interface AccentPreset {
  id: string;
  name: string;
  light: string;
  dark: string;
}

export const ACCENT_PRESETS: AccentPreset[] = [
  { id: "blue", name: "星河蓝", light: "#2563eb", dark: "#3b82f6" },
  { id: "indigo", name: "极光紫", light: "#6d28d9", dark: "#8b5cf6" },
  { id: "rose", name: "玫瑰粉", light: "#e11d48", dark: "#fb7185" },
  { id: "amber", name: "琥珀橙", light: "#d97706", dark: "#f59e0b" },
  { id: "emerald", name: "翡翠绿", light: "#059669", dark: "#10b981" },
  { id: "cyan", name: "海盐青", light: "#0891b2", dark: "#22d3ee" },
  { id: "graphite", name: "石墨灰", light: "#18191e", dark: "#e2e6ef" },
];

export const ACCENT_STORAGE_KEY = "fastdesk_accent_v1";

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
