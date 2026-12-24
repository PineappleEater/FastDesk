import { useEffect, useRef, useState } from "react";
import { HOME, type SceneId } from "../homeCopy";
import type { Lang } from "../i18n";
import { stillMotion, useOnScreen } from "./motion";

/* Where each enlarged part lies, in percent of the picture: left, top, width.
   The game was encoded twice from the same moving 1080p60 source, the drawing twice from the same still. */
const SPOTS: Partial<Record<SceneId, [number, number, number][]>> = {
  game: [[81.25, 10.19, 16.67], [10.42, 16.67, 16.67], [38.54, 28.7, 16.67]],
  plan: [[0.56, 14.57, 11.11], [60.14, 7.16, 11.11], [34.72, 43.21, 11.11]],
};

export function Quality({ lang }: { lang: Lang }) {
  const c = HOME[lang].quality;
  const box = useRef<HTMLDivElement>(null);
  const seen = useOnScreen(box, "-20% 0px -20% 0px");
  const [scene, setScene] = useState<SceneId>("photo");
  const [spot, setSpot] = useState(0);
  const [held, hold] = useState(false);
  const spots = SPOTS[scene];
  useEffect(() => {
    if (!spots || !seen || held || stillMotion()) return;
    const timer = setInterval(() => setSpot((s) => (s + 1) % spots.length), 3600);
    return () => clearInterval(timer);
  }, [spots, seen, held]);
  const current = c.scenes.find((s) => s.id === scene)!;
  const zoom = (id: SceneId, side: "a" | "b") => ({ backgroundImage: `url(/shots/zoom-${id}-${side}.webp)`, backgroundPosition: `${spot * 50}% 0` });
  return (
    <div ref={box} className="quality">
      <div className="tabs" role="group" aria-label={c.label}>
        {c.scenes.map((s) => <button key={s.id} type="button" aria-pressed={s.id === scene} onClick={() => { setScene(s.id); setSpot(0); hold(false); }}>{s.name}</button>)}
      </div>
      <div className="quality-view">
        <div className="quality-picture">
          {c.scenes.map((s) => <img key={s.id} className={s.id === scene ? "on" : ""} src={`/shots/${s.id}.webp`} alt={s.id === scene ? s.name : ""} width={1920} height={1080} loading="lazy" decoding="async" />)}
          {spots?.map(([left, top, width], i) => (
            <button key={`${scene}${i}`} type="button" className={`spot ${i === spot ? "on" : ""}`} style={{ left: `${left}%`, top: `${top}%`, width: `${width}%` }} aria-label={`${current.name} ${i + 1}`} aria-pressed={i === spot} onClick={() => { setSpot(i); hold(true); }} />
          ))}
        </div>
        {spots ? (
          <div className={`quality-zoom at-${scene}`}>
            <figure><div style={zoom(scene, "a")} /><figcaption>{c.ours[scene]}</figcaption></figure>
            <figure><div style={zoom(scene, "b")} /><figcaption>{c.versus[scene]}</figcaption></figure>
          </div>
        ) : null}
      </div>
      <p className="quality-text" aria-live="polite">{current.text}</p>
    </div>
  );
}
