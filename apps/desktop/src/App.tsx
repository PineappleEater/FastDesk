import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import ConsoleView from "./ConsoleView";
import OrbView from "./OrbView";
import type { ThemeMode } from "./types";

const THEME_STORAGE_KEY = "fastdesk_theme";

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

  // Sync theme on startup (from main console window) and subscribe across windows
  useEffect(() => {
    if (!isOrb) {
      invoke("set_app_theme", { theme: themeMode }).catch(() => {});
    }
    const unlistenPromise = listen<string>("fastdesk-theme-changed", (ev) => {
      const m = ev.payload;
      if (m === "light" || m === "dark" || m === "system") {
        setThemeMode(m);
      }
    });
    return () => {
      unlistenPromise.then((u) => u()).catch(() => {});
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

  return isOrb ? (
    <OrbView />
  ) : (
    <ConsoleView
      localOs={localOs}
      themeMode={themeMode}
      resolvedTheme={resolvedTheme}
      onChangeTheme={handleChangeTheme}
    />
  );
}
