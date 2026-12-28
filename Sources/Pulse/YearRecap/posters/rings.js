// The echoes of a figure: rings that keep its outline and run outwards. Stroked as text they are 36 wide lines a frame, which
// WebKit works out on the processor (13 frames a second); here the distance to the outline is measured once and the graphics card colours it.
import { g, font, INK, LIME, W, H } from "../shared/ink.js";
const STEP = 42, COUNT = 19, CELL = 3, LEFT = -720, TOP = -1260, WIDE = 480, TALL = 1000; // The field in the figure's own units, a cell every three.

/** Distance to the nearest filled cell along one line, squared: Felzenszwalb and Huttenlocher. */
const sweep = (f, d, v, z, n) => { let k = 0; v[0] = 0; z[0] = -1e20; z[1] = 1e20; for (let q = 1; q < n; q++) { let s; do { const r = v[k]; s = (f[q] - f[r] + q * q - r * r) / (q - r) / 2; } while (s <= z[k] && --k > -1); k++; v[k] = q; z[k] = s; z[k + 1] = 1e20; } for (let q = 0, i = 0; q < n; q++) { while (z[i + 1] < q) i++; const r = v[i]; d[q] = f[r] + (q - r) ** 2; } };
function field(draw) {
  const c = document.createElement("canvas"); c.width = WIDE; c.height = TALL; const p = c.getContext("2d", { willReadFrequently: true }); p.scale(1 / CELL, 1 / CELL); p.translate(-LEFT, -TOP); draw(p);
  const { data } = p.getImageData(0, 0, WIDE, TALL), far = new Float64Array(WIDE * TALL); for (let i = 0; i < far.length; i++) { const a = data[i * 4 + 3] / 255; far[i] = a >= 1 ? 0 : a > 0 ? Math.max(0, .5 - a) ** 2 : 1e20; }
  const n = Math.max(WIDE, TALL), f = new Float64Array(n), d = new Float64Array(n), v = new Uint16Array(n), z = new Float64Array(n + 1);
  for (let x = 0; x < WIDE; x++) { for (let y = 0; y < TALL; y++) f[y] = far[y * WIDE + x]; sweep(f, d, v, z, TALL); for (let y = 0; y < TALL; y++) far[y * WIDE + x] = d[y]; }
  for (let y = 0; y < TALL; y++) { for (let x = 0; x < WIDE; x++) f[x] = far[y * WIDE + x]; sweep(f, d, v, z, WIDE); for (let x = 0; x < WIDE; x++) far[y * WIDE + x] = d[x]; }
  return Float32Array.from(far, (v) => Math.sqrt(v) * CELL);
}
/** `rings(text, size, y)` makes them for a figure centred on x = 0; the result draws them with its middle at (540, cy). */
export function rings(text, size, y) {
  const set = (p) => { font(size, 900, -.01); p.font = g.font; p.letterSpacing = g.letterSpacing; p.textAlign = "center"; }, c = document.createElement("canvas"); c.width = W; c.height = H;
  const gl = c.getContext("webgl2", { alpha: false, antialias: false }); if (!gl) return null;
  const make = (kind, code) => { const s = gl.createShader(kind); gl.shaderSource(s, `#version 300 es\nprecision highp float;${code}`); gl.compileShader(s); return s; }, p = gl.createProgram();
  gl.attachShader(p, make(gl.VERTEX_SHADER, `void main() { gl_Position = vec4(vec2(gl_VertexID & 1, gl_VertexID >> 1) * 4. - 1., 0, 1); }`));
  gl.attachShader(p, make(gl.FRAGMENT_SHADER, `uniform sampler2D far; uniform vec3 at; uniform float run; uniform vec3 ink, lime; out vec4 color;
    void main() { vec2 q = (vec2(gl_FragCoord.x, ${H}. - gl_FragCoord.y) - at.xy) / at.z; float d = texture(far, (q - vec2(${LEFT}, ${TOP})) / vec2(${WIDE * CELL}, ${TALL * CELL})).r, m = d / ${STEP}. - run, soft = .75 / at.z / ${STEP}.;
      float near = abs(fract(m) - .25), band = 1. - smoothstep(.25 - soft, .25 + soft, min(near, 1. - near)); color = vec4(mix(lime, ink, band * step(0., m + soft) * step(m, ${COUNT}.)), 1); }`));
  gl.linkProgram(p); if (!gl.getProgramParameter(p, gl.LINK_STATUS)) return null;
  gl.useProgram(p); gl.bindTexture(gl.TEXTURE_2D, gl.createTexture()); gl.texImage2D(gl.TEXTURE_2D, 0, gl.R16F, WIDE, TALL, 0, gl.RED, gl.FLOAT, field((q) => { set(q); q.fillText(text, 3, y); }));
  for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
  const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255), place = gl.getUniformLocation(p, "at"), run = gl.getUniformLocation(p, "run"); gl.uniform3fv(gl.getUniformLocation(p, "ink"), rgb(INK)); gl.uniform3fv(gl.getUniformLocation(p, "lime"), rgb(LIME));
  return (cy, scale, k) => { gl.viewport(0, 0, W, H); gl.uniform3f(place, 540, cy, scale); gl.uniform1f(run, k); gl.drawArrays(gl.TRIANGLES, 0, 3); g.drawImage(c, 0, 0); };
}
