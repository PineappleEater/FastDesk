import { useEffect, useState } from "react";
import { AdvantagesSection } from "./components/AdvantagesSection";
import { ChromaShowcase } from "./components/ChromaShowcase";
import { DOWNLOAD_ITEMS, DownloadSection } from "./components/DownloadSection";
import { HeroDesktopDemo } from "./components/HeroDesktopDemo";
import { MobileDeviceShowcase } from "./components/MobileDeviceShowcase";
import { detectVisitorOs, Navbar, type PlatformKind } from "./components/Navbar";
import { COPY, type Lang } from "./i18n";

function detectInitialLang(): Lang {
  try {
    const saved = localStorage.getItem("fastdesk_lang");
    if (saved === "zh" || saved === "en") return saved;
  } catch {}
  return navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en";
}

export default function App() {
  const [theme, setTheme] = useState<"light" | "dark">("light");
  const [lang, setLang] = useState<Lang>(() => detectInitialLang());
  const [detectedOs] = useState<PlatformKind>(() => detectVisitorOs());

  const copy = COPY[lang];

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  useEffect(() => {
    document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
    document.title = copy.pageTitle;
    try {
      localStorage.setItem("fastdesk_lang", lang);
    } catch {}
  }, [lang, copy.pageTitle]);

  const primaryItem =
    DOWNLOAD_ITEMS.find((d) => d.id === detectedOs) ?? DOWNLOAD_ITEMS[0];

  return (
    <>
      <Navbar
        theme={theme}
        onToggleTheme={() => setTheme((t) => (t === "light" ? "dark" : "light"))}
        lang={lang}
        onToggleLang={() => setLang((l) => (l === "zh" ? "en" : "zh"))}
        detectedOs={detectedOs}
        downloadHref={primaryItem.url}
      />
      <main>
        <HeroDesktopDemo lang={lang} detectedOs={detectedOs} downloadHref={primaryItem.url} />
        <MobileDeviceShowcase lang={lang} />
        <ChromaShowcase lang={lang} />
        <AdvantagesSection lang={lang} />
        <DownloadSection lang={lang} detectedOs={detectedOs} />
      </main>
      <footer className="site-footer">
        <div className="site-container site-footer-inner">
          <span className="mono">{copy.footer.left}</span>
          <span>{copy.footer.right}</span>
        </div>
      </footer>
    </>
  );
}
