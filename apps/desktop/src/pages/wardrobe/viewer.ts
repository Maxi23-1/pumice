// A small WebGL2 viewer for Minecraft players. No dependencies.
//
//   const v = createViewer(canvas, { pose: "idle", interactive: true });
//   v.setSkin(image, "slim");
//
// It draws only when something changes: a still player costs nothing, and neither does one that is
// scrolled away, in a hidden window or in a window without focus.
import { CAPE_BOX, type Box, faceFrame, faceRect, FACES, type Hit, hitBox, JOINTS, type Layer, skinBoxes, type SkinVariant, type Vec3, WING_BOXES } from "./model";

export type Pose = "still" | "idle" | "walk" | "wave";
export type BackItem = "none" | "cape" | "elytra";

export interface ViewerOptions {
  pose?: Pose;
  /** Radians. 0 looks at the face; positive shows more of the player's right side. */
  yaw?: number;
  pitch?: number;
  /** Let the pointer, the wheel and the arrow keys turn and zoom. */
  interactive?: boolean;
  shadow?: boolean;
  /** Never move on its own. Defaults to what the system and the launcher say. */
  calm?: () => boolean;
}

/** Called with the pixel under the pointer. Return true from "down" to start a stroke. */
export type PaintHandler = (hit: Hit | undefined, phase: "hover" | "down" | "move" | "up") => boolean | void;

type Mat = Float32Array;

// ---- matrices, column by column ------------------------------------------------------------------

const mul = (a: Mat, b: Mat): Mat => {
  const o = new Float32Array(16);
  for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) for (let k = 0; k < 4; k++) o[c * 4 + r]! += a[k * 4 + r]! * b[c * 4 + k]!;
  return o;
};
const move = (x: number, y: number, z: number): Mat => new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1]);
const turn = (axis: 0 | 1 | 2, a: number): Mat => {
  const m = move(0, 0, 0);
  const [i, j] = [(axis + 1) % 3, (axis + 2) % 3];
  m[i * 5] = m[j * 5] = Math.cos(a);
  m[i * 4 + j] = Math.sin(a);
  m[j * 4 + i] = -Math.sin(a);
  return m;
};

// ---- poses ---------------------------------------------------------------------------------------

// Angles in this order: head x y z, arms x and z (right, left), legs x (right, left), cape, wings, height.
type Angles = number[];
const { sin, cos, PI } = Math;
const POSES: Record<Pose, (t: number) => Angles> = {
  still: () => [0, 0, 0, 0, -0.05, 0, 0.05, 0, 0, 0.1, 0.26, 0],
  idle: (t) => [0.03 * sin(t * 0.9), 0.16 * sin(t * 0.45), 0, 0.04 * sin(t * 1.1), -0.07 - 0.03 * sin(t * 1.5), -0.04 * sin(t * 1.1), 0.07 + 0.03 * sin(t * 1.5), 0, 0, 0.12 + 0.03 * sin(t * 1.2), 0.28 + 0.03 * sin(t), 0],
  walk: (t) => {
    const s = sin(t * 6.2);
    return [0.02 * s, 0, 0, 0.75 * s, -0.05, -0.75 * s, 0.05, -0.8 * s, 0.8 * s, 0.42 + 0.07 * cos(t * 12.4), 0.36 + 0.03 * s, 0.35 * Math.abs(cos(t * 6.2))];
  },
  wave: (t) => [-0.06, 0.12 * sin(t * 1.3), 0.08, 0, -2.7 + 0.3 * sin(t * 7.5), 0.05, 0.09, 0, 0, 0.13, 0.3, 0],
};
const POSE_NAMES = Object.keys(POSES) as Pose[];
/** The moment that represents each pose when nothing may move. */
const FROZEN: Record<Pose, number> = { still: 0, idle: 0, walk: 0.2, wave: 0.1 };
const only = (pose: Pose): Record<Pose, number> => ({ still: 0, idle: 0, walk: 0, wave: 0, [pose]: 1 });

