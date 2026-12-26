// Everything the stage draws with WebGL. Each picture is a function of time, so a
// frame can be asked for at any moment: seeking, and one day a video, come free.
const COMMON = `
precision highp float;
uniform vec2 uRes; uniform float uT, uWipe, uLevel; uniform vec2 uFrom;
uniform sampler2D uNoise;
float hash(vec2 p){p=fract(p*vec2(.12334,.45621));p+=dot(p,p+45.32);return fract(p.x*p.y);}
float noise(vec2 p){return textureLod(uNoise,p/8.,0.).r;}
float fbm(vec2 p){float a=.5,s=0.;for(int i=0;i<4;i++){s+=a*noise(p);p=mat2(1.6,1.2,-1.2,1.6)*p;a*=.5;}return s;}
float soft(vec2 p){return .5*noise(p)+.27*noise(mat2(1.6,1.2,-1.2,1.6)*p)+.1;}
// How far the front has passed this pixel: above 0 is the new picture.
float front(vec2 px){vec2 d=(px-uFrom)/uRes.y;float a=atan(d.y,d.x);
  float wob=(noise(vec2(cos(a),sin(a))*2.2+uWipe*1.7)-.5)*.34*smoothstep(0.,.5,uWipe);
  return uWipe*1.5-length(d)*(1.+wob);}
`;
const FULL = `#version 300 es
void main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,.999,1.);}`;
const BACK = `#version 300 es
${COMMON}
uniform vec3 uA,uB; uniform int uSA,uSB; uniform float uShock; uniform vec2 uMouse; uniform float uRush; out vec4 o;
const vec3 INK=vec3(.106,.106,.118),LIME=vec3(.784,.941,.235),DARK=vec3(.616,.769,.102),PALE=vec3(.867,.949,.565),PAPER=vec3(.961,.961,.945);
vec3 marble(vec2 px){vec2 p=(px-.5*uRes)/uRes.x; float r=length(p);
  vec2 m=(uMouse-px)/uRes.x; p+=m*exp(-dot(m,m)*14.)*.35;
  p=mix(p,vec2(abs(atan(p.x,p.y))*.95,log(r+.05)*.9-uT*2.4),uRush);
  vec2 q=vec2(soft(p*1.5+uT*.13),soft(p*1.5+vec2(5.2,1.3)-uT*.11));
  vec2 w=vec2(soft(p*1.3+2.6*q+vec2(1.7,9.2)+uT*.09),soft(p*1.3+2.6*q+vec2(8.3,2.8)-uT*.07));
  float n=fbm(p*1.1+2.4*w)*7.5+uT*.22; float f=fract(n),e=fwidth(n)*.9;
  if(e>.5)e=.5;
  vec3 c=INK; c=mix(c,DARK,smoothstep(.40-e,.40+e,f)); c=mix(c,LIME,smoothstep(.50-e,.50+e,f));
  c=mix(c,PALE,smoothstep(.78-e,.78+e,f)); c=mix(c,INK,smoothstep(.86-e,.86+e,f)); c=mix(c,INK,1.-smoothstep(0.,e,f)*1.); return c;}
float surface(float x,float k){return uLevel+sin(x*.0062*k+uT*2.1*k)*26.+sin(x*.0137+uT*3.3+k)*13.;}
vec3 tide(vec2 px){vec3 c=INK; float y=px.y;
  if(uLevel<1.)return c;
  float s2=surface(px.x+400.,.8)+34.; c=mix(c,DARK,smoothstep(1.5,-1.5,y-s2));
  float s=surface(px.x,1.); float in1=smoothstep(1.5,-1.5,y-s); vec3 l=LIME;
  for(int i=0;i<16;i++){float fi=float(i);float r=10.+34.*hash(vec2(fi,3.));float sp=120.+190.*hash(vec2(fi,7.));
    vec2 b=vec2(uRes.x*hash(vec2(fi,1.))+sin(uT*1.6+fi)*26.,mod(uT*sp+fi*311.,2100.)-60.);
    float d=length(px-b); if(b.y<uLevel-r){l=mix(l,PALE,smoothstep(1.5,-1.5,abs(d-r)-3.));}}
  return mix(c,l,in1);}
vec3 paint(int s,vec3 flat_,vec2 px){ if(s==1)return marble(px); if(s==2)return tide(px); return flat_;}
void main(){vec2 px=gl_FragCoord.xy; float f=front(px); vec3 c;
  if(uWipe>=1.) c=paint(uSB,uB,px); else {
    float e=.0012; float g=.075*(1.-uWipe);
    vec3 b=f>-.01?paint(uSB,uB,px):uB, a=f<g*2.+.01?paint(uSA,uA,px):uA;
    c=mix(a,LIME,smoothstep(-e,e,f)); c=mix(c,INK,smoothstep(-e,e,f-g*.8)); c=mix(c,PALE,smoothstep(-e,e,f-g*1.25)); c=mix(c,b,smoothstep(-e,e,f-g*1.7)); }
  if(uShock>0.&&uShock<1.4){float d=length(px-uFrom)/uRes.y; for(int i=0;i<3;i++){float r=(uShock-float(i)*.13)*1.3; float w=.03*(1.-uShock/1.4);
      if(r>0.)c=mix(c,i==1?INK:PALE,smoothstep(w,w-.002,abs(d-r))*step(.001,w));}}
  o=vec4(c,1.);}`;
