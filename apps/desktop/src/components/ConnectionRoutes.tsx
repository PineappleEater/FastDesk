import { useEffect, useRef, useState } from "react";
import { CircleAlert, CircleCheck, History, LoaderCircle, X } from "lucide-react";
import { useI18n } from "../i18n";
import type { ConnectStageEvent, PeerDevice } from "../types";

type Translator = (zh: string, en: string) => string;
type Row = { ms: number; icon: string; text: string; detail: string };

export function addStage(events: ConnectStageEvent[], next: ConnectStageEvent) {
  const last = events.at(-1);
  if (!last || last.session_seq !== next.session_seq) return [next];
  if (last.status !== "running") return events;
  // Repeated path samples update the same line, without scrolling on every RTT.
  if (last.milestone === next.milestone && last.link_mode === next.link_mode)
    return [...events.slice(0, -1), next];
  return [...events.slice(-31), next];
}

function route(e: ConnectStageEvent, tr: Translator) {
  const mode = e.link_mode;
  const name = mode === "relay" ? tr("中继", "Relay") : mode === "lan" ? tr("局域网", "LAN")
    : mode === "tailscale" ? "Tailscale" : mode === "campus" ? tr("校园网", "Campus")
    : mode === "probing" ? "" : "P2P";
  return [name, e.rtt_ms == null ? "" : e.rtt_ms + " ms"].filter(Boolean).join(" · ");
}

function rowsFor(events: ConnectStageEvent[], tr: Translator) {
  const rows: Row[] = [];
  for (const e of events) {
    const add = (icon: string, text: string, detail = "") =>
      rows.push({ ms: e.elapsed_ms, icon, text, detail });
    if (e.status === "error") {
      add("!", [tr("线路中断", "Route interrupted"), tr("验证中断", "Verification interrupted"), tr("画面协商中断", "Negotiation interrupted"), tr("未收到首帧", "No video received")][e.stage - 1] ?? tr("连接失败", "Connection failed"));
      continue;
    }
    switch (e.milestone) {
      case "probe": add("·", tr("探测可用线路", "Probing routes")); break;
      case "dial": add("↑", tr("发起连接", "Connecting")); break;
      case "reached": add("↓", tr("线路可达", "Route reached"), route(e, tr)); break;
      case "route":
      case "legacy_route":
        add("✓", tr("选用线路", "Route selected"), route(e, tr));
        if (e.milestone === "route") add("✓", tr("加密通道就绪", "Secure channel ready"), "QUIC");
        break;
      case "client_hello": add("↑", tr("发送连接请求", "Request sent"), "ClientHello"); break;
      case "server_hello":
        add("↓", tr("远端接受连接", "Request accepted"), "ServerHello");
        add("✓", tr("画质已确认", "Video negotiated"), e.steps[1]?.meta);
        break;
      case "unlock": add("↑", tr("正在自动解锁", "Unlocking")); break;
      case "display":
        add("✓", tr("画面尺寸已确认", "Display negotiated"), e.steps[2]?.meta);
        add("·", tr("等待视频关键帧", "Waiting for keyframe"), "IDR");
        break;
      case "keyframe": add("↓", tr("收到关键帧", "Keyframe received"), "IDR"); break;
      case "fallback": add("·", tr("改用兼容模式", "Compatibility mode")); break;
      case "legacy_verified": add("✓", tr("设备已验证", "Device verified")); break;
      case "legacy_decode": add("·", tr("启动解码", "Starting decoder"), "RTSP"); break;
      case "video": add("↓", tr("收到视频帧", "Video received")); break;
      case "window": add("✓", tr("已打开远控窗口", "Window opened")); break;
    }
  }
  return rows;
}

function Clock({ stage }: { stage: ConnectStageEvent }) {
  const [, refresh] = useState(0);
  const start = useRef(performance.now() - stage.elapsed_ms);
  useEffect(() => {
    if (stage.status !== "running") return;
    const id = window.setInterval(() => refresh(t => t + 1), 100);
    return () => window.clearInterval(id);
  }, [stage.status]);
  const ms = stage.status === "running" ? Math.max(stage.elapsed_ms, performance.now() - start.current) : stage.elapsed_ms;
  return <time>{(ms / 1000).toFixed(2)} s</time>;
}

