import { useEffect, useMemo, useRef, useState } from "react";
import type { DemoHostId, DemoResolution } from "../components/RemoteDesktopCanvas";

export interface SimulatedTelemetry {
  elapsedSecs: number;
  clockText: string;
  transport: string;
  transportShort: string;
  rttMs: number;
  fps: number;
  bitrateMbps: number;
  decodeMs: number;
  frameMs: number;
  lossPct: string;
  codecLabel: string;
  codecShort: string;
  resolution: string;
}

export interface UseSimulatedTelemetryOptions {
  active: boolean;
  hostId: DemoHostId;
  fps: 60 | 120;
  resolution: DemoResolution;
  chroma444: boolean;
  codecKind?: "hevc" | "h264" | "av1";
  reconfiguring: boolean;
  sessionKey: number;
  activityStamp: number;
}

function formatClock(totalSeconds: number): string {
  const s = Math.max(0, Math.floor(totalSeconds));
  const hh = String(Math.floor(s / 3600)).padStart(2, "0");
  const mm = String(Math.floor((s % 3600) / 60)).padStart(2, "0");
  const ss = String(s % 60).padStart(2, "0");
  return `${hh}:${mm}:${ss}`;
}

function baseBitrateMbps(
  resolution: DemoResolution,
  fps: 60 | 120,
  chroma444: boolean,
): number {
  const resFactor =
    resolution === "3840×2160" ? 1.45 : resolution === "1920×1200" ? 0.72 : 1.0;
  const fpsFactor = fps === 60 ? 0.6 : 1.0;
  const chromaFactor = chroma444 ? 1.0 : 0.56;
  return 38.4 * resFactor * fpsFactor * chromaFactor;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

export function useSimulatedTelemetry({
  active,
  hostId,
  fps,
  resolution,
  chroma444,
  codecKind = "hevc",
  reconfiguring,
  sessionKey,
  activityStamp,
}: UseSimulatedTelemetryOptions): SimulatedTelemetry | null {
  const startTimeRef = useRef<number>(Date.now());
  const walkRef = useRef<{
    rttOffset: number;
    bitrateOffset: number;
    decodeOffset: number;
    fpsDip: number;
  }>({
    rttOffset: 0,
    bitrateOffset: 0,
    decodeOffset: 0,
    fpsDip: 0,
  });

  const [tickState, setTickState] = useState<{
    elapsedSecs: number;
    rttOffset: number;
    bitrateOffset: number;
    decodeOffset: number;
    fpsDip: number;
    isBusy: boolean;
  }>({
    elapsedSecs: 0,
    rttOffset: 0,
    bitrateOffset: 0,
    decodeOffset: 0,
    fpsDip: 0,
    isBusy: false,
  });

  useEffect(() => {
    if (!active) return;
    startTimeRef.current = Date.now();
    walkRef.current = {
      rttOffset: 0,
      bitrateOffset: 0,
      decodeOffset: 0,
      fpsDip: 0,
    };
    setTickState({
      elapsedSecs: 0,
      rttOffset: 0,
      bitrateOffset: 0,
      decodeOffset: 0,
      fpsDip: 0,
      isBusy: false,
    });
  }, [active, sessionKey]);

  const activityRef = useRef(activityStamp);
  activityRef.current = activityStamp;

  const reconfigRef = useRef(reconfiguring);
  reconfigRef.current = reconfiguring;

  useEffect(() => {
    if (!active) return;

    const id = window.setInterval(() => {
      const now = Date.now();
      const elapsedSecs = Math.floor((now - startTimeRef.current) / 1000);
      const isBusy = now - activityRef.current < 1400;
      const w = walkRef.current;

      // Gentle mean-reverting random walk for realistic telemetry
      w.rttOffset = clamp(w.rttOffset * 0.68 + (Math.random() - 0.5) * 0.24, -0.3, 0.45);
      w.bitrateOffset = clamp(
        w.bitrateOffset * 0.7 + (Math.random() - 0.5) * 3.8,
        -5.5,
        6.5,
      );
      w.decodeOffset = clamp(
        w.decodeOffset * 0.65 + (Math.random() - 0.5) * 0.14,
        -0.15,
        0.22,
      );
      w.fpsDip = reconfigRef.current
        ? Math.random() > 0.4
          ? -3
          : -2
        : Math.random() > 0.72
          ? -1
          : 0;

      setTickState({
        elapsedSecs,
        rttOffset: w.rttOffset,
        bitrateOffset: w.bitrateOffset,
        decodeOffset: w.decodeOffset,
        fpsDip: w.fpsDip,
        isBusy,
      });
    }, 250);

    return () => window.clearInterval(id);
  }, [active]);

  return useMemo(() => {
    if (!active) return null;
    const baseRtt = hostId === "win_pc" ? 1.2 : 3.8;
    const baseDec = hostId === "win_pc" ? 6.2 : 4.8;
    const activityBitrateBoost = tickState.isBusy
      ? baseBitrateMbps(resolution, fps, chroma444) * 0.68
      : 0;
    const activityDecBoost = tickState.isBusy ? 0.14 : 0;

    const measuredFps = clamp(fps + tickState.fpsDip, fps - 3, fps);
    const frameMs = Number((1000 / Math.max(1, measuredFps)).toFixed(1));
    const rttMs = Number(
      clamp(baseRtt + tickState.rttOffset + (tickState.isBusy ? 0.1 : 0), 0.7, 9.9).toFixed(1),
    );
    const decodeMs = Number(
      clamp(baseDec + tickState.decodeOffset + activityDecBoost, 4.2, 7.6).toFixed(1),
    );
    const bitrateMbps = Number(
      clamp(
        baseBitrateMbps(resolution, fps, chroma444) +
          tickState.bitrateOffset +
          activityBitrateBoost,
        8.5,
        128.0,
      ).toFixed(1),
    );

    const codecLabel =
      codecKind === "av1"
        ? "AV1 10-bit · Core"
        : codecKind === "h264"
          ? "H.264 8-bit · Core"
          : chroma444
            ? "HEVC 10-bit 4:4:4 · Core"
            : "HEVC 8-bit 4:2:0 · Core";
    const codecShort =
      codecKind === "av1"
        ? "AV1 10-bit"
        : codecKind === "h264"
          ? "H.264"
          : chroma444
            ? "HEVC 4:4:4"
            : "HEVC 4:2:0";

    return {
      elapsedSecs: tickState.elapsedSecs,
      clockText: formatClock(tickState.elapsedSecs),
      transport: hostId === "win_pc" ? "UDP P2P · LAN" : "UDP P2P · Campus",
      transportShort: "UDP P2P",
      rttMs,
      fps: measuredFps,
      bitrateMbps,
      decodeMs,
      frameMs,
      lossPct: "0.0%",
      codecLabel,
      codecShort,
      resolution,
    };
  }, [active, hostId, fps, resolution, chroma444, codecKind, tickState]);
}