function joints(a: Angles): Mat[] {
  const at = (i: number, x: number, y = 0, z = 0) => {
    const [px, py, pz] = JOINTS[i]!;
    return mul(mul(mul(move(px, py + a[11]!, pz), turn(2, z)), turn(1, y)), turn(0, x));
  };
  return [
    at(0, a[0]!, a[1]!, a[2]!),
    at(1, 0),
    at(2, a[3]!, 0, a[4]!),
    at(3, a[5]!, 0, a[6]!),
    at(4, a[7]!),
    at(5, a[8]!),
    at(6, -a[9]!, PI),
    at(7, a[10]!, 0, a[10]!),
    at(8, a[10]!, 0, -a[10]!),
  ];
}

// ---- shaders -------------------------------------------------------------------------------------

const VERTEX = `#version 300 es
uniform mat4 view,joint[9];uniform int show;
in vec3 pos,nor;in vec2 uv;in vec4 rect;in vec2 what;
out vec2 at;out vec3 up;flat out vec4 lim;flat out int bit;
void main(){int j=int(what.x);bit=int(what.y);at=uv;lim=rect;up=mat3(joint[j])*nor;
gl_Position=(show>>bit&1)==0?vec4(9,9,9,1):view*joint[j]*vec4(pos,1);}`;

// Texels keep sharp edges but are smoothed over one screen pixel, and never pick up colour from
// the neighbouring face.
const FRAGMENT = `#version 300 es
precision highp float;
uniform sampler2D skin,cape;uniform vec4 mark;uniform int grid;
in vec2 at;in vec3 up;flat in vec4 lim;flat in int bit;out vec4 o;
void main(){bool c=bit>11;vec2 unit=c?vec2(64,32):vec2(64);
vec2 size=vec2(c?textureSize(cape,0):textureSize(skin,0)),k=size/unit,p=at*k,w=max(fwidth(p),1e-4),s=floor(p+.5);
vec2 q=clamp(s+clamp((p-s)/w,-.5,.5),lim.xy*k+.5,lim.zw*k-.5)/size;
vec4 t=c?texture(cape,q):texture(skin,q);
if(bit<6)t.a=1.;
vec3 n=normalize(gl_FrontFacing?up:-up);
float l=.63+.13*n.y+.3*max(0.,dot(n,normalize(vec3(-.45,.55,.8))))+.08*max(0.,dot(n,vec3(.9,.1,-.4)));
t.rgb*=min(l,1.08);
if(!c&&grid==1+bit/6){vec2 g=abs(fract(at-.5)-.5)/fwidth(at);t=mix(t,vec4(0,0,0,max(t.a,.6)),.3*(1.-clamp(min(g.x,g.y),0.,1.)));}
vec2 a=floor(at);
if(!c&&(a==mark.xy||a==mark.zw)){vec2 f=abs(fract(at)-.5);float e=step(.36,max(f.x,f.y));t=mix(t,vec4(1),e*.9+.12);}
if(t.a<.02)discard;o=t;}`;

const FLOOR_VERTEX = `#version 300 es
uniform mat4 view;out vec2 p;
void main(){p=(vec2(gl_VertexID&1,gl_VertexID>>1)*2.-1.)*22.;gl_Position=view*vec4(p.x,0,p.y,1);}`;
const FLOOR_FRAGMENT = `#version 300 es
precision highp float;uniform vec4 feet;uniform float lift;in vec2 p;out vec4 o;
float b(vec2 c,vec2 r){vec2 d=(p-c)/r;return exp(-dot(d,d));}
void main(){o=vec4(0,0,0,.24*b(vec2(0),vec2(8.5,6.5))+(.3-lift)*(b(feet.xy,vec2(2.7,3))+b(feet.zw,vec2(2.7,3))));}`;

// ---- the viewer ----------------------------------------------------------------------------------