function Rows({ rows, all = false }: { rows: Row[]; all?: boolean }) {
  return <div className={all ? "fd-trace-log" : "fd-trace-feed"}>
    {rows.map(({ ms, icon, text, detail }, index) => {
      const age = rows.length - index - 1;
      if (!all && age > 5) return null;
      return <div className="fd-trace-row" key={index}
        data-age={age} data-error={icon === "!"}
        style={all ? undefined : { transform: `translateY(${-100 * age}%)`, opacity: [1, .78, .56, .36, .22, 0][age] }}>
        <time>{(ms / 1000).toFixed(3)}</time>
        <span aria-hidden="true">{icon}</span><span>{text}</span><code>{detail}</code>
      </div>;
    })}
  </div>;
}

export function ConnectionHistory({ events, dialog }: {
  events: ConnectStageEvent[];
  dialog: React.RefObject<HTMLDialogElement | null>;
}) {
  const { tr } = useI18n();
  const title = tr("连接记录", "Connection log");
  return <dialog className="fd-trace-dialog" ref={dialog} aria-label={title}>
    <div><strong>{title}</strong>
      <button className="fd-circle-btn" aria-label={tr("关闭", "Close")} onClick={() => dialog.current?.close()}><X size={16}/></button>
    </div>
    <Rows all rows={rowsFor(events, tr)} />
  </dialog>;
}

export default function ConnectionRoutes({ peer, events, children, onHistory }: {
  peer: PeerDevice;
  events: ConnectStageEvent[];
  children: React.ReactNode;
  onHistory: () => void;
}) {
  const { tr, loc } = useI18n();
  const stage = events.at(-1)!;
  const selected = stage.steps[0]?.state === "done";
  const pinned = peer.preferred_route ?? "auto";
  const paths = (peer.routes ?? []).filter(r => r.available && r.rtt_ms != null && (pinned === "auto" || pinned === r.kind));
  const samples = [...new Set(paths.map(p => p.kind))].map(kind => {
    const best = Math.min(...paths.filter(p => p.kind === kind).map(p => p.rtt_ms!));
    const name = kind === "p2p_relay" ? tr("中继", "Relay") : kind === "lan_direct" ? "LAN" : kind === "tailscale" ? "Tailscale" : "P2P";
    return name + " " + best + " ms";
  });
  const title = stage.status === "error" ? tr("连接失败", "Connection failed")
    : stage.status === "done" ? tr("已连接", "Connected")
    : stage.milestone === "fallback" ? tr("正在切换兼容模式", "Switching to compatibility mode")
    : stage.milestone === "unlock" ? tr("正在自动解锁", "Unlocking")
    : stage.stage === 1 ? tr("正在查找线路", "Finding a route")
    : stage.stage === 2 ? tr("正在验证设备", "Verifying device")
    : stage.stage === 3 ? tr("正在协商画面", "Negotiating video")
    : tr("正在等待首帧", "Waiting for video");
  const line = selected
    ? (stage.steps[0].meta ? [loc(stage.steps[0].meta), stage.rtt_ms == null ? "" : stage.rtt_ms + " ms"].filter(Boolean).join(" · ") : route(stage, tr))
    : stage.milestone === "reached" ? route(stage, tr) + tr(" · 确认中", " · Checking")
    : samples.join("   /   ") || (pinned === "auto" ? tr("自动选择", "Automatic") : tr("指定线路", "Pinned route"));
  return <div className="fd-trace">
    <div className={`fd-trace-head ${stage.status}`}>
      {stage.status === "error" ? <CircleAlert size={17} /> : stage.status === "done"
        ? <CircleCheck size={17} /> : <LoaderCircle className="fd-spin" size={17} />}
      <strong role="status">{title}</strong>
      <Clock key={stage.session_seq} stage={stage} />
    </div>
    {children ?? <Rows rows={rowsFor(events, tr)} />}
    <div className="fd-trace-foot">
      <div className="fd-trace-lane" data-selected={selected}><span title={line}>{line}</span></div>
      <button type="button" className="fd-trace-history" onClick={onHistory}>
        <History size={14} />{tr("连接记录", "Connection log")}
      </button>
    </div>
  </div>;
}
