import { useEffect, useState } from "react";
import { BidirectionalSection } from "./components/BidirectionalSection";
import { ChromaCompare } from "./components/ChromaCompare";
import { DOWNLOAD_ITEMS, DownloadSection } from "./components/DownloadSection";
import { HeroStage } from "./components/HeroStage";
import { detectVisitorOs, Navbar, type PlatformKind } from "./components/Navbar";
import { PathTopologyDemo } from "./components/PathTopologyDemo";
import { SecurityAndSkillSection } from "./components/SecurityAndSkillSection";

export default function App() {
  const [theme, setTheme] = useState<"light" | "dark">("light");
  const [detectedOs] = useState<PlatformKind>(() => detectVisitorOs());

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  const primaryItem =
    DOWNLOAD_ITEMS.find((d) => d.id === detectedOs) ?? DOWNLOAD_ITEMS[0];

  return (
    <>
      <Navbar
        theme={theme}
        onToggleTheme={() => setTheme((t) => (t === "light" ? "dark" : "light"))}
        detectedOs={detectedOs}
        downloadHref={primaryItem.url}
      />
      <main>
        <HeroStage detectedOs={detectedOs} downloadHref={primaryItem.url} />
        <ChromaCompare />
        <PathTopologyDemo />
        <BidirectionalSection />
        <SecurityAndSkillSection />
        <DownloadSection detectedOs={detectedOs} />
      </main>
      <footer className="site-container site-footer">
        <span className="mono">
          FastDesk v0.1.0 · HEVC 10-bit 4:4:4 · End-to-End QUIC P2P
        </span>
        <span>macOS · Windows · iOS · Android</span>
      </footer>
    </>
  );
}