const SWARM = `#version 300 es
${COMMON}
layout(location=0) in vec3 a; layout(location=1) in vec3 b; layout(location=2) in vec4 ca; layout(location=3) in vec4 cb; layout(location=4) in vec4 s;
uniform float uP,uAmp,uSwirl,uGlow,uSpin,uPulse,uShow; uniform vec2 uMouse,uCentre; out vec4 vC;
mat2 rot(float x){float c=cos(x),q=sin(x);return mat2(c,q,-q,c);}
void main(){
  float q=clamp(uP*1.7-s.x*.7,0.,1.); q=q<.5?4.*q*q*q:1.-pow(-2.*q+2.,3.)/2.;
  vec3 p=mix(a,b,q); float mid=sin(3.14159*q);
  vec2 n=vec2(noise(p.xy*.0032+s.xy*1.4+uT*.25),noise(p.xy*.0032+17.+s.yx*1.4-uT*.22))-.5;
  p.xy+=n*uAmp*mid; p.z+=(s.z-.5)*900.*mid;
  p.xy=uCentre+rot(uSwirl*mid*(.35+s.y)+uSpin)*(p.xy-uCentre)*(1.+uPulse*(.4+s.w));
  p.xy+=vec2(sin(uT*(1.+s.x*2.)+s.y*6.28),cos(uT*(1.2+s.z*2.)+s.w*6.28))*2.2;
  vec2 m=p.xy-uMouse; float d=length(m); p.xy+=m/max(d,1.)*exp(-d*d/16000.)*95.;
  float k=1100./(1100.+p.z); vec2 px=p.xy*k;
  gl_Position=vec4(px/(uRes*.5),0.,1.);
  vec4 c=mix(ca,cb,q); c.a*=smoothstep(s.y*.6,s.y*.6+.4,uShow); gl_PointSize=max(0.,c.a*k*(uGlow>0.?7.:1.)); vC=vec4(c.rgb,uGlow>0.?uGlow:1.); if(c.a*k<.3)gl_Position=vec4(2.,2.,2.,1.);}`;
const DOT = `#version 300 es
precision highp float; in vec4 vC; uniform float uGlow; out vec4 o;
void main(){float r=length(gl_PointCoord-.5)*2.; if(uGlow>0.){float g=max(0.,1.-r);o=vec4(vC.rgb*g*g*vC.a,0.);return;}
  float a=smoothstep(1.,.72,r); o=vec4(vC.rgb*a,a);}`;
const CITY = `#version 300 es
${COMMON}
layout(location=0) in vec3 v; layout(location=1) in vec3 n; layout(location=2) in vec4 box; layout(location=3) in vec4 tint;
uniform mat4 uM; uniform float uGrow,uDim,uTop; out vec3 vCol;
void main(){float at=box.w*.62; float g=clamp((uGrow-at)/.38,0.,1.);
  float e=g<=0.?0.:(g>=1.?1.:pow(2.,-9.*g)*sin((g*9.-.75)*2.0944)+1.);
  float h=max(.05,box.z*e); vec3 p=vec3(box.x+v.x*.84,v.y*h,box.y+v.z*.84);
  gl_Position=uM*vec4(p,1.); float l=n.y>.5?1.:(abs(n.x)>.5?.80:.64);
  vec3 c=mix(vec3(.929,.929,.906),tint.rgb,smoothstep(0.,.25,g)); c=mix(c,mix(c,vec3(.88,.88,.855),.95),uDim*(1.-tint.a));
  c*=l; c+= (n.y>.5?1.:.4)*vec3(.25)*smoothstep(.05,0.,abs(g-.12))*step(.001,g); vCol=c;}`;