export interface Viewer {
  setSkin(image: TexImageSource, variant: SkinVariant): void;
  /** `image` holds the cape and the wings, 64x32 or a multiple of it. */
  setBack(item: BackItem, image?: TexImageSource): void;
  /** Hide or show parts: bits 0 to 5 are the body, 6 to 11 the outer layer, in the order of `PARTS`. */
  setParts(mask: number): void;
  setPose(pose: Pose): void;
  /** Paint on the player. Dragging next to it still turns it. */
  setPaint(handler: PaintHandler | undefined, layer?: Layer): void;
  /** Outline one or two pixels of the skin. */
  setMark(a?: [number, number], b?: [number, number]): void;
  /** Turn to a side, smoothly unless motion is off. */
  turnTo(yaw: number, pitch?: number, zoom?: number): void;
  /** Look at a side from the next picture on. */
  face(yaw: number): void;
  zoomBy(factor: number): void;
  /** Draw now, for pictures of a canvas that is not on the page. */
  render(width: number, height: number): void;
  /** The pixel of the skin under a point of the canvas, in CSS pixels. */
  pick(x: number, y: number, layer: Layer): Hit | undefined;
  /** What is on the canvas now, with a see-through background. */
  photo(): Promise<Blob | null>;
  dispose(): void;
}

/** Half the field of view, as a slope. Narrow, like the lens of a portrait. */
const LENS = 0.2;
const STRIDE = 14;
const CAPE_BIT = 12;
const WING_BIT = 13;
/** Corners of the six parts, and of their outer layer. */
const HALF = 216;

