import { useCallback, useEffect, useState } from "react";
import { MotionConfig } from "motion/react";
import { AdvantagesSection } from "./components/AdvantagesSection";
import { ChromaShowcase } from "./components/ChromaShowcase";
import { DocsPage } from "./components/DocsPage";
import { DOWNLOAD_ITEMS, DownloadSection } from "./components/DownloadSection";
import { HeroDesktopDemo } from "./components/HeroDesktopDemo";
import { MobileDeviceShowcase } from "./components/MobileDeviceShowcase";
import { detectVisitorOs, Navbar, type PlatformKind, type SitePage } from "./components/Navbar";
import { PrivacyPage } from "./components/PrivacyPage";
import { COPY, type Lang } from "./i18n";
import { runViewTransition } from "./lib/motion";

function detectInitialLang(): Lang {
  // Links such as /?lang=en from the READMEs open the matching language.
  const asked = new URLSearchParams(window.location.search).get("lang")?.toLowerCase();
  if (asked?.startsWith("zh")) return "zh";
  if (asked?.startsWith("en")) return "en";
  try {
    const saved = localStorage.getItem("fastdesk_lang");
    if (saved === "zh" || saved === "en") return saved;
  } catch {}
  return navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en";
}

function readPageFromLocation(): SitePage {
  const path = window.location.pathname;
  if (path.startsWith("/docs")) return "docs";
  if (path.startsWith("/privacy")) return "privacy";
  return "home";
}

export default function App() {
  const [theme, setTheme] = useState<"light" | "dark">("light");
  const [lang, setLang] = useState<Lang>(() => detectInitialLang());
  const [detectedOs] = useState<PlatformKind>(() => detectVisitorOs());
  const [page, setPage] = useState<SitePage>(() => readPageFromLocation());

  const copy = COPY[lang];

  function toggleLang() {
    // Drop ?lang= so a reload keeps the visitor's own choice.
    const url = new URL(window.location.href);
    if (url.searchParams.has("lang")) {
      url.searchParams.delete("lang");
      window.history.replaceState(window.history.state, "", url);
    }
    setLang((l) => (l === "zh" ? "en" : "zh"));
  }

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  useEffect(() => {
    document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
    document.title = page === "privacy" ? copy.privacy.pageTitle : copy.pageTitle;
    document.querySelector('meta[name="description"]')?.setAttribute("content", copy.pageDescription);
    try {
      localStorage.setItem("fastdesk_lang", lang);
    } catch {}
  }, [lang, page, copy.pageTitle, copy.pageDescription, copy.privacy.pageTitle]);

  useEffect(() => {
    const onPopState = () => {
      runViewTransition(() => setPage(readPageFromLocation()));
    };
    window.addEventListener("popstate", onPopState);
    return () => window.removeEventListener("popstate", onPopState);
  }, []);

  // The page renders after the browser has looked for the anchor, so links such
  // as /#downloads need one more scroll.
  useEffect(() => {
    const id = window.location.hash.slice(1);
    if (id) document.getElementById(id)?.scrollIntoView({ behavior: "instant", block: "start" });
  }, []);

  const navigateTo = useCallback((targetPage: SitePage, hash?: string) => {
    const cleanHash = hash ? hash.replace(/^#/, "") : "";
    const basePath =
      targetPage === "docs" ? "/docs" : targetPage === "privacy" ? "/privacy" : "/";
    const nextUrl = `${basePath}${cleanHash ? `#${cleanHash}` : ""}`;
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
        onToggleLang={toggleLang}
        detectedOs={detectedOs}
        downloadHref={primaryItem.url}
        activePage={page}
        onNavigate={navigateTo}
      />
      <main>
        {page === "docs" ? (
          <DocsPage lang={lang} onBackHome={() => navigateTo("home")} />
        ) : page === "privacy" ? (
          <PrivacyPage
            lang={lang}
            onBackHome={() => navigateTo("home")}
            onOpenDocs={() => navigateTo("docs")}
          />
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
            <a
              href="/privacy"
              className="footer-docs-link"
              onClick={(e) => {
                e.preventDefault();
                navigateTo("privacy");
              }}
            >
              {copy.footer.privacyLink}
            </a>
            <span>{copy.footer.right}</span>
          </div>
        </div>
      </footer>
    </MotionConfig>
  );
}
