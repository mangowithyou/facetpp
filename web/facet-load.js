/* facet-load.js — Facet++ v0.1 zero-dependency optional web loader (<=15KB gz)
 * Supports <facet-app src="app.gwasm" ws="ws://127.0.0.1:8787"></facet-app> (legacy <gem-app>) and Facet.mount/Gem.mount.
 * Probes WebGPU -> WebGL2 -> Canvas2D automatically so scenes render in any browser.
 */
(function (root) {
  "use strict";

  function readLeb(u8, p) {
    let v = 0, s = 0, b = 0;
    do {
      if (p.i >= u8.length || s > 28) throw new Error("Truncated LEB128 header");
      b = u8[p.i++];
      if (s === 28 && b > 0x0f) throw new Error("LEB128 overflow");
      v |= (b & 127) << s;
      s += 7;
    } while (b & 128);
    return v >>> 0;
  }

  function extractGemb(buf) {
    const u8 = new Uint8Array(buf);
    if (u8.length >= 4 && u8[0] === 0x47 && u8[1] === 0x45 && u8[2] === 0x4d && u8[3] === 0x42) {
      return { gemb: u8, wasm: null };
    }
    if (u8.length >= 8 && u8[0] === 0x00 && u8[1] === 0x61 && u8[2] === 0x73 && u8[3] === 0x6d) {
      const p = { i: 8 };
      const td = new TextDecoder();
      while (p.i < u8.length) {
        const id = u8[p.i++];
        const len = readLeb(u8, p);
        const end = p.i + len;
        if (end > u8.length) throw new Error("Truncated WASM section");
        if (id === 0) {
          const np = { i: p.i };
          const nlen = readLeb(u8, np);
          if (np.i + nlen > end) throw new Error("Truncated WASM section name");
          const name = td.decode(u8.subarray(np.i, np.i + nlen));
          if (name === "gempp.gemb") {
            return { gemb: u8.subarray(np.i + nlen, end), wasm: buf };
          }
        }
        p.i = end;
      }
      return { gemb: null, wasm: buf };
    }
    throw new Error("Invalid .gwasm/.gemb binary");
  }

  function decodeGemb(u8) {
    if (u8.byteLength < 24) throw new Error("Truncated GEMB header");
    const dv = new DataView(u8.buffer, u8.byteOffset, u8.byteLength);
    const td = new TextDecoder();
    let o = 0;
    const magic = String.fromCharCode(u8[0], u8[1], u8[2], u8[3]);
    if (magic !== "GEMB") throw new Error("Bad GEMB magic");
    o = 4;
    const version = dv.getUint16(o, true); o += 2;
    const flags = dv.getUint16(o, true); o += 2;
    const caps = dv.getUint32(o, true); o += 4;
    const nStr = dv.getUint16(o, true); o += 2;
    const nArena = dv.getUint16(o, true); o += 2;
    const nTbl = dv.getUint16(o, true); o += 2;
    const nFn = dv.getUint16(o, true); o += 2;
    const bodyLen = dv.getUint32(o, true); o += 4;
    if (bodyLen !== u8.length - 24) throw new Error(`Bad GEMB bodyLen (${bodyLen} != ${u8.length - 24})`);
    const need = (n, what) => {
      if (n < 0 || o + n > u8.length) throw new Error(`Truncated GEMB ${what}`);
    };
    const rStr = () => {
      need(2, "string length");
      const l = dv.getUint16(o, true); o += 2;
      need(l, "string body");
      const s = td.decode(u8.subarray(o, o + l)); o += l; return s;
    };
    const module = rStr();
    need(4, "hz");
    const hz = dv.getUint32(o, true); o += 4;
    need(1, "gpu flag");
    const hasGpu = u8[o++];
    let gpu = null;
    if (hasGpu) {
      need(13, "gpu header");
      gpu = { backend: u8[o++], w: dv.getUint32(o, true), h: dv.getUint32(o + 4, true) };
      o += 12;
    }
    const strings = [];
    for (let i = 0; i < nStr; i++) { need(4, "string id"); const id = dv.getUint32(o, true); o += 4; strings.push([id, rStr()]); }
    const arenas = [];
    for (let i = 0; i < nArena; i++) {
      need(13, "arena");
      arenas.push({ id: dv.getUint32(o, true), bytes: dv.getUint32(o + 4, true), kind: u8[o + 8] });
      o += 13;
    }
    const tables = [];
    for (let i = 0; i < nTbl; i++) {
      need(13, "table");
      const id = dv.getUint32(o, true), cap = dv.getUint32(o + 4, true), aid = dv.getUint32(o + 8, true);
      o += 12;
      const nc = u8[o++];
      need(nc, "table cols");
      const cols = [];
      for (let j = 0; j < nc; j++) cols.push(String.fromCharCode(u8[o++]));
      tables.push({ id, cap, aid, cols });
    }
    need(2, "mesh count");
    const nMesh = dv.getUint16(o, true); o += 2;
    const meshes = [];
    for (let i = 0; i < nMesh; i++) {
      need(21, "mesh");
      meshes.push({ id: dv.getUint32(o, true), kind: u8[o + 4], aid: dv.getUint32(o + 5, true) });
      o += 21;
    }
    need(2, "shader count");
    const nShd = dv.getUint16(o, true); o += 2;
    const shaders = [];
    for (let i = 0; i < nShd; i++) {
      need(17, "shader");
      shaders.push({ id: dv.getUint32(o, true), kind: u8[o + 4], rough: dv.getInt32(o + 5, true), metal: dv.getInt32(o + 9, true), exp: dv.getInt32(o + 13, true) });
      o += 17;
    }
    need(2, "light count");
    const nLgt = dv.getUint16(o, true); o += 2;
    need(nLgt * 21, "lights");
    o += nLgt * 21;
    let cam = { pos: [0, 14, 32], tgt: [0, 2, 0], fov: 60 };
    need(1, "cam flag");
    if (u8[o++]) {
      need(36, "cam");
      cam = {
        pos: [dv.getFloat32(o, true), dv.getFloat32(o + 4, true), dv.getFloat32(o + 8, true)],
        tgt: [dv.getFloat32(o + 12, true), dv.getFloat32(o + 16, true), dv.getFloat32(o + 20, true)],
        fov: dv.getFloat32(o + 24, true),
      };
      o += 36;
    }
    let stream = null;
    need(1, "stream flag");
    if (u8[o++]) {
      need(20, "stream");
      stream = { aid: dv.getUint32(o, true), chunk: dv.getInt32(o + 4, true), gridR: dv.getInt32(o + 8, true), lods: dv.getInt32(o + 12, true), vramMb: dv.getInt32(o + 16, true) };
      o += 20;
    }
    need(2, "batch count");
    const nBatch = dv.getUint16(o, true); o += 2;
    need(nBatch * 12, "batches");
    o += nBatch * 12;
    need(4, "stmt count");
    const nStmt = dv.getUint32(o, true); o += 4;
    const spawns = [];
    for (let i = 0; i < nStmt && o < u8.length; i++) {
      const op = rStr();
      need(1, "arg count");
      const na = u8[o++];
      const args = [];
      for (let j = 0; j < na; j++) {
        need(1, "arg tag");
        const tag = u8[o++];
        if (tag === 0) { need(8, "i64 arg"); args.push(Number(dv.getBigInt64(o, true))); o += 8; }
        else if (tag === 1) { need(8, "f64 arg"); args.push(dv.getFloat64(o, true)); o += 8; }
        else { args.push(rStr()); }
      }
      if (op === "ef") spawns.push({ tid: args[0], count: args[1], seed: args[2], mode: args[3] });
    }
    return { module, version, flags, caps, hz, gpu, arenas, tables, meshes, shaders, cam, stream, nFn, spawns, bytes: u8.byteLength };
  }

  function rng(seed) {
    let x = seed >>> 0 || 0x6d2b79f5;
    return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return ((x >>> 0) % 1000) / 1000; };
  }

  async function detectBackend(canvas) {
    if (typeof navigator !== "undefined" && navigator.gpu) {
      try {
        const ad = await navigator.gpu.requestAdapter();
        if (ad) return "webgpu->canvas2d";
      } catch (_) {}
    }
    try {
      const gl = canvas.getContext && canvas.getContext("webgl2");
      if (gl) return "webgl2->canvas2d";
    } catch (_) {}
    return "canvas2d";
  }

  function buildWorld(meta) {
    const ents = [];
    const list = meta.spawns.length ? meta.spawns : [{ count: 24, seed: 42, mode: 0 }, { count: 16, seed: 7, mode: 2 }];
    for (const sp of list) {
      const rand = rng((sp.seed ^ (sp.mode * 2654435761)) >>> 0);
      const cnt = Math.max(0, Math.min(2000, Number(sp.count) || 0));
      for (let i = 0; i < cnt; i++) {
        const r0 = rand(), r1 = rand(), r2 = rand();
        if (sp.mode === 0) {
          const lane = i % 6, slot = Math.floor(i / 6);
          ents.push({ x: -20 + lane * 8, y: 0.75, z: -28 + slot * 7.5, vx: 0, vz: (i % 2 ? -1 : 1) * (4 + r2 * 6), w: 1.7, h: 0.9, d: 3.1, c: [64 + r0 * 170, 90 + r1 * 145, 130 + r2 * 120], k: 0 });
        } else if (sp.mode === 1) {
          const gx = i % 8, gz = Math.floor(i / 8);
          ents.push({ x: -16 + gx * 4.5, y: 0.9, z: -16 + gz * 4.5, vx: (r0 - 0.5) * 1.4, vz: (r1 - 0.5) * 1.4, w: 0.6, h: 1.7, d: 0.6, c: [230, 140 + r1 * 80, 90 + r2 * 90], k: 1 });
        } else if (sp.mode === 2) {
          const ang = (i / Math.max(1, sp.count)) * Math.PI * 2;
          const rad = 24 + (i % 3) * 9, ht = 8 + r1 * 18;
          ents.push({ x: Math.cos(ang) * rad, y: ht * 0.5, z: Math.sin(ang) * rad, vx: 0, vz: 0, w: 4.5, h: ht, d: 4.5, c: [56 + r0 * 50, 74 + r1 * 55, 108 + r2 * 65], k: 2 });
        } else if (sp.mode === 4) {
          const ang = (i / Math.max(1, sp.count)) * Math.PI * 2;
          ents.push({ x: Math.cos(ang) * 2.4, y: Math.sin(ang) * 2.4, z: 0, vx: ang, vz: 1.8 + r0 * 1.6, w: 0.35, h: 0.35, d: 0.35, c: [95 + r0 * 140, 175 + r1 * 80, 255], k: 4 });
        }
      }
    }
    return ents;
  }

  function makeAudioCue() {
    let ctx = null;
    return (freq) => {
      try {
        ctx = ctx || new (root.AudioContext || root.webkitAudioContext)();
        const o = ctx.createOscillator(), g = ctx.createGain();
        o.frequency.value = freq || 528;
        g.gain.setValueAtTime(0.05, ctx.currentTime);
        g.gain.exponentialRampToValueAtTime(0.001, ctx.currentTime + 0.12);
        o.connect(g); g.connect(ctx.destination);
        o.start(); o.stop(ctx.currentTime + 0.13);
      } catch (_) {}
    };
  }

  async function mount(el, src, opts) {
    opts = opts || {};
    const canvas = document.createElement("canvas");
    canvas.style.cssText = "width:100%;height:100%;display:block;border-radius:10px;background:#0c1322;cursor:crosshair";
    const w = Math.max(1, Math.min(8192, Math.floor(Number(opts.width || el.clientWidth) || 560)));
    const h = Math.max(1, Math.min(8192, Math.floor(Number(opts.height || el.clientHeight) || 315)));
    canvas.width = w; canvas.height = h;
    if (typeof el._facetStop === "function") el._facetStop();
    el.innerHTML = "";
    el.appendChild(canvas);

    const res = await fetch(src);
    if (!res.ok) throw new Error(`Failed to fetch ${src}: HTTP ${res.status}`);
    const buf = await res.arrayBuffer();
    const { gemb, wasm } = extractGemb(buf);
    let wasmInfo = null;
    if (wasm && typeof WebAssembly !== "undefined") {
      try {
        const inst = await WebAssembly.instantiate(wasm, {});
        const ex = inst.instance.exports;
        if (typeof ex.gem_version === "function" && typeof ex.gem_caps === "function" && typeof ex.gem_tick_hash === "function") {
          wasmInfo = { version: ex.gem_version(), caps: ex.gem_caps(), hash: ex.gem_tick_hash(42, 12) >>> 0 };
        }
      } catch (_) {}
    }
    const meta = gemb ? decodeGemb(gemb) : { module: "wasm", caps: 0, hz: 60, arenas: [], tables: [], meshes: [], shaders: [], cam: { pos: [0, 14, 32], tgt: [0, 2, 0], fov: 60 }, stream: null, spawns: [], bytes: buf.byteLength };
    const backend = await detectBackend(canvas);
    const ctx = canvas.getContext("2d");
    const isCursor = meta.module.includes("cursor") || ((meta.caps & 2) !== 0 && !meta.stream);
    const ents = buildWorld(meta);
    const playCue = makeAudioCue();

    const state = { yaw: 0, pitch: 0.35, drag: false, lx: 0, ly: 0, cx: 0.5, cy: 0.5, glow: 1.0, pulse: 0, ipcState: "local", trail: [], t: 0, fps: 0, frames: 0, lastFpsT: performance.now(), ws: null, stopped: false };

    canvas.addEventListener("pointerdown", (e) => {
      state.drag = true; state.lx = e.clientX; state.ly = e.clientY; state.pulse = 1;
      if (opts.audio !== false) playCue(isCursor ? 660 : 420);
    });
    canvas.addEventListener("pointerup", () => { state.drag = false; });
    canvas.addEventListener("pointermove", (e) => {
      const r = canvas.getBoundingClientRect();
      state.cx = (e.clientX - r.left) / Math.max(1, r.width);
      state.cy = (e.clientY - r.top) / Math.max(1, r.height);
      if (state.drag && !isCursor) {
        state.yaw += (e.clientX - state.lx) * 0.008;
        state.pitch = Math.max(0.1, Math.min(1.1, state.pitch + (e.clientY - state.ly) * 0.006));
        state.lx = e.clientX; state.ly = e.clientY;
      }
    });
    if (opts.ws && typeof WebSocket !== "undefined") {
      try {
        const ws = new WebSocket(opts.ws);
        state.ws = ws;
        ws.onmessage = (ev) => {
          try {
            const m = JSON.parse(ev.data);
            if (Number.isFinite(m.x)) state.cx = Math.max(0, Math.min(1, m.x));
            if (Number.isFinite(m.y)) state.cy = Math.max(0, Math.min(1, m.y));
            if (Number.isFinite(m.glow)) state.glow = Math.max(0.1, Math.min(4, m.glow));
            if (typeof m.state === "string") state.ipcState = m.state;
            if (m.pulse) state.pulse = 1;
          } catch (_) {}
        };
        ws.onerror = () => { state.ipcState = "local"; };
      } catch (_) {}
    }

    function drawCursor(W, H, dt) {
      if (state.ipcState === "local" && !state.drag) {
        state.cx = 0.5 + Math.cos(state.t * 1.1) * 0.27;
        state.cy = 0.5 + Math.sin(state.t * 1.7) * 0.22;
      }
      const px = state.cx * W, py = state.cy * H;
      state.trail.unshift({ x: px, y: py });
      if (state.trail.length > 26) state.trail.pop();
      const bg = ctx.createLinearGradient(0, 0, 0, H);
      bg.addColorStop(0, "#0b1224"); bg.addColorStop(1, "#131c36");
      ctx.fillStyle = bg; ctx.fillRect(0, 0, W, H);
      // Grid dots
      ctx.fillStyle = "rgba(120,160,255,0.14)";
      for (let gx = 24; gx < W; gx += 32) for (let gy = 24; gy < H; gy += 32) ctx.fillRect(gx, gy, 2, 2);
      // Orbital sparkle trail
      for (let i = state.trail.length - 1; i >= 0; i--) {
        const pt = state.trail[i], a = (1 - i / 26) * 0.65;
        ctx.fillStyle = `rgba(110,185,255,${a.toFixed(2)})`;
        ctx.beginPath(); ctx.arc(pt.x, pt.y, Math.max(1.5, (1 - i / 26) * 9), 0, Math.PI * 2); ctx.fill();
      }
      // Orbiting ECS sparkles
      for (let i = 0; i < 8; i++) {
        const ang = state.t * 2.5 + i * 0.785;
        const rad = 26 + (i % 2) * 14;
        ctx.fillStyle = `rgba(170,220,255,${0.55 + 0.35 * Math.sin(ang)})`;
        ctx.beginPath(); ctx.arc(px + Math.cos(ang) * rad, py + Math.sin(ang) * rad, 3, 0, Math.PI * 2); ctx.fill();
      }
      // Halo + Gemini 4-point star cursor
      const r = 34 * state.glow * (1 + state.pulse * 0.45);
      const rg = ctx.createRadialGradient(px, py, 2, px, py, r * 1.8);
      rg.addColorStop(0, "rgba(175,225,255,0.95)"); rg.addColorStop(0.35, "rgba(95,145,255,0.45)"); rg.addColorStop(1, "rgba(50,90,220,0)");
      ctx.fillStyle = rg; ctx.beginPath(); ctx.arc(px, py, r * 1.8, 0, Math.PI * 2); ctx.fill();
      ctx.fillStyle = "#f2f8ff";
      ctx.beginPath();
      const s = 18 * (1 + state.pulse * 0.25), q = 4.5;
      ctx.moveTo(px, py - s); ctx.quadraticCurveTo(px + q, py - q, px + s, py);
      ctx.quadraticCurveTo(px + q, py + q, px, py + s); ctx.quadraticCurveTo(px - q, py + q, px - s, py);
      ctx.quadraticCurveTo(px - q, py - q, px, py - s); ctx.fill();
      state.pulse = Math.max(0, state.pulse - dt * 3);
    }

    function drawWorld(W, H, dt) {
      const dist = 36, yaw = state.yaw + state.t * 0.08;
      const cx = Math.sin(yaw) * Math.cos(state.pitch) * dist;
      const cy = Math.sin(state.pitch) * dist + 2;
      const cz = Math.cos(yaw) * Math.cos(state.pitch) * dist;
      const norm = (a) => { const l = Math.hypot(a[0], a[1], a[2]) || 1; return [a[0] / l, a[1] / l, a[2] / l]; };
      const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
      const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
      const fwd = norm([-cx, 2 - cy, -cz]);
      const right = norm(cross(fwd, [0, 1, 0]));
      const up = cross(right, fwd);
      const fov = meta.cam && Number.isFinite(meta.cam.fov) ? Math.max(20, Math.min(120, meta.cam.fov)) : 60;
      const f = 1 / Math.tan((fov * Math.PI) / 360), asp = W / Math.max(1, H);
      const proj = (x, y, z) => {
        const rx = x - cx, ry = y - cy, rz = z - cz;
        const pz = dot([rx, ry, rz], fwd);
        if (pz < 0.8) return null;
        return { x: (dot([rx, ry, rz], right) / pz * f / asp * 0.5 + 0.5) * W, y: (0.5 - dot([rx, ry, rz], up) / pz * f * 0.5) * H, z: pz };
      };
      const sky = ctx.createLinearGradient(0, 0, 0, H);
      sky.addColorStop(0, "#1c3368"); sky.addColorStop(0.45, "#426296"); sky.addColorStop(0.46, "#1f2630"); sky.addColorStop(1, "#12171e");
      ctx.fillStyle = sky; ctx.fillRect(0, 0, W, H);
      ctx.strokeStyle = "rgba(120,155,210,0.22)"; ctx.lineWidth = 1;
      for (let g = -30; g <= 30; g += 6) {
        const a = proj(g, 0, -30), b = proj(g, 0, 30), c = proj(-30, 0, g), d = proj(30, 0, g);
        if (a && b) { ctx.beginPath(); ctx.moveTo(a.x, a.y); ctx.lineTo(b.x, b.y); ctx.stroke(); }
        if (c && d) { ctx.beginPath(); ctx.moveTo(c.x, c.y); ctx.lineTo(d.x, d.y); ctx.stroke(); }
      }
      const list = [];
      for (const e of ents) {
        if (!Number.isFinite(e.x) || !Number.isFinite(e.y) || !Number.isFinite(e.z)) continue;
        if (e.k === 0 || e.k === 1) {
          e.x += e.vx * dt; e.z += e.vz * dt;
          if (e.z > 30) e.z = -30; if (e.z < -30) e.z = 30;
          if (e.x > 30) e.x = -30; if (e.x < -30) e.x = 30;
        }
        const p = proj(e.x, e.y, e.z);
        if (p) list.push({ e, p });
      }
      list.sort((a, b) => b.p.z - a.p.z);
      for (const { e, p } of list) {
        const pw = Math.max(2, (e.w / p.z) * f / asp * W * 0.5);
        const ph = Math.max(2, (e.h / p.z) * f * H * 0.5);
        const fog = Math.max(0.28, 1 - p.z / 95);
        ctx.fillStyle = `rgb(${(e.c[0] * fog) | 0},${(e.c[1] * fog) | 0},${(e.c[2] * fog) | 0})`;
        ctx.fillRect(p.x - pw * 0.5, p.y - ph * 0.5, pw, ph);
        ctx.fillStyle = `rgba(220,235,255,${(0.25 * fog).toFixed(2)})`;
        ctx.fillRect(p.x - pw * 0.5, p.y - ph * 0.5, pw, Math.max(1.5, ph * 0.22));
      }
    }

    let last = performance.now();
    function tick(now) {
      if (state.stopped) return;
      const dt = Math.min(0.05, (now - last) / 1000); last = now; state.t += dt;
      state.frames++;
      if (now - state.lastFpsT >= 500) { state.fps = Math.round((state.frames * 1000) / (now - state.lastFpsT)); state.frames = 0; state.lastFpsT = now; }
      if (ctx) {
        if (isCursor) drawCursor(canvas.width, canvas.height, dt);
        else drawWorld(canvas.width, canvas.height, dt);
        ctx.fillStyle = "rgba(8,12,24,0.72)"; ctx.fillRect(8, 8, Math.min(canvas.width - 16, 360), 22);
        ctx.fillStyle = "#b8d7ff"; ctx.font = "11px monospace";
        const tag = `${meta.module} | ${backend} | ents:${ents.length} | ${state.fps}fps | ${state.ipcState}`;
        ctx.fillText(tag, 14, 23);
      }
      if (typeof requestAnimationFrame === "function") requestAnimationFrame(tick);
    }
    if (typeof requestAnimationFrame === "function") requestAnimationFrame(tick);
    const info = { meta, wasmInfo, backend, entities: ents.length, stop: () => { state.stopped = true; try { if (state.ws) state.ws.close(); } catch (_) {} } };
    el._facetStop = info.stop;
    if (typeof opts.onReady === "function") opts.onReady(info);
    return info;
  }

  function _defineAppTag(tagName) {
    if (typeof customElements !== "undefined" && typeof HTMLElement !== "undefined" && !customElements.get(tagName)) {
      class FacetAppElement extends HTMLElement {
        connectedCallback() {
          const src = this.getAttribute("src");
          if (src) mount(this, src, { ws: this.getAttribute("ws") || undefined });
        }
        disconnectedCallback() { if (this._facetStop) this._facetStop(); }
      }
      customElements.define(tagName, FacetAppElement);
    }
  }
  _defineAppTag("facet-app");
  _defineAppTag("gem-app");

  root.Gem = { mount, extractGemb, decodeGemb };
  root.Facet = root.Gem;
  if (typeof module !== "undefined" && module.exports) module.exports = root.Facet;
})(typeof globalThis !== "undefined" ? globalThis : window);
