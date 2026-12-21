import { useEffect, useState } from "react";
import type { CSSProperties } from "react";
import { useI18n } from "../i18n";

const KEY = "fastdesk_console_transparency_v1";
const defaults = { window: 42, sidebar: 42 };
type Values = typeof defaults;
export const solidQuery = "(forced-colors: active), (prefers-contrast: more), (prefers-reduced-transparency: reduce)";
export type GlassMaterial = "mica" | "acrylic";
const MATERIAL_KEY = "fastdesk_windows_material_v1";

function load(): Values {
  const percent = (value: unknown) =>
    typeof value === "number" && Number.isFinite(value)
      ? Math.min(100, Math.max(0, Math.round(value))) : defaults.window;
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return { window: percent(saved?.window), sidebar: percent(saved?.sidebar) };
  } catch {
    return defaults;
  }
}

export function useGlassSettings() {
  const [values, setValues] = useState(load);
  const [material, updateMaterial] = useState<GlassMaterial>(() => {
    try {
      return localStorage.getItem(MATERIAL_KEY) === "mica" ? "mica" : "acrylic";
    } catch {
      return "acrylic";
    }
  });
  function setMaterial(value: GlassMaterial) {
    updateMaterial(value);
    try { localStorage.setItem(MATERIAL_KEY, value); } catch { /* session only */ }
  }
  function change(next: Values) {
    setValues(next);
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch {
      // The current window can still preview the change if storage is unavailable.
    }
  }
  const style = {
    "--window-tint": `${100 - values.window}%`,
    "--sidebar-tint": `${100 - values.sidebar}%`,
  } as CSSProperties;
  return { style, values, change, material, setMaterial };
}

export default function GlassSettings({ values, change, material, setMaterial }: {
  material?: GlassMaterial;
  setMaterial: (value: GlassMaterial) => void;
  values: Values;
  change: (next: Values) => void;
}) {
  const { tr } = useI18n();
  const [solid, setSolid] = useState(() => matchMedia(solidQuery).matches);
  useEffect(() => {
    const query = matchMedia(solidQuery);
    const update = () => setSolid(query.matches);
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);
  return (
    <section className="fd-settings-group fd-glass-settings">
      <div className="fd-accent-meta-row">
        <span className="fd-settings-group-title">{tr("透明度", "Transparency")}</span>
        {(values.window !== defaults.window || values.sidebar !== defaults.sidebar) && (
          <button type="button" className="fd-link-reset-btn" onClick={() => change(defaults)}>
            {tr("恢复默认", "Reset")}
          </button>
        )}
      </div>
      <div className="fd-settings-card">
        {material && (
          <div className="fd-settings-item">
            <span>{tr("窗口材质", "Window material")}</span>
            <div className="fd-material-options" role="group" aria-label={tr("窗口材质", "Window material")}>
              {(["acrylic", "mica"] as const).map((value) => (
                <button key={value} type="button" aria-pressed={material === value}
                  disabled={solid} onClick={() => setMaterial(value)}>
                  {value === "acrylic" ? tr("亚克力", "Acrylic") : tr("云母", "Mica")}
                </button>
              ))}
            </div>
          </div>
        )}
        {(["window", "sidebar"] as const).map((key) => {
          const label = key === "window" ? tr("主窗口", "Main Window") : tr("侧边栏", "Sidebar");
          return (
            <label key={key} className="fd-settings-item fd-transparency">
              <span>{label}</span>
              <input
                aria-label={tr(`${label}透明度`, `${label} transparency`)}
                type="range" min={0} max={100} step={1}
                value={values[key]} disabled={solid}
                aria-valuetext={`${values[key]}%`}
                onChange={(e) => change({ ...values, [key]: e.currentTarget.valueAsNumber })}
              />
              <span className="fd-num">{values[key]}%</span>
            </label>
          );
        })}
      </div>
      {solid && <span className="fd-settings-sub">
        {tr("系统辅助功能已关闭透明效果。", "System accessibility settings have disabled transparency.")}
      </span>}
    </section>
  );
}
