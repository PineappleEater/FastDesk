import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import ConsoleView from "./ConsoleView";
import OrbView from "./OrbView";
import type { AppLang, ThemeMode, WorkspaceConfig } from "./types";
import {
  RADIUS_STORAGE_KEY,
  applyAccentTokens,
  applyRadiusTokens,
  applySurfaceTokens,
  loadSavedAccent,
  loadSavedRadius,
  loadSavedSurface,
  normalizeAccent,
  normalizeRadius,
  normalizeSurface,
  saveAccentLocal,
  saveRadiusLocal,
  saveSurfaceLocal,
} from "./theme";
import {
  I18nProvider,
  followsSystemLanguage,
  loadSavedLanguage,
  saveFollowsSystemLanguage,
  systemLanguage,
  normalizeLanguage,
  saveLanguageLocal,
} from "./i18n";

const THEME_STORAGE_KEY = "fastdesk_theme";
const UI_ZOOM_STORAGE_KEY = "fastdesk_ui_zoom";

function normalizeUiZoom(raw: number): number {
  if (!Number.isFinite(raw) || raw <= 0) return 1.0;
  const clamped = Math.min(1.5, Math.max(0.8, raw));
  return Math.round(clamped * 20) / 20;
}

function loadSavedZoom(): number {
  try {
    const raw = Number(localStorage.getItem(UI_ZOOM_STORAGE_KEY));
    if (Number.isFinite(raw) && raw > 0) return normalizeUiZoom(raw);
  } catch {
    // ignore
  }
  return 1.0;
}

function saveZoomLocal(raw: number): number {
  const clean = normalizeUiZoom(raw);
  try {
    localStorage.setItem(UI_ZOOM_STORAGE_KEY, String(clean));
  } catch {
    // ignore
  }
  return clean;
}

function loadSavedTheme(): ThemeMode {
  try {
    const v = localStorage.getItem(THEME_STORAGE_KEY);
    if (v === "light" || v === "dark" || v === "system") return v;
  } catch {
    // ignore
  }
  return "system";
}

