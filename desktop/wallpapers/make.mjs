// Draws the wallpapers of the Keto desktop: one ASCII scene per theme, in the theme's colours.
//   node make.mjs <playwright-core module> <chromium> <output folder>
import fs from 'node:fs';
const [, , lib, exe, out] = process.argv;
const { chromium } = await import(lib);

const THEMES = [
  ['nothing-red', 'eclipse', '#0a0a0c', '#d71921', '#f5f5f7'],
  ['magma-ember', 'sunset', '#100c0a', '#ff6a1a', '#ffd9b0'],
  ['tokyo-night', 'moon', '#16161e', '#7aa2f7', '#c0caf5'],
  ['catppuccin-mocha', 'city', '#181825', '#cba6f7', '#f5e0dc'],
  ['everforest', 'forest', '#1e2326', '#a7c080', '#d3c6aa'],
  ['mulberry', 'planet', '#1a131c', '#c97ca6', '#f2e9f0'],
  ['paper-light', 'dunes', '#f4f4f1', '#8d8574', '#18181b'],
  ['black-glass', 'wave', '#0c0c0e', '#8b8d98', '#f4f4f5']
];

function draw([name, scene, bg, accent, ink]) {
  const W = 2560, H = 1440, CW = 8, CH = 14;
  const c = document.getElementById('c').getContext('2d');
  const hash = (x, y) => { const s = Math.sin(x * 127.1 + y * 311.7) * 43758.5453; return s - Math.floor(s); };
  const noise = (x, y) => {
    const xi = Math.floor(x), yi = Math.floor(y), xf = x - xi, yf = y - yi;
    const u = xf * xf * (3 - 2 * xf), v = yf * yf * (3 - 2 * yf);
    const a = hash(xi, yi), b = hash(xi + 1, yi), d = hash(xi, yi + 1), e = hash(xi + 1, yi + 1);
    return a + (b - a) * u + (d - a) * v + (a - b - d + e) * u * v;
  };
  const fbm = (x, y) => noise(x, y) * 0.5 + noise(x * 2.1, y * 2.1) * 0.27 + noise(x * 4.3, y * 4.3) * 0.15 + noise(x * 8.7, y * 8.7) * 0.08;
  const clamp = (v) => Math.max(0, Math.min(1, v));
  const smooth = (a, b, v) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };
  const stars = (x, y, n) => (hash(Math.floor(x * W / CW), Math.floor(y * H / CH)) > 1 - n ? 0.2 + 0.7 * hash(y * 991, x * 773) : 0);
  const ridge = (x, base, amp, f, s) => base - amp * (fbm(x * f + s, s) - 0.45) * 2;

  // Each scene gives the brightness (0..1) of a point; x runs 0..1.78, y 0..1 from the top.
  const SCENES = {
    eclipse(x, y) {
      const dx = x - 1.18, dy = y - 0.42, r = Math.hypot(dx, dy), a = Math.atan2(dy, dx), R = 0.24;
      if (r < R) return 0;
      const rays = fbm(a * 3 + 9, r * 2.2) * 0.7 + fbm(a * 9 + 3, r) * 0.45;
      const corona = Math.pow(R / r, 3.2) * (0.35 + rays);
      return clamp(corona + 0.8 * smooth(0.012, 0, r - R) * (0.55 + 0.45 * Math.cos(a + 0.9)) + stars(x, y, 0.004));
    },
    sunset(x, y) {
      const hor = 0.66, dx = x - 0.98, dy = y - 0.5, r = Math.hypot(dx, dy);
      if (y < hor) {
        const band = y > 0.44 && ((y - 0.44) * 26) % 1 < 0.1 + (y - 0.44) * 2.2;
        if (r < 0.27) return band ? 0.1 : 0.98 - 1.1 * (y - 0.23);
        const cloud = smooth(0.52, 0.72, fbm(x * 2.2 + 4, y * 11));
        return clamp(0.42 * Math.exp(-(r - 0.27) * 4.5) + cloud * 0.3 * smooth(0, 0.4, y) + stars(x, y, y < 0.3 ? 0.003 : 0));
      }
      const d = (y - hor) / (1 - hor), w = 0.27 * (1 - d * 0.35) * (0.75 + 0.5 * noise(y * 90, 2));
      const glint = Math.abs(dx) < w ? noise(x * 16, y * 130) : 0;
      return clamp(glint * 0.95 * (1 - d * 0.6) + 0.22 * noise(x * 7, y * 90) * (1 - d));
    },
    moon(x, y) {
      const r1 = ridge(x, 0.62, 0.16, 2.1, 3), r2 = ridge(x, 0.76, 0.14, 2.8, 17), r3 = ridge(x, 0.92, 0.1, 3.6, 40);
      if (y > r3) return 0.05;
      if (y > r2) return clamp(0.12 + 0.16 * fbm(x * 9, y * 14) + 0.5 * smooth(0.02, 0, y - r2) * 0.6);
      if (y > r1) return clamp(0.24 + 0.2 * fbm(x * 8, y * 10) + 0.5 * smooth(0.025, 0, y - r1));
      const dx = x - 1.24, dy = y - 0.27, r = Math.hypot(dx, dy);
      if (r < 0.15) return clamp(0.97 - 0.55 * smooth(0.45, 0.65, fbm(x * 9, y * 9)) - 0.3 * smooth(0.09, 0.15, r));
      return clamp(0.34 * Math.exp(-(r - 0.15) * 6) + 0.16 * smooth(0.35, 0.65, y) + stars(x, y, 0.009));
    },
    city(x, y) {
      for (const [k, base, w, lum] of [[3, 0.93, 0.075, 0.1], [2, 0.8, 0.055, 0.2], [1, 0.68, 0.04, 0.32]]) {
        const i = Math.floor(x / w + k * 7), top = base - 0.36 * hash(i, k) * (0.45 + 0.55 * Math.exp(-Math.pow((x - 0.9) / 0.5, 2)));
        const fx = (x / w + k * 7) % 1;
        if (fx > 0.94) continue;
        if (y > top) {
          const cx = Math.floor(x * W / CW / 1.8), cy = Math.floor(y * H / CH / 1.4);
          const win = hash(cx * 1.7 + k, cy * 2.3) > 0.8 && fx > 0.1 && y > top + 0.02 && k > 1;
          return win ? 0.95 : lum + (y - top < 0.008 ? 0.3 : 0);
        }
        if (hash(i, k + 9) > 0.8 && Math.abs(fx - 0.5) < 0.03 && y > top - 0.06) return 0.5;
      }
      return clamp(0.42 * smooth(0.1, 0.75, y) * (0.5 + 0.7 * fbm(x * 2, y * 7)) + stars(x, y, y < 0.4 ? 0.006 : 0));
    },
    forest(x, y) {
      for (const [k, base, lum, n] of [[3, 1.02, 0.06, 11], [2, 0.88, 0.2, 19], [1, 0.74, 0.36, 31]]) {
        const u = x * n + k * 5.3, i = Math.floor(u);
        let hit = false;
        for (const j of [i - 1, i, i + 1]) {
          const h = (2.6 + 1.9 * hash(j, k)) / n, foot = base - 0.05 * fbm(x * 2 + k, k) + 0.1, top = foot - h - 0.1;
          const t = (y - top) / (foot - top);
          if (t > 0 && Math.abs(u - j - 0.5 + 0.3 * (hash(j, k + 4) - 0.5)) < 0.62 * t * (0.62 + 0.38 * ((t * 8) % 1))) hit = true;
        }
        if (hit || y > base + 0.03) return clamp(lum + 0.12 * noise(x * 60, y * 40));
      }
      const mist = smooth(0.25, 0.85, y) * (0.4 + 0.6 * fbm(x * 1.6, y * 6));
      const r = Math.hypot(x - 0.55, y - 0.3);
      return clamp(0.6 * mist + (r < 0.085 ? 0.85 : 0.24 * Math.exp(-(r - 0.085) * 6)));
    },
    planet(x, y) {
      const dx = x - 1.12, dy = y - 0.5, r = Math.hypot(dx, dy), R = 0.27, t = -0.36;
      const ex = dx * Math.cos(t) - dy * Math.sin(t), ey = (dx * Math.sin(t) + dy * Math.cos(t)) / 0.24, e = Math.hypot(ex, ey);
      const inRing = e > 0.36 && e < 0.58 && !(e > 0.475 && e < 0.49);
      const ring = inRing ? 0.3 + 0.55 * noise(e * 70, 1) : 0;
      if (r < R) {
        if (inRing && ey > 0) return clamp(ring + 0.1);
        const z = Math.sqrt(R * R - r * r) / R, light = clamp((-dx * 0.75 - dy * 0.45) / R + z * 0.5);
        return clamp(light * (0.62 + 0.55 * fbm(3, (ey * 0.24 + ex * 0.08) * 22 + fbm(x * 5, y * 5) * 1.4)) + 0.03);
      }
      return clamp(ring + stars(x, y, 0.008) + 0.25 * smooth(0.5, 0.75, fbm(x * 1.7 + 2, y * 1.7)) * 0.9);
    },
    dunes(x, y) {
      let v = 0.1 * smooth(0.5, 0, y);
      const r = Math.hypot(x - 1.3, y - 0.28);
      if (r < 0.1) return 0.55;
      [[0.5, 0.1, 1.1, 5], [0.62, 0.13, 0.9, 21], [0.78, 0.16, 0.8, 33]].forEach(([b, a, f, s], i) => {
        const top = ridge(x, b, a, f, s), d = y - top;
        if (d > 0) v = clamp((0.16 + i * 0.1) + 0.4 * Math.exp(-d * 13) * noise(x * 3 + s, 1) + 0.24 * (Math.sin((d * 120 + fbm(x * 5, y * 5) * 9)) > 0.55));
      });
      return v;
    },
    wave(x, y) {
      let v = 0;
      for (let i = 0; i < 26; i++) {
        const k = i / 25, yy = 0.2 + k * 0.72 - 0.26 * Math.pow(Math.sin(k * 3), 2) * (fbm(x * 1.5 + k * 1.3, k * 2.4) - 0.35) * 2.4;
        v = Math.max(v, smooth(0.008, 0.001, Math.abs(y - yy)) * (0.25 + 0.75 * fbm(x * 2 + 7, k * 5)));
      }
      return v * smooth(-0.1, 0.5, x);
    }
  };
  const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const [B, A, I] = [rgb(bg), rgb(accent), rgb(ink)];
  const mix = (a, b, t) => a.map((v, i) => Math.round(v + (b[i] - v) * t));
  const RAMP = ' .,:;-=+*oxX#%@';
  c.fillStyle = bg; c.fillRect(0, 0, W, H);
  c.font = '12.5px "IBM Plex Mono", "DejaVu Sans Mono", monospace'; c.textBaseline = 'top';
  for (let j = 0; j < H / CH; j++) for (let i = 0; i < W / CW; i++) {
    const v = SCENES[scene](i * CW / H, j * CH / H);
    if (v < 0.03) continue;
    const col = v < 0.6 ? mix(B, A, v / 0.6) : mix(A, I, (v - 0.6) / 0.4);
    // A wash under the letters makes shapes readable from afar.
    c.fillStyle = `rgb(${mix(B, col, 0.42)})`; c.fillRect(i * CW, j * CH, CW, CH);
    c.fillStyle = `rgb(${col})`; c.fillText(RAMP[Math.min(RAMP.length - 1, Math.floor((v + (hash(i, j) - 0.5) * 0.09) * RAMP.length))] ?? ' ', i * CW, j * CH + 1);
  }
}

const b = await chromium.launch({ executablePath: exe });
const p = await b.newPage({ viewport: { width: 2560, height: 1440 } });
await p.setContent('<body style="margin:0"><canvas id=c width=2560 height=1440 style="display:block"></canvas>');
for (const t of THEMES) {
  await p.evaluate(draw, t);
  fs.writeFileSync(`${out}/${t[0]}.jpg`, await p.screenshot({ type: 'jpeg', quality: 88 }));
}
await b.close();
