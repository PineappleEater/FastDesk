import { useState } from "react";
import { ArrowLeftRight, ArrowRight, Cpu, Lock, ShieldCheck, Zap } from "lucide-react";
import { COPY, type Lang } from "../i18n";

type HopKind = "lan" | "campus" | "quic" | "selfhost";

const HIGHLIGHT_ICONS = [Zap, Cpu, ArrowLeftRight, ShieldCheck];

const FLOW_DURATION: Record<HopKind, string> = {
  lan: "1.35s",
  campus: "1.75s",
  quic: "2.2s",
  selfhost: "2.6s",
};

interface HardwareDevice {
  name: string;
  role: string;
  os: "mac" | "win";
  isHost: boolean;
}

function HardwareMini({
  device,
  streamingBadge,
  controllingBadge,
}: {
  device: HardwareDevice;
  streamingBadge: string;
  controllingBadge: string;
}) {
  const hostWallpaper = device.os === "mac" ? "/wallpapers/mac-alpine.jpg" : "/wallpapers/win-studio.jpg";
  const remoteWallpaper = device.os === "mac" ? "/wallpapers/win-studio.jpg" : "/wallpapers/mac-alpine.jpg";

  const screenContent = (
    <div
      className="topo-hw-screen"
      style={{ backgroundImage: `url(${hostWallpaper})` }}
    >
      {!device.isHost ? (
        <div className="topo-screen-remote-win">
          <div className="topo-remote-chrome">
            <span className="topo-dot" style={{ background: "#ff5f57" }} />
            <span className="topo-dot" style={{ background: "#febc2e" }} />
            <span className="topo-dot" style={{ background: "#28c840" }} />
            <span className="topo-remote-hz mono">120Hz</span>
          </div>
          <div
            className="topo-remote-feed"
            style={{ backgroundImage: `url(${remoteWallpaper})` }}
          />
        </div>
      ) : null}

      <div className={`topo-screen-badge ${device.isHost ? "is-host" : "is-ctrl"}`}>
        <span className="topo-badge-dot" />
        <span>{device.isHost ? streamingBadge : controllingBadge}</span>
      </div>
    </div>
  );

  return (
    <div className="topo-hw-col">
      {device.os === "mac" ? (
        <div className="topo-mac-shell" aria-hidden="true">
          <div className="topo-mac-lid">
            <div className="topo-mac-notch" />
            {screenContent}
          </div>
          <div className="topo-mac-base">
            <div className="topo-mac-lip" />
          </div>
        </div>
      ) : (
        <div className="topo-mon-shell" aria-hidden="true">
          <div className="topo-mon-frame">{screenContent}</div>
          <div className="topo-mon-neck" />
          <div className="topo-mon-foot" />
        </div>
      )}

      <div className="topo-hw-meta">
        <strong className="topo-node-name">{device.name}</strong>
        <span className={`topo-role-pill ${device.isHost ? "is-host" : "is-ctrl"}`}>
          {device.isHost ? <span className="status-dot-green" /> : null}
          <span>{device.role}</span>
        </span>
      </div>
    </div>
  );
}