function resolveTheme(mode: ThemeMode): "light" | "dark" {
  if (mode === "light" || mode === "dark") return mode;
  return window.matchMedia?.("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}

function detectInitialOs(): string {
  if (typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent)) {
    return "windows";
  }
  return "macos";
}

export default function App() {
  const [hash, setHash] = useState(window.location.hash);
  const [localOs, setLocalOs] = useState<string>(detectInitialOs);
  const [themeMode, setThemeMode] = useState<ThemeMode>(loadSavedTheme);
  const [resolvedTheme, setResolvedTheme] = useState<"light" | "dark">(() =>
    resolveTheme(loadSavedTheme())
  );
  const [accentColor, setAccentColor] = useState<string>(loadSavedAccent);
  const [surfaceColor, setSurfaceColor] = useState<string>(loadSavedSurface);
  const [language, setLanguage] = useState<AppLang>(loadSavedLanguage);
  const [systemLang, setSystemLang] = useState<boolean>(followsSystemLanguage);
  const [uiZoom, setUiZoom] = useState<number>(loadSavedZoom);
  const [uiRadius, setUiRadius] = useState<number>(loadSavedRadius);

  useEffect(() => {
    invoke<string>("local_os")
      .then((os) => {
        if (os === "windows" || os === "macos" || os === "linux") {
          setLocalOs(os);
        }
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    document.documentElement.dataset.os = localOs;
  }, [localOs]);

  useEffect(() => {
    const onHash = () => setHash(window.location.hash);
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  const isOrb = hash.startsWith("#/orb");

  useEffect(() => {
    document.body.className = isOrb ? "orb-mode" : "console-mode";
  }, [isOrb]);

  // Apply resolved data-theme attribute and keep system listener in sync
  useEffect(() => {
    const apply = (mode: ThemeMode) => {
      const res = resolveTheme(mode);
      setResolvedTheme(res);
      document.documentElement.dataset.theme = res;
    };
    apply(themeMode);

    const mq = window.matchMedia?.("(prefers-color-scheme: dark)");
    const onSystemChange = () => {
      if (themeMode === "system") apply("system");
    };
    mq?.addEventListener?.("change", onSystemChange);
    return () => mq?.removeEventListener?.("change", onSystemChange);
  }, [themeMode]);

  useEffect(() => {
    applyAccentTokens(accentColor, resolvedTheme);
  }, [accentColor, resolvedTheme]);

  useEffect(() => {
    applySurfaceTokens(surfaceColor, resolvedTheme);
  }, [surfaceColor, resolvedTheme]);

  useEffect(() => {
    applyRadiusTokens(uiRadius);
  }, [uiRadius]);

  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

  // Sync theme, accent, surface & language on startup and subscribe across main/orb windows
  useEffect(() => {
    if (!isOrb) {
      invoke("set_app_theme", { theme: themeMode }).catch(() => {});
    }
    invoke<WorkspaceConfig>("get_workspace_config")
      .then((cfg) => {
        if (cfg?.accent_color) {
          const norm = saveAccentLocal(cfg.accent_color);
          setAccentColor(norm);
        }
        if (cfg?.surface_color) {
          const norm = saveSurfaceLocal(cfg.surface_color);
          setSurfaceColor(norm);
        }
        if (systemLang) {
          if (!isOrb) handleChangeLanguage("system");
        } else if (cfg?.language) {
          const norm = saveLanguageLocal(cfg.language);
          setLanguage(norm);
        }
        if (!isOrb) {
          const targetZoom =
            typeof cfg?.ui_zoom === "number" && Number.isFinite(cfg.ui_zoom)
              ? saveZoomLocal(cfg.ui_zoom)
              : loadSavedZoom();
          setUiZoom(targetZoom);
          invoke<number>("set_app_zoom", { zoom: targetZoom }).catch(() => {});
        }
      })
      .catch(() => {});

    const unlistenThemePromise = listen<string>("fastdesk-theme-changed", (ev) => {
      const m = ev.payload;
      if (m === "light" || m === "dark" || m === "system") {
        setThemeMode(m);
      }
    });
    const unlistenAccentPromise = listen<string>("fastdesk-accent-changed", (ev) => {
      const norm = saveAccentLocal(ev.payload);
      setAccentColor(norm);
    });
    const unlistenSurfacePromise = listen<string>("fastdesk-surface-changed", (ev) => {
      const norm = saveSurfaceLocal(ev.payload);
      setSurfaceColor(norm);
    });
    const unlistenLangPromise = listen<string>("fastdesk-language-changed", (ev) => {
      const norm = saveLanguageLocal(ev.payload);
      setLanguage(norm);
    });
    const unlistenRadiusPromise = listen<number>("fastdesk-radius-changed", (ev) => {
      const clean = saveRadiusLocal(ev.payload);
      setUiRadius(clean);
    });
    const onStorage = (ev: StorageEvent) => {
      if (ev.key === RADIUS_STORAGE_KEY && ev.newValue !== null) {
        setUiRadius(normalizeRadius(ev.newValue));
      }
    };
    window.addEventListener("storage", onStorage);
    return () => {
      window.removeEventListener("storage", onStorage);
      unlistenThemePromise.then((u) => u()).catch(() => {});
      unlistenAccentPromise.then((u) => u()).catch(() => {});
      unlistenSurfacePromise.then((u) => u()).catch(() => {});
      unlistenLangPromise.then((u) => u()).catch(() => {});
      unlistenRadiusPromise.then((u) => u()).catch(() => {});
    };
  }, [isOrb]);

  function handleChangeTheme(next: ThemeMode) {
    setThemeMode(next);
    try {
      localStorage.setItem(THEME_STORAGE_KEY, next);
    } catch {
      // ignore
    }
    invoke("set_app_theme", { theme: next }).catch(() => {});
  }

  function handleChangeAccent(next: string) {
    const norm = saveAccentLocal(normalizeAccent(next));
    setAccentColor(norm);
    invoke<string>("set_app_accent", { accent: norm })
      .then((saved) => {
        const clean = saveAccentLocal(saved);
        setAccentColor(clean);
      })
      .catch(() => {});
  }

  function handleChangeSurface(next: string) {
    const norm = saveSurfaceLocal(normalizeSurface(next));
    setSurfaceColor(norm);
    invoke<string>("set_app_surface", { surface: norm })
      .then((saved) => {
        const clean = saveSurfaceLocal(saved);
        setSurfaceColor(clean);
      })
      .catch(() => {});
  }

  function handleChangeLanguage(next: AppLang | "system") {
    saveFollowsSystemLanguage(next === "system");
    setSystemLang(next === "system");
    const norm = saveLanguageLocal(next === "system" ? systemLanguage() : normalizeLanguage(next));
    setLanguage(norm);
    invoke<string>("set_app_language", { language: norm })
      .then((saved) => {
        const clean = saveLanguageLocal(saved);
        setLanguage(clean);
      })
      .catch(() => {});
  }

  function handleChangeZoom(next: number): number {
    const clean = saveZoomLocal(next);
    setUiZoom(clean);
    invoke<number>("set_app_zoom", { zoom: clean })
      .then((saved) => {
        if (typeof saved === "number" && Number.isFinite(saved)) {
          setUiZoom(saveZoomLocal(saved));
        }
      })
      .catch(() => {});
    return clean;
  }

  function handleChangeRadius(next: number) {
    const clean = saveRadiusLocal(next);
    setUiRadius(clean);
    emit("fastdesk-radius-changed", clean).catch(() => {});
  }

  return (
    <I18nProvider lang={language}>
      {isOrb ? (
        <OrbView />
      ) : (
        <ConsoleView
          localOs={localOs}
          themeMode={themeMode}
          resolvedTheme={resolvedTheme}
          onChangeTheme={handleChangeTheme}
          accentColor={accentColor}
          onChangeAccent={handleChangeAccent}
          surfaceColor={surfaceColor}
          onChangeSurface={handleChangeSurface}
          language={language}
          languageChoice={systemLang ? "system" : language}
          onChangeLanguage={handleChangeLanguage}
          uiZoom={uiZoom}
          onChangeZoom={handleChangeZoom}
          uiRadius={uiRadius}
          onChangeRadius={handleChangeRadius}
        />
      )}
    </I18nProvider>
  );
}
