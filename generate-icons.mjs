import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, "ascii");
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function encodePng(width, height, rgba) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (stride + 1)] = 0;
    rgba.copy(raw, y * (stride + 1) + 1, y * stride, (y + 1) * stride);
  }
  const idat = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    sig,
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", idat),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

function clamp(v, lo = 0, hi = 1) {
  return Math.max(lo, Math.min(hi, v));
}

function smoothstep(e0, e1, x) {
  const t = clamp((x - e0) / (e1 - e0));
  return t * t * (3 - 2 * t);
}

function roundedBoxSdf(px, py, bx, by, r) {
  const qx = Math.abs(px) - bx + r;
  const qy = Math.abs(py) - by + r;
  const outside = Math.hypot(Math.max(qx, 0), Math.max(qy, 0));
  const inside = Math.min(Math.max(qx, qy), 0);
  return outside + inside - r;
}

function renderIcon(size) {
  const rgba = Buffer.alloc(size * size * 4);
  const aa = 1.5 / size;

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      // Normalized coords in [-0.5, 0.5]
      const u = (x + 0.5) / size - 0.5;
      const v = (y + 0.5) / size - 0.5;

      // Squircle / rounded square body
      const d = roundedBoxSdf(u, v, 0.44, 0.44, 0.14);
      const mask = 1 - smoothstep(-aa, aa, d);
      if (mask <= 0.001) continue;

      // Background dark slate gradient
      const bgGrad = clamp(0.5 - v * 0.65 + u * 0.25);
      let r = 14 + bgGrad * 18;
      let g = 18 + bgGrad * 24;
      let b = 28 + bgGrad * 34;

      // Subtle inner rim highlight
      const rim = smoothstep(-0.025, -0.004, d) * (1 - smoothstep(-0.004, 0.004, d));
      r += rim * 48;
      g += rim * 120;
      b += rim * 155;

      // Soft ambient glow behind spark
      const dist = Math.hypot(u, v);
      const glow = Math.exp(-dist * dist * 16.0);
      r += glow * 20;
      g += glow * 130;
      b += glow * 175;

      // Outer ring arc
      const ringD = Math.abs(dist - 0.275);
      const ring = 1 - smoothstep(0.014, 0.028, ringD);
      const tGrad = clamp((u + 0.35) / 0.7);
      const rr = 34 + tGrad * 12; // cyan #22d3ee -> emerald #10b981
      const rg = 211 - tGrad * 26;
      const rb = 238 - tGrad * 109;
      r = r * (1 - ring * 0.9) + rr * (ring * 0.9);
      g = g * (1 - ring * 0.9) + rg * (ring * 0.9);
      b = b * (1 - ring * 0.9) + rb * (ring * 0.9);

      // Four-point neural spark in center
      const ax = Math.abs(u);
      const ay = Math.abs(v);
      const star = Math.pow(ax, 0.65) + Math.pow(ay, 0.65) - Math.pow(0.19, 0.65);
      const spark = 1 - smoothstep(-aa * 1.4, aa * 1.4, star);
      const sr = 215 + 40 * (1 - dist * 2);
      const sg = 248 + 7 * (1 - dist * 2);
      const sb = 255;
      r = r * (1 - spark) + sr * spark;
      g = g * (1 - spark) + sg * spark;
      b = b * (1 - spark) + sb * spark;

      const idx = (y * size + x) * 4;
      rgba[idx] = Math.round(clamp(r / 255) * 255);
      rgba[idx + 1] = Math.round(clamp(g / 255) * 255);
      rgba[idx + 2] = Math.round(clamp(b / 255) * 255);
      rgba[idx + 3] = Math.round(clamp(mask) * 255);
    }
  }
  return encodePng(size, size, rgba);
}

function buildIco(entries) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2); // icon type
  header.writeUInt16LE(entries.length, 4);

  const dir = Buffer.alloc(16 * entries.length);
  let offset = 6 + dir.length;

  entries.forEach((entry, i) => {
    const base = i * 16;
    dir[base] = entry.size === 256 ? 0 : entry.size;
    dir[base + 1] = entry.size === 256 ? 0 : entry.size;
    dir[base + 2] = 0;
    dir[base + 3] = 0;
    dir.writeUInt16LE(1, base + 4); // planes
    dir.writeUInt16LE(32, base + 6); // bpp
    dir.writeUInt32LE(entry.png.length, base + 8);
    dir.writeUInt32LE(offset, base + 12);
    offset += entry.png.length;
  });

  return Buffer.concat([header, dir, ...entries.map((e) => e.png)]);
}

const outDir = path.resolve("src-tauri/icons");
fs.mkdirSync(outDir, { recursive: true });

const sizes = [16, 32, 48, 128, 256];
const pngs = sizes.map((size) => ({ size, png: renderIcon(size) }));

for (const { size, png } of pngs) {
  if (size === 32 || size === 128 || size === 256) {
    fs.writeFileSync(path.join(outDir, `${size}x${size}.png`), png);
  }
}
fs.writeFileSync(path.join(outDir, "icon.ico"), buildIco(pngs));
console.log("Generated custom icons in", outDir);
