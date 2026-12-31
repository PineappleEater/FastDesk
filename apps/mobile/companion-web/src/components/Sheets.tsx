import { useRef, useState } from "react";
import { Download, Folder, FileText, Lock, Power, Send, Upload, X } from "lucide-react";
import type { ClipboardItem, PeerDevice, RemoteFileEntry, StreamOptions, StreamPreset } from "../types";

function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

interface ControlCenterSheetProps {
  peer: PeerDevice;
  options: StreamOptions;
  onChangeOptions: (next: StreamOptions) => void;
  onShortcut: (name: string) => void;
  onDisconnect: () => void;
  onClose: () => void;
  onNotice: (msg: string) => void;
}

export function ControlCenterSheet({
  peer,
  options,
  onChangeOptions,
  onShortcut,
  onDisconnect,
  onClose,
  onNotice,
}: ControlCenterSheetProps) {
  const presets: { key: StreamPreset; label: string; fps: 60 | 120; c444: boolean }[] = [
    { key: "true_color_office", label: "办公 4:4:4", fps: 120, c444: true },
    { key: "smooth_low_bandwidth", label: "省流量", fps: 60, c444: false },
    { key: "low_latency_gaming", label: "高帧率 120Hz", fps: 120, c444: false },
  ];
  const resolutions = ["2560×1600", "1920×1200", "1920×1080", "3024×1890"];
  const dpiList = [100, 125, 150, 175, 200];

  return (
    <div className="sheet-backdrop" onClick={onClose}>
      <div className="sheet-panel" onClick={(e) => e.stopPropagation()}>
        <div className="sheet-handle" />
        <div className="sheet-header">
          <div style={{ minWidth: 0 }}>
            <div style={{ fontWeight: 700, fontSize: 15, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>控制中心 · {peer.hostname}</div>
            <div style={{ fontSize: 11, color: "var(--text-2)" }}>
              {peer.os} · {options.resolution} · {options.fps}Hz
            </div>
          </div>
          <button
            className="secondary-btn"
            style={{ color: "var(--danger)", borderColor: "var(--danger)", padding: "6px 10px", flexShrink: 0, whiteSpace: "nowrap" }}
            onClick={() => {
              onClose();
              onDisconnect();
            }}
          >
            <Power size={13} />
            <span>断开</span>
          </button>
        </div>

        <div className="field-group">
          <span className="field-label">画质预设</span>
          <div className="seg-row">
            {presets.map((p) => (
              <button
                key={p.key}
                className={`seg-chip ${options.preset === p.key ? "active" : ""}`}
                onClick={() => {
                  onChangeOptions({ ...options, preset: p.key, fps: p.fps, chroma444: p.c444 });
                  onNotice(`已切换至 ${p.label}`);
                }}
              >
                {p.label}
              </button>
            ))}
          </div>
        </div>

        <div className="field-group">
          <span className="field-label">分辨率与刷新率</span>
          <div className="seg-row">
            {resolutions.map((r) => (
              <button
                key={r}
                className={`seg-chip ${options.resolution === r ? "active" : ""}`}
                onClick={() => onChangeOptions({ ...options, resolution: r })}
              >
                {r}
              </button>
            ))}
            {[60, 120].map((hz) => (
              <button
                key={hz}
                className={`seg-chip ${options.fps === hz ? "active" : ""}`}
                onClick={() => onChangeOptions({ ...options, fps: hz as 60 | 120 })}
              >
                {hz} Hz
              </button>
            ))}
          </div>
        </div>

        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
          <div>
            <div style={{ fontWeight: 500 }}>HEVC 10-bit 4:4:4 采样</div>
            <div style={{ fontSize: 11, color: "var(--text-2)" }}>代码与文字边缘零色度模糊</div>
          </div>
          <button
            className={`switch-btn ${options.chroma444 ? "on" : ""}`}
            onClick={() => onChangeOptions({ ...options, chroma444: !options.chroma444 })}
          >
            <span className="switch-knob" />
          </button>
        </div>

        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
          <div>
            <div style={{ fontWeight: 500 }}>防窥</div>
            <div style={{ fontSize: 11, color: "var(--text-2)" }}>被控端物理屏幕关闭输出</div>
          </div>
          <button
            className={`switch-btn ${options.privacyScreen ? "on" : ""}`}
            onClick={() => {
              const next = !options.privacyScreen;
              onChangeOptions({ ...options, privacyScreen: next });
              onNotice(next ? "防窥已开启" : "防窥已关闭");
            }}
          >
            <span className="switch-knob" />
          </button>
        </div>

        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
          <span>静音本机播放</span>
          <button
            className={`switch-btn ${options.localMuted ? "on" : ""}`}
            onClick={() => onChangeOptions({ ...options, localMuted: !options.localMuted })}
          >
            <span className="switch-knob" />
          </button>
        </div>

        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
          <span>静音被控主机扬声器</span>
          <button
            className={`switch-btn ${options.hostMuted ? "on" : ""}`}
            onClick={() => {
              const next = !options.hostMuted;
              onChangeOptions({ ...options, hostMuted: next });
              onNotice(next ? "远端主机已静音" : "已恢复远端音频");
            }}
          >
            <span className="switch-knob" />
          </button>
        </div>

        {peer.os === "Windows" && (
          <div className="field-group">
            <span className="field-label">Windows DPI 缩放</span>
            <div className="seg-row">
              {dpiList.map((pct) => (
                <button
                  key={pct}
                  className={`seg-chip ${options.dpiPercent === pct ? "active" : ""}`}
                  onClick={() => {
                    onChangeOptions({ ...options, dpiPercent: pct });
                    onNotice(`远端 Windows DPI 已设为 ${pct}%`);
                  }}
                >
                  {pct}%
                </button>
              ))}
            </div>
          </div>
        )}

        <div className="field-group">
          <span className="field-label">系统快捷指令</span>
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(84px, 1fr))", gap: 6 }}>
            <button className="secondary-btn" style={{ padding: "8px 6px", fontSize: 11 }} onClick={() => { onShortcut("ctrl_alt_del"); onClose(); }}>
              Ctrl+Alt+Del
            </button>
            <button className="secondary-btn" style={{ padding: "8px 6px", fontSize: 11 }} onClick={() => { onShortcut("taskmgr"); onClose(); }}>
              任务管理器
            </button>
            <button className="secondary-btn" style={{ padding: "8px 6px", fontSize: 11 }} onClick={() => { onShortcut("win_l"); onClose(); }}>
              <Lock size={12} />
              <span>锁屏</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

interface FileTransferSheetProps {
  peer: PeerDevice;
  files: RemoteFileEntry[];
  onUploadFile: (dir: "::desktop" | "::downloads" | "::documents", file: File) => void;
  onClose: () => void;
  onNotice: (msg: string) => void;
}

export function FileTransferSheet({
  peer,
  files,
  onUploadFile,
  onClose,
  onNotice,
}: FileTransferSheetProps) {
  const [dir, setDir] = useState<"::desktop" | "::downloads" | "::documents">("::desktop");
  const inputRef = useRef<HTMLInputElement | null>(null);
  const filtered = files.filter((f) => f.dir === dir);

  return (
    <div className="sheet-backdrop" onClick={onClose}>
      <div className="sheet-panel" onClick={(e) => e.stopPropagation()}>
        <div className="sheet-handle" />
        <div className="sheet-header">
          <div style={{ fontWeight: 700, fontSize: 15 }}>文件传输 · {peer.hostname}</div>
          <div style={{ display: "flex", gap: 6, flexShrink: 0, alignItems: "center" }}>
            <input
              ref={inputRef}
              type="file"
              style={{ display: "none" }}
              onChange={(e) => {
                const file = e.target.files?.[0];
                if (file) {
                  onUploadFile(dir, file);
                  onNotice(`已通过 Sidecar 上传 ${file.name}`);
                }
                e.target.value = "";
              }}
            />
            <button className="primary-btn" style={{ width: "auto", padding: "6px 12px", fontSize: 12, flexShrink: 0, whiteSpace: "nowrap" }} onClick={() => inputRef.current?.click()}>
              <Upload size={13} />
              <span>上传</span>
            </button>
            <button className="icon-btn" style={{ width: 30, height: 30 }} onClick={onClose}>
              <X size={14} />
            </button>
          </div>
        </div>

        <div className="seg-row">
          {(
            [
              ["::desktop", "桌面"],
              ["::downloads", "下载"],
              ["::documents", "文档"],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              className={`seg-chip ${dir === key ? "active" : ""}`}
              onClick={() => setDir(key)}
            >
              {label}
            </button>
          ))}
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
          {filtered.map((entry) => (
            <div
              key={entry.path}
              style={{
                display: "flex",
                alignItems: "center",
                gap: 10,
                padding: "9px 11px",
                borderRadius: 11,
                background: "var(--bg-subtle)",
              }}
            >
              {entry.is_dir ? <Folder size={16} color="var(--accent)" /> : <FileText size={16} color="var(--text-2)" />}
              <div style={{ flex: 1, minWidth: 0 }}>
                <div style={{ fontSize: 12, fontWeight: 500, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {entry.name}
                </div>
                <div style={{ fontSize: 10, color: "var(--text-2)" }}>
                  {entry.is_dir ? "文件夹" : formatBytes(entry.size)} · {entry.modified}
                </div>
              </div>
              {!entry.is_dir && (
                <button
                  className="secondary-btn"
                  style={{ padding: "5px 8px", fontSize: 11 }}
                  onClick={() => onNotice(`已拉取 ${entry.name} (${formatBytes(entry.size)})`)}
                >
                  <Download size={12} />
                </button>
              )}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

interface ClipboardSheetProps {
  peer: PeerDevice;
  items: ClipboardItem[];
  onPushText: (text: string) => void;
  onPullRemote: () => void;
  onClose: () => void;
}

export function ClipboardSheet({
  peer,
  items,
  onPushText,
  onPullRemote,
  onClose,
}: ClipboardSheetProps) {
  const [draft, setDraft] = useState("");

  return (
    <div className="sheet-backdrop" onClick={onClose}>
      <div className="sheet-panel" onClick={(e) => e.stopPropagation()}>
        <div className="sheet-handle" />
        <div className="sheet-header">
          <div style={{ fontWeight: 700, fontSize: 15 }}>剪贴板 · {peer.hostname}</div>
          <button className="icon-btn" style={{ width: 28, height: 28 }} onClick={onClose}>
            <X size={14} />
          </button>
        </div>

        <div className="btn-row">
          <button
            className="primary-btn"
            style={{ padding: "8px 10px", fontSize: 12 }}
            onClick={async () => {
              const txt = (await navigator.clipboard?.readText().catch(() => "")) || "FastDesk clipboard check";
              onPushText(txt);
            }}
          >
            发送手机剪贴板
          </button>
          <button className="secondary-btn" onClick={onPullRemote}>
            拉取桌面剪贴板
          </button>
        </div>

        <div className="field-input-wrap">
          <input
            className="field-input"
            placeholder="输入文本推送至桌面..."
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
          />
          <button
            className="secondary-btn"
            style={{ padding: "5px 10px", fontSize: 11 }}
            disabled={!draft.trim()}
            onClick={() => {
              onPushText(draft.trim());
              setDraft("");
            }}
          >
            <Send size={12} />
            <span>推送</span>
          </button>
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
          {items.map((item) => (
            <div
              key={item.id}
              style={{
                padding: "8px 10px",
                borderRadius: 10,
                background: "var(--bg-subtle)",
              }}
            >
              <div style={{ display: "flex", justifyContent: "space-between", fontSize: 10, color: "var(--text-2)", marginBottom: 3 }}>
                <span style={{ color: "var(--accent)", fontWeight: 600 }}>{item.direction}</span>
                <span>{item.time}</span>
              </div>
              <div style={{ fontSize: 12, wordBreak: "break-word" }}>{item.content}</div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
