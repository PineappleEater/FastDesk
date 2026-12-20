import { useEffect, useState } from "react";
import { Check, LoaderCircle } from "lucide-react";
import { useI18n } from "../i18n";
import type { ConnectStageEvent, PeerDevice, RouteKind } from "../types";

// Keep elapsed time moving between backend events without inventing progress.
export function ConnectionClock({ stage }: { stage: ConnectStageEvent }) {
  const [elapsed, setElapsed] = useState(stage.elapsed_ms);
  useEffect(() => {
    const start = performance.now() - stage.elapsed_ms;
    setElapsed(stage.elapsed_ms);
    if (stage.status !== "running") return;
    const timer = window.setInterval(() => setElapsed(Math.round(performance.now() - start)), 100);
    return () => window.clearInterval(timer);
  }, [stage]);
  const ms = stage.status === "running" ? Math.max(elapsed, stage.elapsed_ms) : stage.elapsed_ms;
  return <span className="fd-num">{ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1)} s`}</span>;
}

const modes: Record<string, RouteKind> = {
  lan: "lan_direct", direct: "p2p_direct", p2p: "p2p_direct", campus: "p2p_direct",
  tailscale: "tailscale", relay: "p2p_relay",
};

export default function ConnectionRoutes({ peer, stage }: {
  peer: PeerDevice;
  stage: ConnectStageEvent;
}) {
  const { tr, loc } = useI18n();
  const routes = peer.routes ?? [];
  const current = modes[stage.link_mode];
  const selected = stage.steps[0]?.state === "done";
  const pinned = peer.preferred_route ?? "auto";
  const rows: [RouteKind, string][] = [
    ["lan_direct", tr("局域网直连", "LAN Direct")],
    ["p2p_direct", tr("P2P 直连", "P2P Direct")],
    ["tailscale", "Tailscale"],
    ["p2p_relay", tr("中继", "Relay")],
  ];
  return (
    <div className="fd-live-routes" aria-label={tr("实时线路", "Live routes")}>
      {!routes.length && !current && pinned === "auto" && (
        <div className="fd-live-route testing">
          <span>{tr("等待线路信息", "Waiting for routes")}</span>
          <span className="fd-live-route-line" aria-hidden="true" />
        </div>
      )}
      {rows.map(([kind, label]) => {
        const candidates = routes.filter((r) => r.kind === kind);
        const active = current === kind;
        if (!active && pinned !== kind && !candidates.length) return null;
        const best = candidates.filter((r) => r.available).sort(
          (a, b) => (a.rtt_ms ?? Infinity) - (b.rtt_ms ?? Infinity)
        )[0];
        // A relay observed while punching is provisional. Only a completed
        // route step can mark it selected. Never borrow another relay's RTT.
        const chosen = active && selected;
        const rtt = active ? stage.rtt_ms : best?.rtt_ms;
        const trying = !selected && !active && (pinned === kind ||
          (pinned === "auto" && current === "p2p_relay" && kind === "p2p_direct"));
        const state = chosen ? tr("已选用", "Selected")
          : active ? tr("已连通", "Reached")
          : trying ? tr("尝试中", "Trying")
          : best ? tr("可用", "Available")
          : candidates.length ? tr("不可用", "Unavailable") : tr("待检测", "Pending");
        return (
          <div key={kind} className={`fd-live-route ${chosen ? "selected" : active || trying ? "testing" : ""}`}>
            <span className="fd-live-route-name">
              {chosen && stage.steps[0]?.meta ? loc(stage.steps[0].meta) : label}
            </span>
            <span className="fd-live-route-line" aria-hidden="true" />
            <span className="fd-num">{rtt == null ? "—" : `${rtt} ms`}</span>
            <span className="fd-live-route-state">
              {chosen ? <Check size={15} /> : trying ? <LoaderCircle className="fd-spin" size={14} /> : null}
              {state}
            </span>
          </div>
        );
      })}
    </div>
  );
}