/** Throws when the computer has no WebGL2. */
export function createViewer(canvas: HTMLCanvasElement, o: ViewerOptions = {}): Viewer {
  const gl = canvas.getContext("webgl2", { antialias: true, powerPreference: "low-power" })!;
  if (!gl) throw new Error("WebGL2 is not available");
  const calm = o.calm ?? (() => document.documentElement.dataset.motion === "off" || matchMedia("(prefers-reduced-motion: reduce)").matches);
  const HOME = [o.yaw ?? 0.45, o.pitch ?? 0.1, 1] as const;
  let [yaw, pitch, zoom]: number[] = [...HOME];
  let pose: Pose = o.pose ?? "still";
  let weights = only(pose);
  let clock = FROZEN[pose];
  let variant: SkinVariant = "classic";
  let skin: TexImageSource | undefined;
  let cape: TexImageSource | undefined;
  let back: BackItem = "none";
  let parts = 0xfff;
  let paint: PaintHandler | undefined;
  let paintLayer: Layer = 0;
  let mark = [-1, -1, -1, -1];
  let boxes: Box[] = [];
  let matrices: Mat[] = [];
  let count = 0;
  let body: ReturnType<typeof program>;
  let floor: ReturnType<typeof program>;
  let textures: WebGLTexture[] = [];

  let watching = false;
  let onScreen = true;
  let awake = true;
  let focused = true;
  let lost = false;
  let dragging = false;
  let frame = 0;
  let last = 0;
  let skip = false;
  let spin = [0, 0];
  let goal: number[] | undefined;
  const off: (() => void)[] = [];

  // ---- when to draw ----

  /** Ask for a frame. */
  const draw = () => {
    if (!frame && !lost && onScreen && awake && watching) frame = requestAnimationFrame(tick);
  };
  const stop = () => {
    cancelAnimationFrame(frame);
    frame = last = 0;
  };
  const tick = (now: number) => {
    frame = 0;
    // Breathing looks the same at half the rate.
    if (pose === "idle" && weights.idle === 1 && !goal && !dragging && !spin[0] && (skip = !skip)) return draw();
    const more = advance(last ? Math.min(0.05, (now - last) / 1000) : 1 / 60);
    last = more ? now : 0;
    if (more) draw();
    resize(canvas.clientWidth * devicePixelRatio, canvas.clientHeight * devicePixelRatio);
    paintFrame();
  };

  /** Move everything on by `dt` seconds. Returns whether there is more to come. */
  const advance = (dt: number): boolean => {
    const still = calm();
    let busy = !still && focused && pose !== "still";
    clock = still ? FROZEN[pose] : clock + dt;
    for (const p of POSE_NAMES) {
      const to = +(p === pose);
      const w = still ? to : weights[p] + (to - weights[p]) * (1 - Math.exp(-dt * 9));
      weights[p] = Math.abs(w - to) < 0.004 ? to : w;
      busy ||= weights[p] !== to;
    }
    if (goal) {
      const now = [yaw, pitch, zoom];
      const k = 1 - Math.exp(-dt * 10);
      const gap = Math.max(...goal.map((g, i) => Math.abs(g - now[i]!)));
      [yaw, pitch, zoom] = gap < 0.002 || still ? goal : goal.map((g, i) => now[i]! + (g - now[i]!) * k);
      if (gap < 0.002 || still) goal = undefined;
      busy = true;
    } else if (!dragging && (spin[0] || spin[1])) {
      look(spin[0]! * dt, spin[1]! * dt);
      spin = Math.hypot(...spin) < 0.03 ? [0, 0] : spin.map((v) => v * Math.exp(-dt * 4.2));
      busy = true;
    }
    return busy;
  };

  const tilt = (v: number) => Math.min(1.2, Math.max(-0.7, v));
  const look = (y: number, p: number) => {
    yaw! += y;
    pitch = tilt(pitch! + p);
  };
  const turnTo = (y: number, p = 0.1, z = zoom!) => {
    spin = [0, 0];
    // The short way round.
    goal = [yaw! + Math.atan2(sin(y - yaw!), cos(y - yaw!)), p, z];
    draw();
  };
  const zoomBy = (f: number) => {
    zoom = Math.min(4, Math.max(0.7, zoom! * f));
    draw();
  };
  const resize = (w: number, h: number) => {
    w = Math.max(1, Math.round(w));
    h = Math.max(1, Math.round(h));
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
  };

  /** Distance that fits the whole player whatever the shape of the canvas, and the height to look at. */
  const camera = (w: number, h: number) => {
    const wide = back === "elytra" ? 32 : 22;
    const fit = Math.max(37, (wide * h) / w) / 2 / LENS;
    // Zooming in goes to the upper body, where the details are.
    return [fit / zoom! + 5, 16 + Math.min(1, Math.max(0, zoom! - 1)) * 6] as const;
  };

  // ---- drawing ----

  const paintFrame = () => {
    if (lost || !skin) return;
    const { width: w, height: h } = canvas;
    const [distance, centre] = camera(w, h);
    const lens = new Float32Array(16);
    lens[0] = h / w / LENS;
    lens[5] = 1 / LENS;
    // Planes at a quarter and at twice the distance.
    lens[10] = -9 / 7;
    lens[11] = -1;
    lens[14] = (-4 / 7) * distance;
    const view = [move(0, 0, -distance), turn(0, pitch!), turn(1, yaw!), move(0, -centre, 0)].reduce(mul, lens);
    const angles: Angles = Array(12).fill(0);
    for (const p of POSE_NAMES) if (weights[p]) POSES[p](clock).forEach((a, i) => (angles[i]! += a * weights[p]));
    matrices = joints(angles);

    gl.viewport(0, 0, w, h);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.disable(gl.CULL_FACE);

    if (o.shadow !== false && pitch! > -0.02) {
      gl.disable(gl.DEPTH_TEST);
      gl.useProgram(floor.id);
      gl.uniformMatrix4fv(floor.view!, false, view);
      gl.uniform4f(floor.feet!, -2, -12 * sin(angles[7]!), 2, -12 * sin(angles[8]!));
      gl.uniform1f(floor.lift!, angles[11]! * 0.3);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }

    gl.enable(gl.DEPTH_TEST);
    gl.useProgram(body.id);
    gl.uniformMatrix4fv(body.view!, false, view);
    gl.uniformMatrix4fv(body.joint!, false, matrices.flatMap((m) => [...m]));
    gl.uniform1i(body.show!, parts | (back === "none" ? 0 : 1 << (back === "cape" ? CAPE_BIT : WING_BIT)));
    gl.uniform1i(body.cape!, 1);
    gl.uniform4fv(body.mark!, mark);
    gl.uniform1i(body.grid!, paint ? 1 + paintLayer : 0);
    // Cape and wings are cut out rather than see-through, so they only need both sides.
    if (back !== "none") gl.drawArrays(gl.TRIANGLES, 2 * HALF, count - 2 * HALF);
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
    gl.drawArrays(gl.TRIANGLES, 0, HALF);
    // The inside of the outer layer first, then the outside, so that glass visors blend correctly.
    for (const side of [gl.FRONT, gl.BACK]) {
      gl.cullFace(side);
      gl.drawArrays(gl.TRIANGLES, HALF, HALF);
    }
  };

  // ---- resources ----

  const program = (vertex: string, fragment: string) => {
    const id = gl.createProgram();
    [vertex, fragment].forEach((source, i) => {
      const s = gl.createShader(i ? gl.FRAGMENT_SHADER : gl.VERTEX_SHADER)!;
      gl.shaderSource(s, source);
      gl.compileShader(s);
      gl.attachShader(id, s);
    });
    // Fixed places, because both programs share the vertex layout.
    ["pos", "nor", "uv", "rect", "what"].forEach((n, i) => gl.bindAttribLocation(id, i, n));
    gl.linkProgram(id);
    if (!gl.getProgramParameter(id, gl.LINK_STATUS) && !gl.isContextLost()) throw new Error(gl.getProgramInfoLog(id)!);
    const [view, joint, show, capeAt, markAt, grid, feet, lift] = ["view", "joint", "show", "cape", "mark", "grid", "feet", "lift"].map((n) => gl.getUniformLocation(id, n));
    return { id, view, joint, show, cape: capeAt, mark: markAt, grid, feet, lift };
  };

  const build = () => {
    boxes = [...skinBoxes(variant), CAPE_BOX, ...WING_BOXES];
    const data = boxes.flatMap((b, n) => boxVertices(b, Math.min(n, WING_BIT)));
    count = data.length / STRIDE;
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(data), gl.STATIC_DRAW);
  };

  const upload = (slot: 0 | 1, image: TexImageSource | undefined) => {
    if (lost) return;
    gl.activeTexture(gl.TEXTURE0 + slot);
    gl.bindTexture(gl.TEXTURE_2D, textures[slot]!);
    for (const k of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    if (image) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
    else gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
  };

  /** Everything that lives on the graphics card. Runs again when the card was lost. */
  const setUp = () => {
    body = program(VERTEX, FRAGMENT);
    floor = program(FLOOR_VERTEX, FLOOR_FRAGMENT);
    textures = [gl.createTexture(), gl.createTexture()];
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
    gl.bindVertexArray(gl.createVertexArray());
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    build();
    let from = 0;
    [3, 3, 2, 4, 2].forEach((size, i) => {
      gl.enableVertexAttribArray(i);
      gl.vertexAttribPointer(i, size, gl.FLOAT, false, STRIDE * 4, from * 4);
      from += size;
    });
    upload(0, skin);
    upload(1, cape);
  };

  // ---- the pointer ----

  const pick = (x: number, y: number, layer: Layer): Hit | undefined => {
    const { clientWidth: w, clientHeight: h } = canvas;
    const [distance, centre] = camera(w, h);
    // From the eye through that point, turned back into the space of the player.
    const undo = [turn(1, -yaw!), turn(0, -pitch!)].reduce(mul, move(0, centre, 0));
    const dir = apply(undo, [(((2 * x) / w - 1) * LENS * w) / h, (1 - (2 * y) / h) * LENS, -1], 0);
    const eye = apply(undo, [0, 0, distance], 1);
    let best: Hit | undefined;
    boxes.slice(layer * 6, layer * 6 + 6).forEach((b, part) => {
      const m = matrices[b.joint];
      if (!m || !((parts >> (part + layer * 6)) & 1)) return;
      const hit = hitBox(b, unapply(m, [eye[0] - m[12]!, eye[1] - m[13]!, eye[2] - m[14]!]), unapply(m, dir));
      if (hit && (!best || hit.distance < best.distance)) best = { ...hit, part, layer };
    });
    return best;
  };

  const listen = <E extends Event>(on: EventTarget, types: string, fn: (e: E) => void) => {
    for (const type of types.split(" ")) {
      on.addEventListener(type, fn as EventListener, { passive: false });
      off.push(() => on.removeEventListener(type, fn as EventListener));
    }
  };

  const watch = () => {
    watching = true;
    const seen = new IntersectionObserver(([e]) => {
      onScreen = !!e?.isIntersecting;
      onScreen ? draw() : stop();
    });
    const sized = new ResizeObserver(draw);
    seen.observe(canvas);
    sized.observe(canvas);
    off.push(() => (seen.disconnect(), sized.disconnect()));
    const wake = () => {
      awake = document.visibilityState === "visible";
      focused = document.hasFocus();
      awake ? draw() : stop();
    };
    listen(document, "visibilitychange", wake);
    listen(window, "focus blur", wake);
  };

  const control = () => {
    const held = new Map<number, [number, number]>();
    let painting = false;
    let stamp = 0;
    const send = (e: PointerEvent, phase: "hover" | "down" | "move" | "up") => {
      if (!paint) return false;
      const r = canvas.getBoundingClientRect();
      return !!paint(pick(e.clientX - r.left, e.clientY - r.top, paintLayer), phase);
    };
    listen<PointerEvent>(canvas, "pointerdown", (e) => {
      canvas.setPointerCapture(e.pointerId);
      held.set(e.pointerId, [e.clientX, e.clientY]);
      goal = undefined;
      spin = [0, 0];
      painting = held.size === 1 && !e.button && send(e, "down");
      dragging = !painting;
      stamp = e.timeStamp;
    });
    listen<PointerEvent>(canvas, "pointermove", (e) => {
      const was = held.get(e.pointerId);
      if (!was || painting) return void send(e, was ? "move" : "hover");
      const step = [(e.clientX - was[0]) * 0.0095, (e.clientY - was[1]) * 0.0075];
      const other = [...held].find(([id]) => id !== e.pointerId)?.[1];
      if (other) {
        const gap = (x: number, y: number) => Math.hypot(x - other[0], y - other[1]);
        zoomBy(gap(e.clientX, e.clientY) / Math.max(1, gap(...was)));
      } else {
        look(step[0]!, step[1]!);
        const dt = Math.max(8, e.timeStamp - stamp) / 1000;
        // Smoothed, so that one odd event does not throw the player around.
        spin = spin.map((v, i) => v * 0.6 + Math.max(-9, Math.min(9, step[i]! / dt)) * 0.4);
      }
      stamp = e.timeStamp;
      held.set(e.pointerId, [e.clientX, e.clientY]);
      draw();
    });
    listen<PointerEvent>(canvas, "pointerup pointercancel", (e) => {
      if (!held.delete(e.pointerId)) return;
      if (painting) send(e, "up");
      painting = dragging = false;
      // Held still before letting go: stay.
      if (calm() || e.timeStamp - stamp > 60) spin = [0, 0];
      draw();
    });
    listen(canvas, "pointerleave", () => paint?.(undefined, "hover"));
    listen(canvas, "dblclick", () => paint || turnTo(...HOME));
    listen<WheelEvent>(canvas, "wheel", (e) => {
      e.preventDefault();
      zoomBy(Math.exp(-e.deltaY * 0.0012));
    });
    listen<KeyboardEvent>(canvas, "keydown", (e) => {
      const step = { ArrowLeft: [-0.26, 0], ArrowRight: [0.26, 0], ArrowUp: [0, 0.14], ArrowDown: [0, -0.14] }[e.key];
      const near = { "+": 1.15, "=": 1.15, "-": 0.87 }[e.key];
      if (!step && !near) return;
      e.preventDefault();
      if (near) zoomBy(near);
      else turnTo((goal?.[0] ?? yaw!) + step![0]!, tilt((goal?.[1] ?? pitch!) + step![1]!));
    });
  };

  setUp();
  listen(canvas, "webglcontextlost", (e) => {
    e.preventDefault();
    lost = true;
    stop();
  });
  listen(canvas, "webglcontextrestored", () => {
    lost = false;
    setUp();
    draw();
  });
  if (canvas.isConnected || o.interactive) watch();
  if (o.interactive) control();

  return {
    setSkin(image, v) {
      skin = image;
      if (v !== variant) {
        variant = v;
        build();
      }
      upload(0, skin);
      draw();
    },
    setBack(item, image) {
      back = image ? item : "none";
      upload(1, (cape = image));
      draw();
    },
    setParts(mask) {
      parts = mask;
      draw();
    },
    setPose(p) {
      pose = p;
      // Start where the pose looks best instead of in the middle of a step.
      if (weights[p] < 0.02) clock = FROZEN[p];
      draw();
    },
    setPaint(handler, layer = 0) {
      paint = handler;
      paintLayer = layer;
      draw();
    },
    setMark(a = [-1, -1], b = [-1, -1]) {
      mark = [...a, ...b];
      draw();
    },
    turnTo,
    face: (y) => void (yaw = y),
    zoomBy,
    render(w, h) {
      resize(w, h);
      weights = only(pose);
      clock = FROZEN[pose];
      paintFrame();
    },
    pick,
    photo() {
      // Browsers empty the canvas after showing it, so it is drawn again just before.
      paintFrame();
      return new Promise((done) => canvas.toBlob(done, "image/png"));
    },
    dispose() {
      stop();
      off.forEach((f) => f());
      // Browsers keep only a few contexts alive.
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    },
  };
}

