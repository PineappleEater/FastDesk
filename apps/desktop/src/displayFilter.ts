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
    subZh: "关闭滤镜，原始色彩与像素直出",
    subEn: "Unprocessed native color & pixels",
  },
  {
    id: 1,
    zh: "文字锐化",
    en: "Text Sharpen",
    tabEn: "Sharpen",
    shortZh: "锐化",
    shortEn: "CAS",
    subZh: "CAS 亮度锐化，清晰文字无彩边",
    subEn: "Luma-only CAS, crisp text with no fringing",
  },
  {
    id: 2,
    zh: "夜间护眼",
    en: "Night Comfort",
    tabEn: "Warm",
    shortZh: "护眼",
    shortEn: "Warm",
    subZh: "暖色温调节，柔化纯白背景眩光",
    subEn: "Warm color shift & peak-white glare relief",
  },
  {
    id: 3,
    zh: "保色相暗黑",
    en: "Smart Dark",
    tabEn: "Smart Dark",
    shortZh: "暗黑",
    shortEn: "Dark",
    subZh: "白底文档转暗色，保留图表与代码色相",
    subEn: "Invert bright docs while preserving hues",
  },
  {
    id: 4,
    zh: "暗部鲜艳",
    en: "Vivid & Shadow",
    tabEn: "Vivid",
    shortZh: "鲜艳",
    shortEn: "Vivid",
    subZh: "提亮暗部细节并增强画面鲜活度",
    subEn: "Black stabilizer shadow lift & vibrance",
  },
  {
    id: 5,
    zh: "水墨阅读",
    en: "E-Ink Paper",
    tabEn: "E-Ink",
    shortZh: "水墨",
    shortEn: "E-Ink",
    subZh: "暖纸质感单色阅读，缓解长时间用眼疲劳",
    subEn: "Warm monochrome paper reading mode",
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
