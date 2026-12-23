/**
 * The layered sandstone behind the page, in the colours of the FastDesk mark.
 *
 * Each ridge is worked out once and kept in a small float texture: which rock
 * layer a point belongs to, how deep it lies, and how it is lit. Every frame
 * only looks up colours, so the layers can drift, the ridges can move apart
 * and day can turn into night without redoing the expensive part. Layer edges
 * stay sharp at any size because they are resolved per screen pixel.
 */

const RIDGES = 6;
/** The ridges reach below the picture, so moving them up never shows an end. */
const TALL = "1.5";
const VERTEX = `#version 300 es
void main() { vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2); gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0); }`;

const NOISE = `#version 300 es
precision highp float;
float hash(vec2 p) { vec3 q = fract(vec3(p.xyx) * vec3(.1031, .1030, .0973)); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float noise(vec2 p) { vec2 i = floor(p), f = p - i; f = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y); }
float fbm(vec2 p, float seed, int octaves) { float v = 0.0, a = 1.0, n = 0.0;
  for (int o = 0; o < octaves; o++) { v += a * noise(p + seed * 17.0 + float(o) * 5.3); n += a; a *= .48; p *= 2.0; }
  return v / n * 2.0 - 1.0; }
`;

/** One ridge: r = rock layer, g = depth below the ridge line, b = light, a = fine grain. */
const SHAPE = `${NOISE}
uniform vec2 size; uniform float ridge; uniform float span; out vec4 color;
float line(float x, float d) { float f = 1.25 + .55 * (1.0 - d);
  float r = 1.0 - abs(fbm(vec2(x * f * 1.15 + ridge * 9.7, ridge * 3.1), 3.0 + ridge, 5));
  return .42 + .46 * pow(d, 1.15) - (.115 + .10 * d) * (r - .60) * 2.0; }
void main() {
  float d = min(ridge / ${RIDGES - 1}.0, 1.0);
  vec2 uv = gl_FragCoord.xy / size; float x = uv.x * span, y = uv.y * ${TALL};
  float top = line(x, d), depth = y - top;
  float slope = (mod(ridge, 2.0) < .5 ? -1.0 : 1.0) * (.18 + .42 * hash(vec2(ridge, 4.7)));
  float tilt = slope * x + .16 * fbm(vec2(x * .9 + ridge * 3.0, 1.0), 40.0 + ridge, 3);
  float gully = fbm(vec2(x * 7.0 + ridge * 5.0, depth * 3.2 + tilt), 80.0 + ridge, 4);
  float layer = (depth + tilt * .55 + .022 * gully + .05 * fbm(vec2(x, y) * 1.7 + ridge, 120.0 + ridge, 3)) * (5.6 - 1.6 * d) * 3.1 + ridge * 3.7;
  float e = .012, g = (line(x + e, d) - line(x - e, d)) / (2.0 * e);
  float light = clamp(.80 - .34 * g, .42, 1.18) * (1.0 + .18 * gully) * (1.0 - .42 * clamp(depth / .42, 0.0, 1.0));
  color = vec4(layer, depth, light, gully);
}`;

