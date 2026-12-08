import { Download, ExternalLink, Laptop, Monitor, Smartphone } from "lucide-react";
import { motion } from "motion/react";
import { COPY, type Lang } from "../i18n";
import { APPLE_EASE, REVEAL_VIEWPORT, TWEEN_REVEAL } from "../lib/motion";
import { FastDeskMark, primaryDownloadLabel, type PlatformKind } from "./Navbar";

const RELEASES_BASE = "https://github.com/PineappleEater/FastDesk/releases/latest/download";

export interface DownloadItem {
  id: PlatformKind;
  fileName: string;
  url: string;
}

export const DOWNLOAD_ITEMS: DownloadItem[] = [
  {
    id: "mac",
    fileName: "FastDesk-macOS-arm64.dmg",
    url: `${RELEASES_BASE}/FastDesk-macOS-arm64.dmg`,
  },
  {
    id: "windows",
    fileName: "FastDesk-Setup-x64.exe",
    url: `${RELEASES_BASE}/FastDesk-Setup-x64.exe`,
  },
  {
    id: "android",
    fileName: "FastDesk-Android-universal.apk",
    url: `${RELEASES_BASE}/FastDesk-Android-universal.apk`,
  },
  {
    id: "ios",
    fileName: "FastDesk-iOS.ipa",
    url: `${RELEASES_BASE}/FastDesk-iOS.ipa`,
  },
];

function iconFor(id: PlatformKind) {
  if (id === "mac") return <Laptop size={16} color="var(--text-2)" />;
  if (id === "windows") return <Monitor size={16} color="var(--text-2)" />;
  return <Smartphone size={16} color="var(--text-2)" />;
}

export function DownloadSection({
  lang,
  detectedOs,
  onOpenDocs,
}: {
  lang: Lang;
  detectedOs: PlatformKind;
  onOpenDocs?: (hash?: string) => void;
}) {
  const c = COPY[lang].dl;
  const primary = DOWNLOAD_ITEMS.find((d) => d.id === detectedOs) ?? DOWNLOAD_ITEMS[0];
  const primaryCopy = c.items[primary.id];

  return (
    <section id="downloads" className="section-main">
      <div className="site-container">
        <motion.div
          className="dl-hero-center"
          initial={{ opacity: 0, y: 14 }}
          whileInView={{ opacity: 1, y: 0 }}
          viewport={REVEAL_VIEWPORT}
          transition={TWEEN_REVEAL}
        >
          <div className="dl-icon-tile">
            <FastDeskMark size={30} />
          </div>
          <h2 className="section-heading" style={{ textAlign: "center" }}>
            {c.heading}
          </h2>
          <p className="section-lead" style={{ textAlign: "center", marginInline: "auto" }}>
            {c.lead}
          </p>
          <a className="btn-primary-ink" href={primary.url}>
            <Download size={14} />
            <span>{primaryDownloadLabel(detectedOs, lang)} ({primaryCopy.spec})</span>
          </a>
        </motion.div>

        <div className="dl-grid">
          {DOWNLOAD_ITEMS.map((item, idx) => {
            const isRec = item.id === detectedOs;
            const itemCopy = c.items[item.id];
            return (
              <motion.div
                key={item.id}
                className={`dl-cell ${isRec ? "recommended" : ""}`}
                initial={{ opacity: 0, y: 14 }}
                whileInView={{ opacity: 1, y: 0 }}
                viewport={REVEAL_VIEWPORT}
                transition={{ duration: 0.36, delay: idx * 0.045, ease: APPLE_EASE }}
              >
                <div className="dl-cell-top">
                  {iconFor(item.id)}
                  <span className="dl-role-tag">{isRec ? c.recommendedTag : itemCopy.role}</span>
                </div>
                <h3 className="dl-cell-name">{itemCopy.name}</h3>
                <div className="mono dl-cell-spec">{itemCopy.spec}</div>
                <p className="dl-cell-note">{itemCopy.note}</p>
                <a className="dl-cell-link" href={item.url}>
                  <Download size={13} />
                  <span>{c.downloadExtPrefix} {item.fileName.split(".").pop()?.toUpperCase()}</span>
                </a>
              </motion.div>
            );
          })}
        </div>

        <div className="dl-bottom-note">
          <span>{c.bottomNote}</span>
          <div className="dl-bottom-links">
            {onOpenDocs ? (
              <a
                href="/docs#quickstart"
                className="dl-releases-link"
                onClick={(e) => {
                  e.preventDefault();
                  onOpenDocs("quickstart");
                }}
              >
                <span>{c.docsLink}</span>
              </a>
            ) : null}
            <a
              href="https://github.com/PineappleEater/FastDesk/releases"
              target="_blank"
              rel="noreferrer"
              className="dl-releases-link"
            >
              <span>{c.allReleases}</span>
              <ExternalLink size={11.5} />
            </a>
          </div>
        </div>
      </div>
    </section>
  );
}
