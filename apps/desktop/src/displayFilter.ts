import { invoke } from "@tauri-apps/api/core";

export const DISPLAY_FILTER_MODE_KEY = "fastdesk_display_filter_mode";
export const DISPLAY_FILTER_STRENGTH_KEY = "fastdesk_display_filter_strength";

export const FILTER_STRENGTH_STOPS = [25, 45, 65, 85, 100] as const;
export const DEFAULT_FILTER_STRENGTH = 65;

export const HUD_OPACITY_STOPS = [40, 60, 80, 100] as const;
export const DEFAULT_HUD_OPACITY = 80;

export type DisplayFilterPreset = {
  id: number;
  zh: string;
  en: string;
  tabEn: string;
  shortZh: string;
  shortEn: string;
  subZh: string;
  subEn: string;
};

export const DISPLAY_FILTERS: DisplayFilterPreset[] = [
  {
    id: 0,
    zh: "原画",
    en: "Original",
    tabEn: "Original",
    shortZh: "原画",
    shortEn: "Off",
    subZh: "不做处理",
    subEn: "No processing",
  },
  {
    id: 1,
    zh: "锐化",
    en: "Sharpen",
    tabEn: "Sharpen",
    shortZh: "锐化",
    shortEn: "CAS",
    subZh: "只锐化亮度，文字更清楚，不出彩边",
    subEn: "Sharpens brightness only, without color fringes",
  },
  {
    id: 2,
    zh: "暖色",
    en: "Warm",
    tabEn: "Warm",
    shortZh: "暖色",
    shortEn: "Warm",
    subZh: "降低色温，白色背景不刺眼",
    subEn: "Lowers color temperature to soften white backgrounds",
  },
  {
    id: 3,
    zh: "深色",
    en: "Dark",
    tabEn: "Dark",
    shortZh: "深色",
    shortEn: "Dark",
    subZh: "白底页面变暗，颜色保持不变",
    subEn: "Darkens bright pages and keeps their colors",
  },
  {
    id: 4,
    zh: "鲜艳",
    en: "Vivid",
    tabEn: "Vivid",
    shortZh: "鲜艳",
    shortEn: "Vivid",
    subZh: "提亮暗部，加强饱和度",
    subEn: "Lifts shadows and adds saturation",
  },
  {
    id: 5,
    zh: "单色",
    en: "Mono",
    tabEn: "Mono",
    shortZh: "单色",
    shortEn: "Mono",
    subZh: "暖白单色，适合长时间阅读",
    subEn: "Warm monochrome for long reading",
  },
];

export function normalizeFilterMode(raw: unknown): number {
  const n = Number(raw);
  if (Number.isFinite(n)) {
    const rounded = Math.round(n);
    if (rounded >= 0 && rounded <= 5) return rounded;
  }
  return 0;
}

export function snapFilterStrength(raw: unknown): number {
  const n = Number(raw);
  if (!Number.isFinite(n)) return DEFAULT_FILTER_STRENGTH;
  let best: number = FILTER_STRENGTH_STOPS[0];
  let bestDist = Math.abs(n - best);
  for (const stop of FILTER_STRENGTH_STOPS) {
    const d = Math.abs(n - stop);
    if (d < bestDist) {
      best = stop;
      bestDist = d;
    }
  }
  return best;
}

export function snapHudOpacity(raw: unknown): number {
  const n = Number(raw);
  if (!Number.isFinite(n)) return DEFAULT_HUD_OPACITY;
  let best: number = HUD_OPACITY_STOPS[0];
  let bestDist = Math.abs(n - best);
  for (const stop of HUD_OPACITY_STOPS) {
    const d = Math.abs(n - stop);
    if (d < bestDist) {
      best = stop;
      bestDist = d;
    }
  }
  return best;
}

export function readDisplayFilter(): { mode: number; strength: number } {
  try {
    const mode = normalizeFilterMode(localStorage.getItem(DISPLAY_FILTER_MODE_KEY));
    const rawStrength = localStorage.getItem(DISPLAY_FILTER_STRENGTH_KEY);
    const strength =
      rawStrength !== null ? snapFilterStrength(rawStrength) : DEFAULT_FILTER_STRENGTH;
    return { mode, strength };
  } catch {
    return { mode: 0, strength: DEFAULT_FILTER_STRENGTH };
  }
}

export function pushDisplayFilter(mode: number, strength: number): {
  mode: number;
  strength: number;
} {
  const cleanMode = normalizeFilterMode(mode);
  const cleanStrength = snapFilterStrength(strength);
  try {
    localStorage.setItem(DISPLAY_FILTER_MODE_KEY, String(cleanMode));
    localStorage.setItem(DISPLAY_FILTER_STRENGTH_KEY, String(cleanStrength));
  } catch {
    // ignore storage errors
  }
  invoke("set_display_filter", {
    mode: cleanMode,
    strength: cleanStrength / 100,
  }).catch(() => {});
  return { mode: cleanMode, strength: cleanStrength };
}

export function getDisplayFilterPreset(mode: number): DisplayFilterPreset {
  return DISPLAY_FILTERS.find((f) => f.id === mode) ?? DISPLAY_FILTERS[0];
}