const PAINT = `${NOISE}
precision highp sampler2DArray;
uniform sampler2DArray shapes; uniform sampler2D rock; uniform vec2 size; uniform float span, time, night, scroll, rise, horizon; uniform vec2 lean;
out vec4 color;
vec3 lin(vec3 c) { return pow(c, vec3(2.2)); }
void main() {
  vec2 uv = gl_FragCoord.xy / size; float aspect = size.x / size.y; float y = 1.0 - uv.y;
  // Wide windows see more of the landscape, tall ones less.
  float x = .5 + (uv.x - .5) * min(aspect / span, 1.0) * .94;
  float t = clamp(y / (.62 + horizon), 0.0, 1.0);
  vec3 a = mix(lin(vec3(.992, .957, .925)), lin(vec3(.055, .031, .118)), night);
  vec3 b = mix(lin(vec3(.996, .902, .824)), lin(vec3(.205, .080, .270)), night);
  vec3 c = mix(lin(vec3(1.0, .765, .620)), lin(vec3(.600, .180, .350)), night);
  vec3 img = t < .5 ? mix(a, b, t * 2.0) : mix(b, c, t * 2.0 - 1.0);
  vec3 haze = mix(lin(vec3(1.0, .851, .706)), lin(vec3(.353, .122, .345)), night);
  haze = mix(haze, lin(vec3(.93, .45, .34)), 4.0 * night * (1.0 - night) * .55);
  float px = 1.0 / size.y;
  // A low sun by day, stars by night.
  vec2 sun = vec2((uv.x - .62 + lean.x * .01) * aspect, y - .34 - horizon - night * .42 - scroll * .10);
  img = mix(img, lin(vec3(1.0, .95, .84)), exp(-dot(sun, sun) * 11.0) * .75 * (1.0 - night));
  // Dusk between the two.
  float dusk = 4.0 * night * (1.0 - night);
  img = mix(img, mix(lin(vec3(.44, .22, .50)), lin(vec3(1.0, .47, .30)), t), dusk * .62);
  vec2 cell = floor(gl_FragCoord.xy / size.y * 130.0); float star = hash(cell);
  vec2 inside = fract(gl_FragCoord.xy / size.y * 130.0) - .5;
  img += night * step(.988, star) * smoothstep(.22, .0, length(inside)) * (.45 + .35 * sin(time * 1.3 + star * 900.0)) * smoothstep(.55 + horizon, .0, y);
  for (int k = 0; k < ${RIDGES}; k++) {
    float d = min(float(k) / ${RIDGES - 1}.0, 1.0);
    // Near ridges move more than far ones, and come up later when the page opens.
    float up = (1.0 - rise) * (.25 + .9 * d) - scroll * (.05 + .30 * d);
    vec2 q = vec2(x + lean.x * (.004 + .020 * d), y - up - horizon - lean.y * .008 * d);
    if (q.y < 0.0) continue;
    vec4 s = texture(shapes, vec3(q.x, min(q.y / ${TALL}, .998), float(k)));
    float cover = smoothstep(-.6 * px, .6 * px, s.y);
    if (cover <= 0.0) continue;
    float layer = s.x - time * (.020 + .016 * d);
    vec3 col = texture(rock, vec2(layer / 64.0 + float(k) * .137, .5)).rgb; col *= col;
    float fine = noise(vec2(layer * 7.0, q.x * 3.0 + float(k) * 9.0));
    float grain = noise(vec2(q.x * span, s.y) * 420.0);
    col *= 1.0 - .20 * fine - .07 * grain;
    col *= s.z * mix(1.0, .34 + .34 * d, night);
    float hz = .70 * pow(max(1.0 - d, 0.0), 1.35) * mix(1.0, .85, night);
    hz += (1.0 - hz) * .30 * clamp(s.y / .30, 0.0, 1.0) * (1.0 - d);
    img = mix(img, mix(col, haze, hz), cover);
  }
  img = pow(clamp(img, 0.0, 1.0), vec3(1.0 / 2.2)) + (hash(gl_FragCoord.xy) - .5) * .012;
  color = vec4(img, 1.0);
}`;

const ROCK = ["ffd06a", "ff9a3c", "f6e2c6", "ff782a", "ff5553", "f3b98f", "ed254e", "c42363", "f7d7b2", "a634ac", "7a2f9e", "ff8a4a", "5631bd", "e2486a", "ffbf57"];

/** A strip of uneven rock layers that repeats, with soft but narrow joints. */
function rockStrip(): Uint8Array {
  const cells = 64, width = 4096, data = new Uint8Array(width * 4);
  let seed = 34;
  const random = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
  const edges = [0];
  const colours: number[][] = [];
  let last = -1;
  for (let i = 0; i < cells; i++) {
    edges.push(edges[i] + 0.35 + 1.5 * random());
    let pick = Math.floor(random() * ROCK.length);
    if (pick === last) pick = (pick + 4) % ROCK.length;
    last = pick;
    // Stored as square roots, so dark layers keep their detail.
    colours.push([0, 2, 4].map((k) => Math.sqrt((parseInt(ROCK[pick].slice(k, k + 2), 16) / 255) ** 2.2)));
  }
  const total = edges[cells];
  let cell = 0;
  for (let i = 0; i < width; i++) {
    const at = ((i + 0.5) / width) * total;
    while (at > edges[cell + 1]) cell++;
    const from = (at - edges[cell]) / (edges[cell + 1] - edges[cell]);
    const m = Math.min(Math.max((from - 0.93) / 0.07, 0), 1);
    const next = colours[(cell + 1) % cells];
    for (let c = 0; c < 3; c++) data[i * 4 + c] = 255 * (colours[cell][c] * (1 - m * m * (3 - 2 * m)) + next[c] * m * m * (3 - 2 * m));
    data[i * 4 + 3] = 255;
  }
  return data;
}

