import { useRef, useState } from "react";
import { ZoomIn } from "lucide-react";

export function ChromaCompare() {
  const [splitPct, setSplitPct] = useState(52);
  const [showLoupe, setShowLoupe] = useState(true);
  const boxRef = useRef<HTMLDivElement | null>(null);

  function updateFromClientX(clientX: number) {
    const el = boxRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const pct = ((clientX - rect.left) / rect.width) * 100;
    setSplitPct(Math.max(8, Math.min(92, pct)));
  }

  return (
    <section id="chroma" className="section-block">
      <div className="site-container">
        <div className="section-head">
          <h2 className="section-title">HEVC 10-bit 4:4:4 · 代码红字与中文细字不发虚</h2>
          <p className="section-desc">
            传统 4:2:0 编码会将色彩采样分辨率压缩至四分之一，在深色编辑器里的红字、蓝字和细字边缘形成彩边模糊。FastDesk 在支持硬件编解码的显卡上默认开启 10-bit 4:4:4 全色度传输。
          </p>
        </div>

        <div className="chroma-stage">
          <div className="chroma-toolbar">
            <span>左右拖动分割线，实时对比 10-bit 4:4:4 与普通 4:2:0 文本清晰度</span>
            <button
              className={`sim-pill ${showLoupe ? "active" : ""}`}
              style={{ display: "inline-flex", alignItems: "center", gap: 5, padding: "4px 9px" }}
              onClick={() => setShowLoupe((v) => !v)}
            >
              <ZoomIn size={12.5} />
              <span>{showLoupe ? "关闭 3× 边缘放大镜" : "开启 3× 边缘放大镜"}</span>
            </button>
          </div>

          <div
            ref={boxRef}
            className="chroma-slider-viewport"
            onPointerDown={(e) => {
              e.currentTarget.setPointerCapture(e.pointerId);
              updateFromClientX(e.clientX);
            }}
            onPointerMove={(e) => {
              if (e.buttons > 0) updateFromClientX(e.clientX);
            }}
          >
            {/* Base layer: 4:2:0 */}
            <div className="chroma-layer subsampled-side">
              <div className="mono" style={{ fontSize: 13.5, lineHeight: 1.75 }}>
                <div>
                  <span className="c-red">const</span> <span className="c-cyan">RENDER_PROFILE</span> = {"{"}
                </div>
                <div style={{ paddingLeft: 20 }}>
                  <span className="c-red">chroma</span>: <span className="c-green">&quot;YUV444_10BIT&quot;</span>,
                </div>
                <div style={{ paddingLeft: 20 }}>
                  <span className="c-red">refreshHz</span>: <span className="c-cyan">120</span>,
                </div>
                <div style={{ paddingLeft: 20 }}>
                  <span className="c-red">textEdge</span>: <span className="c-green">&quot;1px 无色度溢出&quot;</span>,
                </div>
                <div style={{ paddingLeft: 20 }}>
                  <span className="c-red">latencyMs</span>: <span className="c-cyan">2.4</span>,
                </div>
                <div>{"};"}</div>
              </div>

              <div className="chroma-small-ui" style={{ fontSize: 12.5, lineHeight: 1.75 }}>
                <div style={{ fontWeight: 600, color: "#cbd5e1", marginBottom: 6 }}>
                  常见 4:2:0 压缩退化
                </div>
                <div style={{ color: "#8c929e" }}>• 红字与蓝字边缘出现色度晕染</div>
                <div style={{ color: "#8c929e" }}>• 高对比细线出现灰阶毛刺</div>
                <div style={{ color: "#8c929e" }}>• 8-bit 暗部渐变出现色带</div>
              </div>
            </div>

            {/* Clipped top layer: 4:4:4 */}
            <div
              className="chroma-layer"
              style={{ clipPath: `inset(0 ${100 - splitPct}% 0 0)` }}
            >
              <div className="mono" style={{ fontSize: 13.5, lineHeight: 1.75 }}>
                <div>
                  <span className="c-red">const</span> <span className="c-cyan">RENDER_PROFILE</span> = {"{"}
                </div>
                <div style={{ paddingLeft: 20 }}>
                  <span className="c-red">chroma</span>: <span className="c-green">&quot;YUV444_10BIT&quot;</span>,
                </div>
                <div style={{ paddingLeft: 20 }}>
                  <span className="c-red">refreshHz</span>: <span className="c-cyan">120</span>,
                </div>
                <div style={{ paddingLeft: 20 }}>
                  <span className="c-red">textEdge</span>: <span className="c-green">&quot;1px 无色度溢出&quot;</span>,
                </div>
                <div style={{ paddingLeft: 20 }}>
                  <span className="c-red">latencyMs</span>: <span className="c-cyan">2.4</span>,
                </div>
                <div>{"};"}</div>
              </div>

              <div style={{ fontSize: 12.5, lineHeight: 1.75 }}>
                <div style={{ fontWeight: 600, color: "#eef0f4", marginBottom: 6 }}>
                  FastDesk 真彩 4:4:4
                </div>
                <div style={{ color: "#cbd5e1" }}>• 每个像素保留独立完整色度分量</div>
                <div style={{ color: "#cbd5e1" }}>• VideoToolbox + Metal 零拷贝直显</div>
                <div style={{ color: "#cbd5e1" }}>• 弱网可随时一键切至省流 4:2:0</div>
              </div>
            </div>

            <span className="chroma-badge-left">FastDesk 10-bit 4:4:4</span>
            <span className="chroma-badge-right">普通 4:2:0</span>

            <div className="chroma-divider" style={{ left: `${splitPct}%` }}>
              <div className="chroma-handle">↔</div>
            </div>
          </div>

          {showLoupe && (
            <div className="loupe-row">
              <div className="loupe-card">
                <span style={{ fontSize: 11.5, color: "#cbd5e1", fontWeight: 550 }}>
                  3× 边缘视角 · HEVC 10-bit 4:4:4
                </span>
                <div className="loupe-zoom-text mono">
                  <span style={{ color: "#f43f5e" }}>error[E0308]</span>:{" "}
                  <span style={{ color: "#38bdf8" }}>中文细字 &amp; Red Glyph</span>
                </div>
              </div>
              <div className="loupe-card">
                <span style={{ fontSize: 11.5, color: "#8c929e", fontWeight: 550 }}>
                  3× 边缘视角 · 普通 4:2:0 色度模糊
                </span>
                <div className="loupe-zoom-text mono">
                  <span style={{ color: "#f43f5e", filter: "blur(1.4px)" }}>error[E0308]</span>:{" "}
                  <span style={{ color: "#38bdf8", filter: "blur(1.1px)" }}>中文细字 &amp; Red Glyph</span>
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