export function AdvantagesSection({
  lang,
  onOpenDocs,
}: {
  lang: Lang;
  onOpenDocs: (hash?: string) => void;
}) {
  const c = COPY[lang].adv;
  const [hopId, setHopId] = useState<HopKind>("lan");
  const [reversed, setReversed] = useState(false);

  const activeHop = c.hops.find((s) => s.id === hopId) ?? c.hops[0];
  const usesRelay = activeHop.id === "selfhost";
  const flowDur = FLOW_DURATION[activeHop.id];

  const leftDevice: HardwareDevice = reversed
    ? { name: "RTX-5090 Workstation", role: c.roleController, os: "win", isHost: false }
    : { name: "MacBook Pro M4", role: c.roleController, os: "mac", isHost: false };
  const rightDevice: HardwareDevice = reversed
    ? { name: "MacBook Pro M4", role: c.roleHost, os: "mac", isHost: true }
    : { name: "RTX-5090 Workstation", role: c.roleHost, os: "win", isHost: true };

  return (
    <section id="advantages" className="section-subtle">
      <div className="site-container adv-stack">
        <div className="adv-center-head">
          <h2 className="section-heading">{c.sectionTitle}</h2>
          <p className="section-lead">{c.sectionLead}</p>
        </div>

        <div className="adv-highlights-grid">
          {c.highlights.map((item, idx) => {
            const Icon = HIGHLIGHT_ICONS[idx % HIGHLIGHT_ICONS.length];
            return (
              <div key={item.title} className="adv-highlight-card">
                <div className="adv-highlight-icon" aria-hidden="true">
                  <Icon size={16} />
                </div>
                <div className="adv-highlight-body">
                  <h3>{item.title}</h3>
                  <p>{item.desc}</p>
                </div>
              </div>
            );
          })}
        </div>

        <div className="bento-topo-card">
          <div className="adv-split-head">
            <div>
              <h3 className="adv-topo-title">{c.heading}</h3>
              <p className="adv-topo-lead">{c.lead}</p>
            </div>
            <button
              type="button"
              className="btn-secondary-flat"
              onClick={() => setReversed((r) => !r)}
            >
              <ArrowLeftRight size={13.5} />
              <span>{c.flipDirection}</span>
            </button>
          </div>

          <div className="path-tabs" role="tablist" aria-label="Network topology">
            {c.hops.map((s) => (
              <button
                key={s.id}
                type="button"
                role="tab"
                aria-selected={hopId === s.id}
                className={`path-tab ${hopId === s.id ? "active" : ""}`}
                onClick={() => setHopId(s.id)}
              >
                <span>{s.label}</span>
                <span className="mono path-tab-rtt">{s.rtt}</span>
              </button>
            ))}
          </div>

          <div
            className="topo-canvas"
            style={{ ["--flow-dur" as string]: flowDur }}
          >
            <div className="topo-grid">
              <HardwareMini
                device={leftDevice}
                streamingBadge={c.streamingBadge}
                controllingBadge={c.controllingBadge}
              />

              <div className="topo-bridge">
                <svg viewBox="0 0 380 124" className="topo-svg" aria-hidden="true">
                  <defs>
                    <linearGradient id="topoVidGrad" x1="0%" y1="0%" x2="100%" y2="0%">
                      <stop offset="0%" stopColor="#0071e3" />
                      <stop offset="100%" stopColor="#38bdf8" />
                    </linearGradient>
                    <linearGradient id="topoInGrad" x1="0%" y1="0%" x2="100%" y2="0%">
                      <stop offset="0%" stopColor="#16a34a" />
                      <stop offset="100%" stopColor="#34d399" />
                    </linearGradient>
                    <linearGradient id="topoRelayGrad" x1="0%" y1="0%" x2="100%" y2="0%">
                      <stop offset="0%" stopColor="#d97706" />
                      <stop offset="100%" stopColor="#f59e0b" />
                    </linearGradient>
                  </defs>

                  {!usesRelay ? (
                    <>
                      <path
                        className="topo-track-base is-video"
                        d="M 10 42 C 110 14, 270 14, 370 42"
                      />
                      <path
                        className="topo-pulse-path is-video"
                        d="M 10 42 C 110 14, 270 14, 370 42"
                      />
                      <circle cx="10" cy="42" r="3" fill="#0071e3" />
                      <circle cx="370" cy="42" r="3" fill="#38bdf8" />

                      <path
                        className="topo-track-base is-input"
                        d="M 10 82 C 110 110, 270 110, 370 82"
                      />
                      <path
                        className="topo-pulse-path is-input"
                        d="M 10 82 C 110 110, 270 110, 370 82"
                      />
                      <circle cx="10" cy="82" r="3" fill="#16a34a" />
                      <circle cx="370" cy="82" r="3" fill="#34d399" />
                    </>
                  ) : (
                    <>
                      <path
                        className="topo-track-base is-relay"
                        d="M 10 44 Q 100 22, 190 62 T 370 44"
                      />
                      <path
                        className="topo-pulse-path is-relay is-rev"
                        d="M 10 44 Q 100 22, 190 62 T 370 44"
                      />
                      <path
                        className="topo-track-base is-relay"
                        d="M 10 80 Q 100 102, 190 62 T 370 80"
                      />
                      <path
                        className="topo-pulse-path is-relay is-fwd"
                        d="M 10 80 Q 100 102, 190 62 T 370 80"
                      />
                      <circle cx="10" cy="44" r="2.8" fill="#d97706" />
                      <circle cx="370" cy="44" r="2.8" fill="#f59e0b" />
                      <circle cx="10" cy="80" r="2.8" fill="#d97706" />
                      <circle cx="370" cy="80" r="2.8" fill="#f59e0b" />
                    </>
                  )}
                </svg>

                <div className="topo-lane-tag is-top mono">
                  ← {c.laneVideo}
                </div>

                {!usesRelay ? (
                  <div className="topo-center-pill mono">
                    <span className="status-dot-green" />
                    <span>{c.wireDirectLabel(activeHop.rtt)}</span>
                  </div>
                ) : (
                  <div className="topo-relay-node">
                    <Lock size={13} className="topo-relay-lock" />
                    <div className="topo-relay-text">
                      <strong>{c.blindRelayBox}</strong>
                      <span className="mono">{c.relayCipher}</span>
                    </div>
                  </div>
                )}

                <div className="topo-lane-tag is-bottom mono">
                  {c.laneInput} →
                </div>
              </div>

              <HardwareMini
                device={rightDevice}
                streamingBadge={c.streamingBadge}
                controllingBadge={c.controllingBadge}
              />
            </div>

            <p className="topo-wire-desc">{activeHop.desc}</p>
          </div>
        </div>

        <div className="adv-docs-bar">
          <span>{c.docsBarText}</span>
          <button
            type="button"
            className="btn-secondary-flat"
            onClick={() => onOpenDocs("architecture")}
          >
            <span>{c.docsBarCta}</span>
            <ArrowRight size={13.5} />
          </button>
        </div>
      </div>
    </section>
  );
}
