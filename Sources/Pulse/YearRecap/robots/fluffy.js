// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
//
// The robots' fluffy material: the meshes, shaders and dye of Dominik Scholz's
// Open Bot Avatar (MIT, https://github.com/DominikScholz/open-bot-avatar), which
// are in the bundle, drawn with WebGL2. The passes and textures follow its
// `dom/fluffy/renderer.js` and `socket.js`, as FluffyRenderer does with Metal.

const LARGEST = 1024, SMALLEST = 32, KEPT = 12;
/** Room around the body for the pile, and how far an eye may sit above its host. */
const PILE = 4, RISE = .8;

/** The original's seeded generator, so a coat is the same on every visit. */
const random = (seed) => () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0);

function board(width, height) {
  const context = Object.assign(document.createElement("canvas"), { width, height }).getContext("2d", { willReadFrequently: true });
  context.lineCap = "round";
  return context;
}

/** A tileable square of short curved fibres. */
function fibreTile(size = 128) {
  const context = board(size, size), next = random(9213), unit = () => next() / 2 ** 32;
  context.fillStyle = "#252525";
  context.fillRect(0, 0, size, size);
  for (let index = 0; index < 1400; index++) {
    const x = unit() * size, y = unit() * size;
    const angle = 2.4 * Math.sin(y * Math.PI / 32) + 1.4 * Math.cos(x * Math.PI / 32) + (unit() - .5) * 3.3;
    const dx = Math.cos(angle), dy = Math.sin(angle), length = 3 + unit() * 8, curl = (unit() - .5) * length;
    const grey = Math.round(55 + 200 * unit());
    context.strokeStyle = `rgb(${grey} ${grey} ${grey})`;
    context.lineWidth = .8 + unit() * 1.5;
    for (const ox of [-size, 0, size]) for (const oy of [-size, 0, size]) {
      if (x + ox < -12 || x + ox > size + 12 || y + oy < -12 || y + oy > size + 12) continue;
      context.beginPath();
      context.moveTo(x + ox, y + oy);
      context.quadraticCurveTo(
        x + ox + dx * length * .5 - dy * curl, y + oy + dy * length * .5 + dx * curl,
        x + ox + dx * length, y + oy + dy * length,
      );
      context.stroke();
    }
  }
  return context.getImageData(0, 0, size, size).data.filter((_, index) => index % 4 === 0);
}

/** The signed distance to an eye's seated outline, one byte a pixel around the middle grey. */
function eyeTile(mark, { cx, cy, w, h, span }, exposed, size, pad) {
  const context = board(size, size), scale = size / span;
  context.setTransform(scale, 0, 0, scale, size / 2 - cx * scale, size / 2 - cy * scale);
  context.translate(cx, cy);
  context.scale(1, exposed);
  context.translate(-cx, -cy);
  if (mark.shape === "pill") {
    context.beginPath();
    context.roundRect(mark.x, mark.y, mark.width, mark.height, mark.radius);
    context.fill();
  } else if (mark.shape === "arc") {
    context.lineWidth = mark.strokeWidth;
    context.stroke(new Path2D(mark.d));
  } else {
    context.fill(new Path2D(mark.d));
  }
  const { data } = context.getImageData(0, 0, size, size);
  // Round out the straight sides into a soft bead.
  const coverage = new Uint8Array(size * size), cap = Math.min(1, w / h), half = size / 2;
  for (let y = 0; y < size; y++) {
    const v = Math.min(.9999, Math.abs((y + .5 - half) / (scale * h * exposed / 2)));
    const capY = Math.max(0, (v - 1 + cap) / cap);
    const taper = h > w ? Math.min(1, (1 - v ** 2.2) ** (1 / 2.2) / Math.sqrt(1 - capY * capY)) : 1;
    const cant = .04 * Math.max(0, 1 - cap) * (y + .5 - half);
    for (let x = 0; x < size; x++) {
      const source = (x + .5 - half - cant) / taper + half - .5, i = Math.floor(source);
      if (i < 0 || i + 1 >= size) continue;
      const at = 4 * (y * size + i) + 3;
      coverage[y * size + x] = Math.round(data[at] + (data[at + 4] - data[at]) * (source - i));
    }
  }
  // Start on each side of the edge and sweep the distance out both ways.
  const distance = new Float32Array(size * size).fill(size);
  for (let i = size + 1; i < distance.length - size - 1; i++) {
    const inside = coverage[i] >= 128;
    if ((coverage[i] > 0 && coverage[i] < 255) || [1, -1, size, -size].some((step) => coverage[i + step] >= 128 !== inside)) {
      distance[i] = Math.abs(coverage[i] / 255 - .5);
    }
  }
  for (const step of [1, -1]) {
    for (let j = 1; j < size - 1; j++) for (let k = 1; k < size - 1; k++) {
      const i = step === 1 ? j * size + k : (size - 1 - j) * size + size - 1 - k, before = i - size * step;
      distance[i] = Math.min(distance[i], distance[i - step] + 1, distance[before] + 1,
        distance[before - 1] + Math.SQRT2, distance[before + 1] + Math.SQRT2);
    }
  }
  return Uint8Array.from(distance, (value, i) =>
    Math.round(255 * Math.max(0, Math.min(1, .5 + (coverage[i] >= 128 ? -value : value) / scale / (2 * pad)))));
}

