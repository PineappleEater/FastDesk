import { useCallback, useEffect, useState } from "react";
import { MotionConfig } from "motion/react";
import { AdvantagesSection } from "./components/AdvantagesSection";
import { ChromaShowcase } from "./components/ChromaShowcase";
import { DocsPage } from "./components/DocsPage";
import { DOWNLOAD_ITEMS, DownloadSection } from "./components/DownloadSection";
import { HeroDesktopDemo } from "./components/HeroDesktopDemo";
import { MobileDeviceShowcase } from "./components/MobileDeviceShowcase";
import { detectVisitorOs, Navbar, type PlatformKind } from "./components/Navbar";
import { COPY, type Lang } from "./i18n";
import { runViewTransition } from "./lib/motion";

function detectInitialLang(): Lang {
  try {
    const saved = localStorage.getItem("fastdesk_lang");
    if (saved === "zh" || saved === "en") return saved;
  } catch {}
  return navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en";
}

function readPageFromLocation(): "home" | "docs" {
  return window.location.pathname.startsWith("/docs") ? "docs" : "home";
}

export default function App() {
  const [theme, setTheme] = useState<"light" | "dark">("light");
  const [lang, setLang] = useState<Lang>(() => detectInitialLang());
  const [detectedOs] = useState<PlatformKind>(() => detectVisitorOs());
  const [page, setPage] = useState<"home" | "docs">(() => readPageFromLocation());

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

  useEffect(() => {
    const onPopState = () => {
      runViewTransition(() => setPage(readPageFromLocation()));
    };
    window.addEventListener("popstate", onPopState);
    return () => window.removeEventListener("popstate", onPopState);
  }, []);

  const navigateTo = useCallback((targetPage: "home" | "docs", hash?: string) => {
    const cleanHash = hash ? hash.replace(/^#/, "") : "";
    const nextUrl = targetPage === "docs" ? `/docs${cleanHash ? `#${cleanHash}` : ""}` : `/${cleanHash ? `#${cleanHash}` : ""}`;
    window.history.pushState(null, "", nextUrl);
    const applyRoute = () => {
      setPage(targetPage);
    };
    if (cleanHash && targetPage === page) {
      document.getElementById(cleanHash)?.scrollIntoView({ behavior: "smooth", block: "start" });
      return;
    }
    runViewTransition(applyRoute);
    window.setTimeout(() => {
      if (cleanHash) {
        document.getElementById(cleanHash)?.scrollIntoView({ behavior: "smooth", block: "start" });
      } else {
        window.scrollTo({ top: 0, behavior: "instant" });
      }
    }, 35);
  }, [page]);

  const primaryItem =
    DOWNLOAD_ITEMS.find((d) => d.id === detectedOs) ?? DOWNLOAD_ITEMS[0];

  return (
    <MotionConfig reducedMotion="user">
      <Navbar
        theme={theme}
        onToggleTheme={() =>
          runViewTransition(() => setTheme((t) => (t === "light" ? "dark" : "light")))
        }
        lang={lang}
        onToggleLang={() => setLang((l) => (l === "zh" ? "en" : "zh"))}
        detectedOs={detectedOs}
        downloadHref={primaryItem.url}
        activePage={page}
        onNavigate={navigateTo}
      />
      <main>
        {page === "docs" ? (
          <DocsPage lang={lang} onBackHome={() => navigateTo("home")} />
        ) : (
          <>
            <HeroDesktopDemo lang={lang} detectedOs={detectedOs} downloadHref={primaryItem.url} />
            <MobileDeviceShowcase lang={lang} />
            <ChromaShowcase lang={lang} />
            <AdvantagesSection lang={lang} onOpenDocs={(hash) => navigateTo("docs", hash)} />
            <DownloadSection lang={lang} detectedOs={detectedOs} onOpenDocs={(hash) => navigateTo("docs", hash)} />
          </>
        )}
      </main>
      <footer className="site-footer">
        <div className="site-container site-footer-inner">
          <span className="mono">{copy.footer.left}</span>
          <div className="site-footer-links">
            <a
              href="/docs"
              className="footer-docs-link"
              onClick={(e) => {
                e.preventDefault();
                navigateTo("docs");
              }}
            >
              {copy.footer.docsLink}
            </a>
            <span>{copy.footer.right}</span>
          </div>
        </div>
      </footer>
    </MotionConfig>
  );
}
