// A QR code for a line of text: bytes, the lowest error correction, any size the standard has.

// Per version: check bytes in each block, and the number of blocks (error correction level L).
const CHECK = [7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30];
const BLOCKS = [1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25];

const mul = (x: number, y: number) => {
  let z = 0;
  for (let i = 7; i >= 0; i--) z = (z << 1) ^ ((z >>> 7) * 0x11d) ^ (((y >>> i) & 1) * x);
  return z;
};

/** Check bytes of a block (Reed-Solomon). */
function check(data: number[], n: number): number[] {
  const gen = Array<number>(n).fill(0);
  gen[n - 1] = 1;
  for (let i = 0, root = 1; i < n; i++, root = mul(root, 2)) for (let j = 0; j < n; j++) gen[j] = mul(gen[j]!, root) ^ (gen[j + 1] ?? 0);
  const out = Array<number>(n).fill(0);
  for (const b of data) {
    const f = b ^ out.shift()!;
    out.push(0);
    gen.forEach((g, i) => (out[i]! ^= mul(g, f)));
  }
  return out;
}

/** Modules for data and check bytes, without the fixed patterns. */
const room = (v: number) => {
  const n = Math.floor(v / 7) + 2;
  return (16 * v + 128) * v + 64 - (v > 1 ? (25 * n - 10) * n - 55 : 0) - (v > 6 ? 36 : 0);
};
const MASKS = [
  (x: number, y: number) => (x + y) % 2,
  (_: number, y: number) => y % 2,
  (x: number) => x % 3,
  (x: number, y: number) => (x + y) % 3,
  (x: number, y: number) => (Math.floor(x / 3) + Math.floor(y / 2)) % 2,
  (x: number, y: number) => ((x * y) % 2) + ((x * y) % 3),
  (x: number, y: number) => (((x * y) % 2) + ((x * y) % 3)) % 2,
  (x: number, y: number) => (((x + y) % 2) + ((x * y) % 3)) % 2,
];

/** Rows of dark (true) and light modules, or nothing when the text is too long. */
export function qr(text: string): boolean[][] | undefined {
  const bytes = [...new TextEncoder().encode(text)];
  const space = (v: number) => (room(v) >> 3) - CHECK[v - 1]! * BLOCKS[v - 1]!;
  const v = CHECK.findIndex((_, i) => bytes.length + (i < 9 ? 2 : 3) <= space(i + 1)) + 1;
  if (!v) return;

  const bits: number[] = [];
  const put = (n: number, len: number) => { for (let i = len - 1; i >= 0; i--) bits.push((n >>> i) & 1); };
  put(4, 4);
  put(bytes.length, v < 10 ? 8 : 16);
  bytes.forEach((b) => put(b, 8));
  put(0, 4);
  const data = Array.from({ length: bits.length >> 3 }, (_, i) => bits.slice(i * 8, i * 8 + 8).reduce((n, b) => n * 2 + b, 0));
  for (let pad = 0xec; data.length < space(v); pad ^= 0xfd) data.push(pad);

  // Split into blocks, the shorter ones first, and take turns.
  const [count, per, total] = [BLOCKS[v - 1]!, CHECK[v - 1]!, room(v) >> 3];
  const short = count - (total % count);
  const small = Math.floor(total / count) - per;
  let at = 0;
  const parts = Array.from({ length: count }, (_, i) => data.slice(at, (at += small + (i < short ? 0 : 1))));
  const checks = parts.map((p) => check(p, per));
  const stream: number[] = [];
  for (let i = 0; i <= small; i++) for (const p of parts) if (i < p.length) stream.push(p[i]!);
  for (let i = 0; i < per; i++) for (const c of checks) stream.push(c[i]!);

  const size = v * 4 + 17;
  const dark = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  const fixed = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  const set = (x: number, y: number, on: boolean) => {
    if (x < 0 || y < 0 || x >= size || y >= size) return;
    dark[y]![x] = on;
    fixed[y]![x] = true;
  };
  for (let i = 0; i < size; i++) { set(6, i, i % 2 === 0); set(i, 6, i % 2 === 0); }
  const n = v > 1 ? Math.floor(v / 7) + 2 : 0;
  const step = v === 32 ? 26 : Math.ceil((v * 4 + 4) / (n * 2 - 2)) * 2;
  const spots = Array.from({ length: n }, (_, i) => (i ? size - 7 - (n - 1 - i) * step : 6));
  spots.forEach((cx, i) => spots.forEach((cy, j) => {
    if ((!i && !j) || (!i && j === n - 1) || (i === n - 1 && !j)) return;
    for (let y = -2; y <= 2; y++) for (let x = -2; x <= 2; x++) set(cx + x, cy + y, Math.max(Math.abs(x), Math.abs(y)) !== 1);
  }));
  for (const [cx, cy] of [[3, 3], [size - 4, 3], [3, size - 4]] as const)
    for (let y = -4; y <= 4; y++) for (let x = -4; x <= 4; x++) set(cx + x, cy + y, ![2, 4].includes(Math.max(Math.abs(x), Math.abs(y))));
  if (v > 6) {
    let rem = v;
    for (let i = 0; i < 12; i++) rem = (rem << 1) ^ ((rem >>> 11) * 0x1f25);
    const info = (v << 12) | rem;
    for (let i = 0; i < 18; i++) { const [a, b, on] = [size - 11 + (i % 3), Math.floor(i / 3), ((info >>> i) & 1) === 1]; set(a, b, on); set(b, a, on); }
  }
  const format = (mask: number) => {
    const d = (1 << 3) | mask;
    let rem = d;
    for (let i = 0; i < 10; i++) rem = (rem << 1) ^ ((rem >>> 9) * 0x537);
    const f = ((d << 10) | rem) ^ 0x5412;
    for (let i = 0; i < 15; i++) {
      const on = ((f >>> i) & 1) === 1;
      set(8, i < 6 ? i : i < 8 ? i + 1 : size - 15 + i, on);
      set(i < 8 ? size - 1 - i : i === 8 ? 7 : 14 - i, 8, on);
    }
    set(8, size - 8, true);
  };
  format(0);
  for (let right = size - 1, i = 0; right > 0; right -= 2) {
    if (right === 6) right = 5;
    const up = ((right + 1) & 2) === 0;
    for (let k = 0; k < size; k++) for (const x of [right, right - 1]) {
      const y = up ? size - 1 - k : k;
      if (!fixed[y]![x]) { dark[y]![x] = ((stream[i >> 3] ?? 0) >>> (7 - (i & 7))) % 2 === 1; i++; }
    }
  }
  // Any mask is valid. Take the one with the fewest runs of one colour, which cameras like best.
  const flip = (m: number) => dark.forEach((row, y) => row.forEach((_, x) => { if (!fixed[y]![x] && MASKS[m]!(x, y) === 0) row[x] = !row[x]; }));
  const noise = () => dark.reduce((s, row, y) => s + row.reduce((r, on, x) => r + (on === row[x + 1] && on === row[x + 2] ? 1 : 0) + (on === dark[y + 1]?.[x] && on === dark[y + 1]?.[x + 1] && on === row[x + 1] ? 3 : 0), 0), 0);
  const scores = MASKS.map((_, m) => { flip(m); const s = noise(); flip(m); return s; });
  const best = scores.indexOf(Math.min(...scores));
  flip(best);
  format(best);
  return dark;
}