/** `w` is 1 for places and 0 for directions. */
function apply(m: Mat, [x, y, z]: Vec3, w: number): Vec3 {
  return [0, 1, 2].map((r) => m[r]! * x + m[4 + r]! * y + m[8 + r]! * z + m[12 + r]! * w) as Vec3;
}
/** The opposite turn. Joints never stretch, so the transpose undoes them. */
function unapply(m: Mat, [x, y, z]: Vec3): Vec3 {
  return [0, 1, 2].map((r) => m[r * 4]! * x + m[r * 4 + 1]! * y + m[r * 4 + 2]! * z) as Vec3;
}

/** Two triangles per face: place, normal, texture place, texture limits, joint, visibility bit. */
export function boxVertices(b: Box, bit: number): number[] {
  const side = b.flip ? -1 : 1;
  return FACES.flatMap((f) => {
    const { at, right, down } = faceFrame(b, f);
    const [u, v, w, h] = faceRect(b, f);
    const cross: Vec3 = [down[1] * right[2] - down[2] * right[1], down[2] * right[0] - down[0] * right[2], down[0] * right[1] - down[1] * right[0]];
    const len = Math.hypot(...cross) * (f === "bottom" ? -1 : 1);
    const corner = (i: number, j: number) => [
      side * (at[0] + right[0] * i + down[0] * j),
      at[1] + right[1] * i + down[1] * j,
      at[2] + right[2] * i + down[2] * j,
      (side * cross[0]) / len,
      cross[1] / len,
      cross[2] / len,
      u + w * i,
      v + h * j,
      u,
      v,
      u + w,
      v + h,
      b.joint,
      bit,
    ];
    const [a, r, d, c] = [corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1)];
    // Seen from outside, texture down then right runs counter-clockwise, except on the underside.
    return (f === "bottom") !== !!b.flip ? [a, r, d, d, r, c].flat() : [a, d, r, r, d, c].flat();
  });
}
