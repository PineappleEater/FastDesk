import { useRef, useState } from "react";
import { MoveHorizontal } from "lucide-react";
import { COPY, type Lang } from "../i18n";

function RenderSplitCodeView({ lang, chroma420 }: { lang: Lang; chroma420?: boolean }) {
  const c = COPY[lang].chroma;

  const codeRows = [
    { num: 1, kw: "pub fn ", id: "encode_hevc_444", sig: "(src: &D3D11Texture, pts: u64) -> Result<NaluFrame> {" },
    { num: 2, kw: "  let ", id: "cfg", sig: " = NvencConfig { bit_depth: 10, chroma: Chroma::Yuv444, fps: 120 };" },
    { num: 3, kw: "  let ", id: "nalu", sig: " = session.submit_zero_copy(src, cfg, pts)?;" },
    { num: 4, kw: "  // ", id: "", sig: c.codeComment },
    { num: 5, kw: "  Ok", id: "", sig: "(NaluFrame::sealed(nalu, /* direct_quic */ true))" },
    { num: 6, kw: "}", id: "", sig: "" },
  ];

  return (
    <div className={`cs-editor-surface ${chroma420 ? "is-420" : "is-444"}`}>
      <div className="cs-editor-chrome">
        <div className="cs-chrome-left">
          <div className="window-dots" aria-hidden="true">
            <span style={{ background: "#ff5f57" }} />
            <span style={{ background: "#febc2e" }} />
            <span style={{ background: "#28c840" }} />
          </div>
          <div className="cs-chrome-tabs">
            <span className="cs-tab active mono">nvenc_444.rs</span>
            <span className="cs-tab mono">tunnel_quic.rs</span>
            <span className="cs-tab mono">privacy_screen.mm</span>
          </div>
        </div>
        <div className="cs-chrome-badges mono">
          <span className="cs-badge red">{c.badgeWarn}</span>
          <span className="cs-badge blue">YUV 10-bit</span>
          <span className="cs-badge green">RTT 1.4ms</span>
        </div>
      </div>

      <div className="cs-editor-grid">
        <div className="cs-sidebar mono">
          <div className="cs-side-title">FASTDESK ENGINE</div>
          <div className="cs-side-file active">nvenc_444.rs</div>
          <div className="cs-side-file">videotoolbox.swift</div>
          <div className="cs-side-file">crypto_p2p.rs</div>
          <div className="cs-side-file">beacon_lan.rs</div>
          <div className="cs-side-note">
            <span>{c.sidebarNoteCtrl}</span>
            <strong style={{ color: "#38bdf8" }}>120.0 fps</strong>
          </div>
          <div className="cs-side-note">
            <span>{c.sidebarNoteHost}</span>
            <strong style={{ color: "#f87171" }}>{c.privacyReady}</strong>
          </div>
        </div>

        <div className="cs-code-col mono">
          {codeRows.map((row) => (
            <div key={row.num} className="cs-code-row">
              <span className="cs-lnum">{row.num}</span>
              <span className="cs-code-text">
                <span className="tok-kw">{row.kw}</span>
                <span className="tok-id">{row.id}</span>
                <span className="tok-sig">{row.sig}</span>
              </span>
            </div>
          ))}

          <div className="cs-dense-labels">
            <span className="lbl-crimson">{c.denseRed}</span>
            <span className="lbl-cyan">{c.denseCyan}</span>
            <span className="lbl-amber">{c.denseAmber}</span>
          </div>
        </div>
      </div>
    </div>
  );
}

export function ChromaShowcase({ lang }: { lang: Lang }) {
  const c = COPY[lang].chroma;
  const [splitPct, setSplitPct] = useState(54);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const draggingRef = useRef(false);

  function updateFromClientX(clientX: number) {
    if (!stageRef.current) return;
    const rect = stageRef.current.getBoundingClientRect();
    const pct = ((clientX - rect.left) / rect.width) * 100;
    setSplitPct(Math.max(10, Math.min(90, pct)));
  }

  return (
    <section id="chroma" className="chroma-studio-band">
      <div className="site-container">
        <div className="chroma-header-row">
          <div>
            <h2 className="chroma-heading">{c.heading}</h2>
            <p className="chroma-lead">{c.lead}</p>
          </div>
          <div className="chroma-quick-presets">
            <button
              type="button"
              className={splitPct >= 70 ? "active" : ""}
              onClick={() => setSplitPct(82)}
            >
              {c.preset444}
            </button>
            <button
              type="button"
              className={splitPct > 30 && splitPct < 70 ? "active" : ""}
              onClick={() => setSplitPct(54)}
            >
              {c.preset5050}
            </button>
            <button
              type="button"
              className={splitPct <= 30 ? "active" : ""}
              onClick={() => setSplitPct(18)}
            >
              {c.preset420}
            </button>
          </div>
        </div>

        <div
          ref={stageRef}
          className="chroma-stage"
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
            draggingRef.current = true;
            updateFromClientX(e.clientX);
          }}
          onPointerMove={(e) => {
            if (draggingRef.current) updateFromClientX(e.clientX);
          }}
          onPointerUp={(e) => {
            if (e.currentTarget.hasPointerCapture(e.pointerId)) {
              e.currentTarget.releasePointerCapture(e.pointerId);
            }
            draggingRef.current = false;
          }}
        >
          <div className="chroma-pane">
            <RenderSplitCodeView lang={lang} chroma420 />
          </div>

          <div
            className="chroma-pane chroma-overlay"
            style={{ clipPath: `inset(0 ${100 - splitPct}% 0 0)` }}
          >
            <RenderSplitCodeView lang={lang} />
          </div>

          <div className="chroma-tag left mono">{c.leftTag}</div>
          <div className="chroma-tag right mono">{c.rightTag}</div>

          <div className="chroma-divider" style={{ left: `${splitPct}%` }}>
            <div className="chroma-handle" aria-hidden="true">
              <MoveHorizontal size={14} />
            </div>
          </div>
        </div>

        <div className="chroma-loupe-strip">
          <div className="loupe-box">
            <span className="loupe-cap mono">{c.loupeCap444}</span>
            <span className="loupe-sample is-444 mono">{c.loupeSample444}</span>
          </div>
          <div className="loupe-box">
            <span className="loupe-cap mono">{c.loupeCap420}</span>
            <span className="loupe-sample is-420 mono">{c.loupeSample420}</span>
          </div>
        </div>

        <div className="chroma-stats-grid">
          <div className="chroma-stat-col">
            <div className="chroma-stat-num mono">{c.stat1Num}</div>
            <div className="chroma-stat-label">{c.stat1Label}</div>
          </div>
          <div className="chroma-stat-col">
            <div className="chroma-stat-num mono">{c.stat2Num}</div>
            <div className="chroma-stat-label">{c.stat2Label}</div>
          </div>
          <div className="chroma-stat-col">
            <div className="chroma-stat-num mono">{c.stat3Num}</div>
            <div className="chroma-stat-label">{c.stat3Label}</div>
          </div>
        </div>
      </div>
    </section>
  );
}
