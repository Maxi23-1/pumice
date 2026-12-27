// Pictures people bring: made small enough to keep, before they go to the core.
export interface OwnImage {
  /** Base64 of the file. */
  data: string;
  kind: "webp" | "png" | "gif";
  /** For showing it right away. Give it back with `URL.revokeObjectURL`. */
  preview: string;
}

const LIMIT = { icon: [256, 256], banner: [1920, 1080] } as const;

const base64 = async (b: Blob) => {
  const bytes = new Uint8Array(await b.arrayBuffer());
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
};

/** Icons are cut to a square, covers only made smaller. Animated GIFs stay as they are. */
export async function ownImage(file: Blob, slot: "icon" | "banner"): Promise<OwnImage> {
  if (file.type === "image/gif" && file.size < 6_000_000) return { data: await base64(file), kind: "gif", preview: URL.createObjectURL(file) };
  const img = await createImageBitmap(file);
  const [w, h] = LIMIT[slot];
  const square = Math.min(img.width, img.height);
  const [sw, sh] = slot === "icon" ? [square, square] : [img.width, img.height];
  const k = Math.min(1, w / sw, h / sh);
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(sw * k));
  c.height = Math.max(1, Math.round(sh * k));
  const g = c.getContext("2d")!;
  g.imageSmoothingQuality = "high";
  // Pixel drawings are made bigger or smaller without blur.
  g.imageSmoothingEnabled = square > 128;
  g.drawImage(img, (img.width - sw) / 2, (img.height - sh) / 2, sw, sh, 0, 0, c.width, c.height);
  img.close();
  const make = (type: string) => new Promise<Blob | null>((done) => c.toBlob(done, type, 0.9));
  let out = await make("image/webp");
  // Some web views cannot write WebP and hand back a PNG.
  if (!out) out = await make("image/png");
  if (!out) throw new Error("This picture could not be read");
  return { data: await base64(out), kind: out.type === "image/webp" ? "webp" : "png", preview: URL.createObjectURL(out) };
}

/** Ask for a picture with the system's own dialog. */
export const chooseImage = () =>
  new Promise<File | undefined>((done) => {
    const i = Object.assign(document.createElement("input"), { type: "file", accept: "image/png,image/jpeg,image/webp,image/gif,image/avif,image/bmp" });
    i.onchange = () => done(i.files?.[0]);
    i.oncancel = () => done(undefined);
    i.click();
  });

export const pastedImage = (e: ClipboardEvent) => [...(e.clipboardData?.files ?? [])].find((f) => f.type.startsWith("image/"));
