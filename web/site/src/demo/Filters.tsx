import { useEffect, useRef, useState } from "react";
import { HOME } from "../homeCopy";
import type { Lang } from "../i18n";

/* The same arithmetic as the app's display filters, in crates/render-mac/objc/metal_window.m. */
const FRAGMENT = `precision highp float;
varying vec2 at; uniform sampler2D pic; uniform vec2 px; uniform int mode; uniform float s;
const vec3 LUMA = vec3(.2126, .7152, .0722);
float part(float p, float q, float t) {
  if (t < 0.) t += 1.; if (t > 1.) t -= 1.;
  if (t < 1./6.) return p + (q - p) * 6. * t;
  if (t < .5) return q;
  if (t < 2./3.) return p + (q - p) * (2./3. - t) * 6.;
  return p;
}
void main() {
  vec3 c = texture2D(pic, at).rgb;
  if (mode == 1) {
    vec3 a = texture2D(pic, at - vec2(0., px.y)).rgb, b = texture2D(pic, at + vec2(0., px.y)).rgb;
    vec3 l = texture2D(pic, at - vec2(px.x, 0.)).rgb, r = texture2D(pic, at + vec2(px.x, 0.)).rgb;
    vec3 mn = min(min(min(a, b), min(l, r)), c), mx = max(max(max(a, b), max(l, r)), c);
    vec3 w = sqrt(clamp(min(mn, 1. - mx) / max(mx, vec3(1e-4)), 0., 1.)) * mix(-.11, -.20, s);
    c = (c + (a + b + l + r) * w) / (1. + 4. * w);
  } else if (mode == 2) {
    c *= mix(vec3(1.), vec3(1., .895, .72), s);
    float glare = mix(1., .87, s);
    c = c * glare / (1. - (1. - glare) * .25 * (1. - c));
  } else if (mode == 3) {
    float mx = max(c.r, max(c.g, c.b)), mn = min(c.r, min(c.g, c.b)), l = (mx + mn) * .5, d = mx - mn, h = 0., sat = 0.;
    if (d > 1e-5) {
      sat = l > .5 ? d / (2. - mx - mn) : d / (mx + mn);
      if (mx == c.r) h = (c.g - c.b) / d + (c.g < c.b ? 6. : 0.); else if (mx == c.g) h = (c.b - c.r) / d + 2.; else h = (c.r - c.g) / d + 4.;
      h /= 6.;
    }
    l = mix(mix(.145, .065, s), mix(.86, .94, s), pow(clamp(1. - l, 0., 1.), mix(1.06, .94, s)));
    sat *= mix(.96, .88, s);
    float q = l < .5 ? l * (1. + sat) : l + sat - l * sat, p = 2. * l - q;
    c = vec3(part(p, q, h + 1./3.), part(p, q, h), part(p, q, h - 1./3.));
  } else if (mode == 4) {
    float inv = 1. - dot(c, LUMA);
    c = clamp(c + inv * inv * .28 * s * (.35 + .65 * c), 0., 1.);
    float mx = max(c.r, max(c.g, c.b)), mn = min(c.r, min(c.g, c.b)), sat = mx > 1e-4 ? (mx - mn) / mx : 0.;
    c = mix(vec3(dot(c, LUMA)), c, 1. + (1. - sat) * .42 * s);
  } else if (mode == 5) {
    float y = dot(c, LUMA);
    c = mix(c, vec3(mix(y, smoothstep(.03, .97, y), .35 * s)), .45 + .55 * s) * mix(vec3(1.), vec3(.96, .935, .885), s);
  }
  gl_FragColor = vec4(clamp(c, 0., 1.), 1.);
}`;
const VERTEX = "attribute vec2 p; varying vec2 at; void main() { at = vec2(p.x + 1., 1. - p.y) * .5; gl_Position = vec4(p, 0., 1.); }";

type Draw = (mode: number, strength: number) => void;
function prepare(canvas: HTMLCanvasElement, image: HTMLImageElement): Draw | null {
  const gl = canvas.getContext("webgl", { preserveDrawingBuffer: true });
  if (!gl) return null;
  canvas.width = image.naturalWidth;
  canvas.height = image.naturalHeight;
  const program = gl.createProgram()!;
  for (const [kind, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
    const shader = gl.createShader(kind)!;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(gl.getAttribLocation(program, "p"), 2, gl.FLOAT, false, 0, 0);
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, gl.RGB, gl.UNSIGNED_BYTE, image);
  for (const [k, v] of [[gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE], [gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
  gl.viewport(0, 0, canvas.width, canvas.height);
  gl.uniform2f(gl.getUniformLocation(program, "px"), 1 / canvas.width, 1 / canvas.height);
  return (mode, strength) => {
    gl.uniform1i(gl.getUniformLocation(program, "mode"), mode);
    gl.uniform1f(gl.getUniformLocation(program, "s"), strength);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  };
}

export function Filters({ lang, theme }: { lang: Lang; theme: string }) {
  const c = HOME[lang].look.filter;
  const canvas = useRef<HTMLCanvasElement>(null);
  const draw = useRef<Draw | null>(null);
  const [ready, setReady] = useState(0);
  const [source, setSource] = useState<"desk" | "game">("desk");
  const [mode, setMode] = useState(4);
  const [strength, setStrength] = useState(65);
  const picture = source === "game" ? "/shots/game-coast.webp" : `/shots/desk-${lang}-${theme}.webp`;
  const image = useRef<HTMLImageElement>(null);
  const load = () => {
    if (!canvas.current || !image.current || !image.current.naturalWidth) return;
    draw.current = prepare(canvas.current, image.current);
    setReady((n) => n + 1);
  };
  useEffect(() => {
    draw.current = null;
    if (image.current?.complete && image.current.naturalWidth) load();
  }, [picture]);
  useEffect(() => draw.current?.(mode, strength / 100), [mode, strength, ready]);
  return (
    <div className="filters">
      <div className="filters-picture" role="img" aria-label={c.alt}>
        <img ref={image} src={picture} alt="" width={1600} height={1000} onLoad={load} />
        <canvas key={picture} ref={canvas} />
      </div>
      <div className="filters-text">
        <h3>{c.title}</h3>
        <p>{c.body}</p>
        <div className="tabs filter-sources" role="group" aria-label={c.sourceLabel}>
          {(["desk", "game"] as const).map((id, i) => (
            <button key={id} type="button" aria-pressed={source === id} onClick={() => setSource(id)}>{c.sources[i]}</button>
          ))}
        </div>
        <div className="choices" role="group" aria-label={c.label}>
          {c.names.map((name, i) => <button key={name} type="button" aria-pressed={i === mode} onClick={() => setMode(i)}>{name}</button>)}
        </div>
        <p className="fine" aria-live="polite">{c.notes[mode]}</p>
        <label className={mode ? "" : "off"}><span>{c.strength}</span><input type="range" min={0} max={100} value={strength} disabled={!mode} style={{ "--v": `${strength}%` } as React.CSSProperties} onChange={(e) => setStrength(e.target.valueAsNumber)} /><b>{strength}%</b></label>
      </div>
    </div>
  );
}