const FLAT = `#version 300 es
${COMMON}
in vec3 vCol; uniform float uSide; out vec4 o;
void main(){float f=front(gl_FragCoord.xy)-.075*(1.-uWipe)*1.7; if(uWipe<1.&&(uSide>0.?f<0.:f>-.075*(1.-uWipe)*1.7))discard; if(uSide<0.&&uWipe>=1.)discard; o=vec4(vCol,1.);}`;
const BITS = `#version 300 es
${COMMON}
layout(location=0) in vec2 v; layout(location=1) in vec4 s; layout(location=2) in vec4 c; uniform float uAge; out vec4 vC;
void main(){float t=uAge-s.w*.12; vec2 dir=vec2(cos(s.x*6.28318),sin(s.x*6.28318)); float sp=500.+2300.*s.y*s.y;
  float drag=(1.-exp(-2.6*max(t,0.)))/2.6; vec2 p=dir*sp*drag+vec2(0.,420.)*drag+vec2(0.,-330.*max(t,0.)*max(t,0.)*(.5+s.z))+vec2(sin(t*5.+s.z*20.)*24.,0.);
  float a=t*(5.+9.*s.z)+s.x*20.; float f=cos(t*(6.+8.*s.y)); vec2 q=v*vec2(26.,16.+18.*s.w)*vec2(1.,f);
  q=mat2(cos(a),sin(a),-sin(a),cos(a))*q; gl_Position=vec4((p+q)/(uRes*.5),0.,1.); if(t<0.)gl_Position=vec4(2.); vC=vec4(c.rgb*(.72+.28*abs(f)),1.);}`;
const PLAIN = `#version 300 es
precision highp float; in vec4 vC; out vec4 o; void main(){o=vC;}`;