export interface View {
  time: number;
  /** 0 is day, 1 is night. */
  night: number;
  /** How far the picture has scrolled away, in its own heights. */
  scroll: number;
  /** Moves the whole range down, for more sky. */
  horizon: number;
  /** 0 to 1 while the ridges come up. */
  rise: number;
  lean: [number, number];
}

export interface Landscape {
  resize(width: number, height: number): void;
  draw(view: View): void;
  dispose(): void;
}

/** Null when the browser cannot do it. The still picture stays in that case. */
export function createLandscape(canvas: HTMLCanvasElement): Landscape | null {
  const gl = canvas.getContext("webgl2", { antialias: false, alpha: false, powerPreference: "low-power" });
  if (!gl || !(gl.getExtension("EXT_color_buffer_half_float") || gl.getExtension("EXT_color_buffer_float"))) return null;

  const build = (source: string) => {
    const program = gl.createProgram()!;
    for (const [type, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, source]] as const) {
      const shader = gl.createShader(type)!;
      gl.shaderSource(shader, text);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      console.warn(gl.getProgramInfoLog(program), gl.getAttachedShaders(program)?.map((s) => gl.getShaderInfoLog(s)).join("\n"));
      return null;
    }
    return program;
  };
  const shape = build(SHAPE);
  const paint = build(PAINT);
  if (!shape || !paint) return null;
  const at = (program: WebGLProgram, name: string) => gl.getUniformLocation(program, name);

  const span = 2.4, w = 1200, h = 900;
  const shapes = gl.createTexture();
  gl.activeTexture(gl.TEXTURE0);
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, shapes);
  gl.texStorage3D(gl.TEXTURE_2D_ARRAY, 1, gl.RGBA16F, w, h, RIDGES);
  for (const [key, value] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D_ARRAY, key, value);

  const target = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, target);
  gl.viewport(0, 0, w, h);
  gl.useProgram(shape);
  gl.uniform2f(at(shape, "size"), w, h);
  gl.uniform1f(at(shape, "span"), span);
  for (let k = 0; k < RIDGES; k++) {
    gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, shapes, 0, k);
    if (k === 0 && gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) return null;
    gl.uniform1f(at(shape, "ridge"), k);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  gl.deleteFramebuffer(target);

  const rock = gl.createTexture();
  gl.activeTexture(gl.TEXTURE1);
  gl.bindTexture(gl.TEXTURE_2D, rock);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 4096, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, rockStrip());
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);

  gl.useProgram(paint);
  gl.uniform1i(at(paint, "shapes"), 0);
  gl.uniform1i(at(paint, "rock"), 1);
  gl.uniform1f(at(paint, "span"), span);
  const u = Object.fromEntries(["size", "time", "night", "scroll", "rise", "horizon", "lean"].map((n) => [n, at(paint, n)]));

  return {
    resize(width, height) {
      if (canvas.width !== width) canvas.width = width;
      if (canvas.height !== height) canvas.height = height;
      gl.viewport(0, 0, width, height);
    },
    draw(v) {
      gl.uniform2f(u.size, canvas.width, canvas.height);
      gl.uniform1f(u.time, v.time);
      gl.uniform1f(u.night, v.night);
      gl.uniform1f(u.scroll, v.scroll);
      gl.uniform1f(u.rise, v.rise);
      gl.uniform1f(u.horizon, v.horizon);
      gl.uniform2f(u.lean, v.lean[0], v.lean[1]);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
    dispose() {
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    },
  };
}