const bytes = (hex) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));

/** What a browser without WebGL2 gets is null, and the robots stay flat. */
export function fluffyRenderer(avatar) {
  const canvas = Object.assign(document.createElement("canvas"), { width: SMALLEST, height: SMALLEST });
  const gl = canvas.getContext("webgl2", { antialias: true, alpha: true, depth: true });
  if (!gl) return null;
  const program = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, avatar.vertexShader], [gl.FRAGMENT_SHADER, avatar.fragmentShader]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
  gl.useProgram(program);
  const at = new Proxy({}, { get: (known, name) => known[name] ??= gl.getUniformLocation(program, name) });
  gl.enable(gl.DEPTH_TEST);
  gl.enable(gl.SCISSOR_TEST);
  gl.depthFunc(gl.LEQUAL);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);

  const { SOCKET_TILE: tile, SOCKET_PAD: pad, DYE_RAMP_SIZE: rampSize, PASS, ROOT_PASSES: rootPasses } = avatar;
  const texture = (unit, name, target, settings) => {
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(target, gl.createTexture());
    for (const [key, value] of Object.entries(settings)) gl.texParameteri(target, gl[key], gl[value]);
    gl.uniform1i(at[name], unit);
  };
  const clamped = { TEXTURE_MIN_FILTER: "LINEAR", TEXTURE_MAG_FILTER: "LINEAR", TEXTURE_WRAP_S: "CLAMP_TO_EDGE", TEXTURE_WRAP_T: "CLAMP_TO_EDGE" };
  texture(0, "eyeField", gl.TEXTURE_2D, clamped);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, 2 * tile, tile, 0, gl.RED, gl.UNSIGNED_BYTE, new Uint8Array(2 * tile * tile).fill(255));
  texture(1, "pile", gl.TEXTURE_2D, {});
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, 128, 128, 0, gl.RED, gl.UNSIGNED_BYTE, new Uint8Array(fibreTile()));
  gl.generateMipmap(gl.TEXTURE_2D);
  texture(2, "brushedPile", gl.TEXTURE_3D, { TEXTURE_MIN_FILTER: "LINEAR_MIPMAP_LINEAR", TEXTURE_MAG_FILTER: "LINEAR" });
  const next = random(73021);
  gl.texImage3D(gl.TEXTURE_3D, 0, gl.R8, 64, 64, 64, 0, gl.RED, gl.UNSIGNED_BYTE, Uint8Array.from({ length: 64 ** 3 }, () => next() >>> 24));
  gl.generateMipmap(gl.TEXTURE_3D);
  texture(3, "dyeRamp", gl.TEXTURE_2D, clamped);

  const meshes = new Map(), tiles = new Map(), sprites = new Map(), shownTiles = [];
  let dyed;
  /** Keeps the newest few of what is quick to make again. */
  const keep = (map, key, limit, make, drop) => {
    let value = map.get(key);
    if (value) map.delete(key); else value = make();
    map.set(key, value);
    if (map.size > limit) {
      const [oldest, gone] = map.entries().next().value;
      map.delete(oldest);
      drop?.(gone);
    }
    return value;
  };

  /** One shape's surface and the roots its strands grow from. */
  function upload(shape, eyeZ) {
    const mesh = avatar.buildMesh(shape), { minX, minY, maxX, maxY } = shape.bounds;
    const buffers = [], buffer = (target, data) => {
      buffers.push(gl.createBuffer());
      gl.bindBuffer(target, buffers.at(-1));
      gl.bufferData(target, data, gl.STATIC_DRAW);
    };
    const attribute = (index, size, stride, offset, divisor) => {
      gl.enableVertexAttribArray(index);
      gl.vertexAttribPointer(index, size, gl.FLOAT, false, stride, offset);
      gl.vertexAttribDivisor(index, divisor);
    };
    const surface = gl.createVertexArray(), strands = gl.createVertexArray();
    gl.bindVertexArray(surface);
    buffer(gl.ARRAY_BUFFER, mesh.vertices);
    attribute(0, 3, 24, 0, 0);
    attribute(1, 3, 24, 12, 0);
    buffer(gl.ELEMENT_ARRAY_BUFFER, mesh.indices);
    gl.bindVertexArray(strands);
    buffer(gl.ARRAY_BUFFER, mesh.roots);
    attribute(0, 3, 32, 0, 1);
    attribute(1, 3, 32, 12, 1);
    attribute(2, 2, 32, 24, 1);
    gl.bindVertexArray(null);
    const extent = [(maxX - minX) / 2, (maxY - minY) / 2, avatar.halfDepth(shape)];
    return {
      surface, strands, buffers, extent, eyeZ, coarse: mesh.coarse, fine: mesh.fine, roots: mesh.roots.length / 8,
      cx: minX + extent[0], cy: minY + extent[1], radius: Math.ceil(Math.hypot(...extent) + PILE),
    };
  }
  const discard = ({ surface, strands, buffers }) => {
    gl.deleteVertexArray(surface);
    gl.deleteVertexArray(strands);
    buffers.forEach((each) => gl.deleteBuffer(each));
  };

  /** Draws a coat at `scale` pixels a unit in the canvas's lower left, and returns its side in pixels. */
  function render(mesh, { cY, sY, cP, sP, facing }, color, ink, eyes, scale) {
    const side = Math.min(LARGEST, Math.max(SMALLEST, Math.ceil(2 * mesh.radius * scale)));
    if (canvas.width < side) canvas.width = canvas.height = side;
    const regions = new Float32Array(8), sizes = new Float32Array(4);
    eyes.slice(0, 2).forEach(({ mark, dx, dy }, slot) => {
      const region = avatar.socketRegion(mark), exposed = avatar.exposedHeight(region.w, region.h), key = avatar.socketKey(mark);
      regions.set([region.cx + dx, region.cy + dy, region.span, mesh.eyeZ[slot] + RISE], 4 * slot);
      sizes.set([region.w, region.h * exposed], 2 * slot);
      if (shownTiles[slot] === key) return;
      shownTiles[slot] = key;
      gl.activeTexture(gl.TEXTURE0);
      gl.texSubImage2D(gl.TEXTURE_2D, 0, slot * tile, 0, tile, tile, gl.RED, gl.UNSIGNED_BYTE,
        keep(tiles, key, 48, () => eyeTile(mark, region, exposed, tile, pad)));
    });
    if (dyed !== color) {
      dyed = color;
      gl.activeTexture(gl.TEXTURE3);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, rampSize, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, avatar.dyeRamp(bytes(color)));
    }
    gl.viewport(0, 0, side, side);
    // Two pixels wider than the coat: what a larger one left there would bleed in along the edges when this is scaled.
    gl.scissor(0, 0, side + 2, side + 2);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.scissor(0, 0, side, side);
    gl.uniformMatrix3fv(at.view, false, [cY, sY * sP, -sY * cP, 0, cP, sP, sY, -cY * sP, facing]);
    gl.uniform3f(at.pivot, mesh.cx, mesh.cy, 0);
    gl.uniform3fv(at.extent, mesh.extent);
    gl.uniform1f(at.radius, mesh.radius);
    gl.uniform4fv(at.eyeRegion, regions);
    gl.uniform2fv(at.eyeSize, sizes);
    gl.uniform3fv(at.color, bytes(color).map((each) => each / 255));
    gl.uniform3fv(at.ink, bytes(ink).map((each) => each / 255));

    const detail = avatar.fluffyDetail(scale), { start, count } = detail.fineSockets ? mesh.fine : mesh.coarse;
    const type = gl.UNSIGNED_INT, offset = start * 4;
    gl.uniform1f(at.strandWidth, 1);
    gl.uniform1f(at.shell, 0);
    gl.uniform1i(at.pass, PASS.body);
    gl.bindVertexArray(mesh.surface);
    gl.drawElements(gl.TRIANGLES, count, type, offset);
    gl.uniform1i(at.pass, PASS.shell);
    for (let layer = 1; layer <= detail.shells; layer++) {
      gl.uniform1f(at.shell, layer / detail.shells);
      gl.drawElements(gl.TRIANGLES, count, type, offset);
    }
    gl.uniform1i(at.pass, PASS.strand);
    gl.uniform1f(at.strandWidth, rootPasses / detail.strandPasses);
    gl.bindVertexArray(mesh.strands);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 8, avatar.rootsIn(mesh.roots, detail.strandPasses));
    gl.bindVertexArray(null);
    return side;
  }

  return {
    get lost() { return gl.isContextLost(); },
    /** Whether a figure's mesh is made; making one takes a moment. */
    has: (definition) => meshes.has(definition.id),
    /** Paints the body and its eyes, in the figure's own coordinates, on `context`. */
    coat(context, definition, { surface, color, ink }, scale) {
      const mesh = keep(meshes, definition.id, KEPT, () => {
        const { vol } = avatar.preparedVolume(definition);
        return upload(vol, vol.eyeZ);
      }, discard);
      const side = render(mesh, surface.view, color, ink, surface.eyes, scale), radius = mesh.radius * surface.scale;
      context.drawImage(canvas, 0, canvas.height - side, side, side, mesh.cx - radius, mesh.cy - radius, 2 * radius, 2 * radius);
    },
    /** Paints a dot or a bar as a pompom around the origin. */
    pompom(context, { w, h }, color, scale) {
      const aspect = Math.round(1000 * h / w) / 1000, unit = w / 24;
      // Whole powers of two, so one that grows or shrinks keeps its fibres.
      const density = Math.min(8, Math.max(.5, 2 ** Math.ceil(Math.log2(1.12 * scale * unit))));
      const { image, radius } = keep(sprites, `${aspect} ${color} ${density}`, KEPT, () => {
        const half = 12 * aspect;
        const mesh = keep(meshes, `mark ${aspect}`, KEPT, () =>
          upload({ radius: 12, bounds: { minX: -12, maxX: 12, minY: -half, maxY: half } }, [0, 0]), discard);
        const side = render(mesh, { cY: 1, sY: 0, cP: 1, sP: 0, facing: 1 }, color, color, [], density);
        const { canvas: image } = board(side, side);
        image.getContext("2d").drawImage(canvas, 0, canvas.height - side, side, side, 0, 0, side, side);
        return { image, radius: mesh.radius };
      });
      context.drawImage(image, -radius * unit, -radius * unit, 2 * radius * unit, 2 * radius * unit);
    },
  };
}