export class Painter {
  constructor(canvas) {
    const gl = this.gl = canvas.getContext("webgl2", { antialias: true, alpha: false, powerPreference: "high-performance" });
    if (!gl) throw new Error("WebGL2");
    this.size = [canvas.width, canvas.height];
    this.programs = { back: this.build(FULL, BACK), swarm: this.build(SWARM, DOT), city: this.build(CITY, FLAT), bits: this.build(BITS, PLAIN) };
    this.none = gl.createVertexArray();
    // Smooth noise, worked out once: 8 cells across that repeat without a seam.
    const side = 1024, cells = 8, grid = Float32Array.from({ length: cells * cells }, Math.random), noise = new Float32Array(side * side), at = (x, y) => grid[(y % cells) * cells + x % cells], ease = (f) => f * f * f * (f * (f * 6 - 15) + 10);
    for (let y = 0; y < side; y++) for (let x = 0; x < side; x++) { const u = x / side * cells, v = y / side * cells, i = Math.floor(u), j = Math.floor(v), f = ease(u - i), g = ease(v - j);
      noise[y * side + x] = (at(i, j) * (1 - f) + at(i + 1, j) * f) * (1 - g) + (at(i, j + 1) * (1 - f) + at(i + 1, j + 1) * f) * g; }
    // The shader's own noise, for shapes the page has to cut along the same edge.
    this.noise = (x, y) => { const m = (v) => ((v % cells) + cells) % cells, u = m(x), v = m(y), i = Math.floor(u), j = Math.floor(v), f = ease(u - i), g = ease(v - j); return (at(i, j) * (1 - f) + at(i + 1, j) * f) * (1 - g) + (at(i, j + 1) * (1 - f) + at(i + 1, j + 1) * f) * g; };
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture()); gl.texImage2D(gl.TEXTURE_2D, 0, gl.getExtension("OES_texture_float_linear") ? gl.R32F : gl.R16F, side, side, 0, gl.RED, gl.FLOAT, noise);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  }
  build(vertex, fragment) {
    const gl = this.gl, program = gl.createProgram();
    for (const [kind, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
      const shader = gl.createShader(kind); gl.shaderSource(shader, source); gl.compileShader(shader);
      if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
    const at = {};
    for (let i = 0; i < gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS); i++) {
      const { name, type } = gl.getActiveUniform(program, i); at[name] = [gl.getUniformLocation(program, name), type];
    }
    return { program, at };
  }
  use(name, values) {
    const gl = this.gl, { program, at } = this.programs[name]; gl.useProgram(program);
    for (const [key, value] of Object.entries({ uRes: this.size, ...this.shared, ...values })) {
      if (!at[key]) continue; const [place, type] = at[key];
      if (type === gl.FLOAT) gl.uniform1f(place, value); else if (type === gl.INT) gl.uniform1i(place, value);
      else if (type === gl.FLOAT_VEC2) gl.uniform2fv(place, value); else if (type === gl.FLOAT_VEC3) gl.uniform3fv(place, value);
      else if (type === gl.FLOAT_MAT4) gl.uniformMatrix4fv(place, false, value);
    }
  }
  buffer(data) { const gl = this.gl, b = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW); return b; }
  point(slot, buffer, size, divisor = 0, stride = 0, offset = 0) {
    const gl = this.gl; gl.bindBuffer(gl.ARRAY_BUFFER, buffer); gl.enableVertexAttribArray(slot);
    gl.vertexAttribPointer(slot, size, gl.FLOAT, false, stride, offset); gl.vertexAttribDivisor(slot, divisor);
  }
  begin(shared) { const gl = this.gl; this.shared = shared; gl.viewport(0, 0, ...this.size); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); }
  back(values) { this.use("back", values); this.gl.bindVertexArray(this.none); this.gl.drawArrays(this.gl.TRIANGLES, 0, 3); }
  /** `shapes`: per scene, positions (x, y, z) and colours with a size in the alpha. */
  loadSwarm(shapes, seeds) {
    const gl = this.gl, seed = this.buffer(seeds), made = shapes.map(({ at, tint }) => [this.buffer(at), this.buffer(tint)]);
    this.count = seeds.length / 4;
    this.pairs = made.map((now, i) => { const was = made[Math.max(0, i - 1)], vao = gl.createVertexArray(); gl.bindVertexArray(vao);
      this.point(0, i ? was[0] : made[made.length - 1][0], 3); this.point(1, now[0], 3); this.point(2, i ? was[1] : made[made.length - 1][1], 4); this.point(3, now[1], 4); this.point(4, seed, 4); return vao; });
  }
  swarm(index, values, glow) {
    const gl = this.gl; gl.enable(gl.BLEND); gl.bindVertexArray(this.pairs[index]);
    if (glow) { gl.blendFunc(gl.ONE, gl.ONE); this.use("swarm", { ...values, uGlow: glow }); gl.drawArrays(gl.POINTS, 0, this.count / 4); }
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA); this.use("swarm", { ...values, uGlow: 0 }); gl.drawArrays(gl.POINTS, 0, this.count); gl.disable(gl.BLEND);
  }
  loadCity(boxes, tints) {
    const v = []; const face = (n, c) => { for (const i of [0, 1, 2, 0, 2, 3]) v.push(...c[i], ...n); };
    const h = .5;
    face([0, 1, 0], [[-h, 1, -h], [-h, 1, h], [h, 1, h], [h, 1, -h]]); face([1, 0, 0], [[h, 0, h], [h, 0, -h], [h, 1, -h], [h, 1, h]]);
    face([-1, 0, 0], [[-h, 0, -h], [-h, 0, h], [-h, 1, h], [-h, 1, -h]]); face([0, 0, 1], [[-h, 0, h], [h, 0, h], [h, 1, h], [-h, 1, h]]); face([0, 0, -1], [[h, 0, -h], [-h, 0, -h], [-h, 1, -h], [h, 1, -h]]);
    const gl = this.gl; this.cityVao = gl.createVertexArray(); gl.bindVertexArray(this.cityVao); const b = this.buffer(new Float32Array(v));
    this.point(0, b, 3, 0, 24, 0); this.point(1, b, 3, 0, 24, 12); this.point(2, this.buffer(boxes), 4, 1); this.point(3, this.buffer(tints), 4, 1); this.cityCount = boxes.length / 4;
  }
  city(values) { const gl = this.gl; gl.enable(gl.DEPTH_TEST); this.use("city", values); gl.bindVertexArray(this.cityVao); gl.drawArraysInstanced(gl.TRIANGLES, 0, 30, this.cityCount); gl.disable(gl.DEPTH_TEST); }
  loadBits(count, random, colours) {
    const s = new Float32Array(count * 4).map(random), c = new Float32Array(count * 4);
    for (let i = 0; i < count; i++) c.set([...colours[i % colours.length], 1], i * 4);
    const gl = this.gl; this.bitsVao = gl.createVertexArray(); gl.bindVertexArray(this.bitsVao);
    this.point(0, this.buffer(new Float32Array([-.5, -.5, .5, -.5, .5, .5, -.5, -.5, .5, .5, -.5, .5])), 2); this.point(1, this.buffer(s), 4, 1); this.point(2, this.buffer(c), 4, 1); this.bitsCount = count;
  }
  bits(age) { const gl = this.gl; this.use("bits", { uAge: age }); gl.bindVertexArray(this.bitsVao); gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, this.bitsCount); }
}

// Column-major matrices, only what the city needs.
export const mul = (a, b) => { const o = new Float32Array(16); for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) { let s = 0; for (let k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k]; o[c * 4 + r] = s; } return o; };
export const lens = (fov, aspect, near, far) => { const f = 1 / Math.tan(fov / 2); return new Float32Array([f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, 2 * far * near / (near - far), 0]); };
export const look = (e, c) => { const n = (v) => { const l = Math.hypot(...v); return v.map((x) => x / l); }, x3 = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]], dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const z = n(e.map((v, i) => v - c[i])), x = n(x3([0, 1, 0], z)), y = x3(z, x);
  return new Float32Array([x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0, -dot(x, e), -dot(y, e), -dot(z, e), 1]); };
