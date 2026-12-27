// Builds the community gallery: packs examples/ (and anything else listed there) into themes/ and
// plugins/, and writes the two index files. Run it, sign both files, and commit the result:
//
//   node scripts/build-index.mjs
//   cargo run -p pumice-extend --example pumice-sign -- sign <index key> themes/index.json
//   cargo run -p pumice-extend --example pumice-sign -- sign <index key> plugins/index.json
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { crc32 } from "node:zlib";

const RAW = "https://raw.githubusercontent.com/Maxi23-1/pumice/main";
const root = new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
const at = (...p) => join(root, ...p);
const sha256 = (b) => createHash("sha256").update(b).digest("hex");
const read = (p) => JSON.parse(readFileSync(p, "utf8"));

/** A stored zip with fixed dates, so that the same input always gives the same bytes. */
function zip(files) {
  const parts = [];
  const central = [];
  let offset = 0;
  for (const [name, data] of files) {
    const n = Buffer.from(name);
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0);
    head.writeUInt16LE(20, 4);
    head.writeUInt16LE(0x0800, 6);
    head.writeUInt16LE(0x5a21, 12); // 2025-01-01
    head.writeUInt32LE(crc32(data), 14);
    head.writeUInt32LE(data.length, 18);
    head.writeUInt32LE(data.length, 22);
    head.writeUInt16LE(n.length, 26);
    const entry = Buffer.alloc(46);
    entry.writeUInt32LE(0x02014b50, 0);
    entry.writeUInt16LE(20, 4);
    head.copy(entry, 6, 4, 30);
    entry.writeUInt32LE(offset, 42);
    parts.push(head, n, data);
    central.push(entry, n);
    offset += 30 + n.length + data.length;
  }
  const dir = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(dir.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, dir, end]);
}

const walk = (dir) =>
  readdirSync(dir, { withFileTypes: true })
    .sort((a, b) => (a.name < b.name ? -1 : 1))
    .flatMap((e) => (e.isDirectory() ? walk(join(dir, e.name)) : [join(dir, e.name)]));

/** Text files are stored with Unix line ends whatever git did to them on this computer. */
const bytes = (f) => {
  const b = readFileSync(f);
  return /\.(json|js|css|md|txt)$/.test(f) ? Buffer.from(b.toString("utf8").replaceAll("\r\n", "\n")) : b;
};

function version(kind, file, data, v, extra = {}) {
  mkdirSync(at(kind, "packages"), { recursive: true });
  writeFileSync(at(kind, "packages", file), data);
  return { version: v, url: `${RAW}/${kind}/packages/${file}`, sha256: sha256(data), size: data.length, ...extra };
}

function write(kind, items) {
  const file = at(kind, "index.json");
  const old = existsSync(file) ? read(file) : { serial: 0, items: [] };
  // Keep the dates of versions that did not change.
  const known = new Map(old.items.flatMap((i) => i.versions.map((v) => [`${i.id}@${v.sha256}`, v.publishedAt])));
  const now = Date.now();
  for (const i of items) for (const v of i.versions) v.publishedAt = known.get(`${i.id}@${v.sha256}`) ?? now;
  // Two years: long enough for a project that rests, short enough to notice a frozen copy.
  const index = { serial: old.serial + 1, expires: now + 2 * 365 * 86_400_000, items, revoked: old.revoked ?? [] };
  writeFileSync(file, `${JSON.stringify(index, null, 1)}\n`);
  console.log(`${kind}: ${items.length} items, serial ${index.serial}`);
}

for (const kind of ["themes", "plugins"]) rmSync(at(kind, "packages"), { recursive: true, force: true });

write(
  "themes",
  walk(at("examples", "themes"))
    .filter((f) => f.endsWith(".pumice-theme.json"))
    .map((f) => {
      const data = bytes(f);
      const t = JSON.parse(data.toString("utf8"));
      const { id, name, author, description, modes, style, seed } = t;
      return { id, name, author, description, modes, style, seed, hasCss: !!t.css, versions: [version("themes", `${id}-${t.version}.pumice-theme.json`, data, t.version)] };
    }),
);

const permissions = (p = {}) => {
  const out = (p.api ?? []).map((s) => `api:${s}`);
  for (const n of p.net ?? []) out.push(`net:${n}`);
  for (const f of p.fs ?? []) out.push(`fs:${f.access}:${f.path}`);
  if (p.accounts) out.push(`accounts:${p.accounts}`);
  if (p.notifications) out.push("notifications");
  if (p.clipboard) out.push("clipboard");
  return out;
};

write(
  "plugins",
  readdirSync(at("examples", "plugins")).map((dir) => {
    const base = at("examples", "plugins", dir);
    const m = read(join(base, "plugin.json"));
    const data = zip(walk(base).map((f) => [relative(base, f).replaceAll("\\", "/"), bytes(f)]));
    const { id, name, author, description, homepage, license } = m;
    return { id, name, author, description, homepage, license, tags: [], versions: [version("plugins", `${id}-${m.version}.pumiceplugin`, data, m.version, { permissions: permissions(m.permissions) })] };
  }),
);
