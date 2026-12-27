// Builds the `pumice` object of a plugin. Everything here runs inside the sandbox, so none of it is
// a security boundary: the launcher checks every request again on the other side of `start`/`sync`.
(function (start, sync, done, bootText) {
  "use strict";
  const boot = JSON.parse(bootText);
  const pending = new Map();
  const listeners = new Map();
  const timers = new Map();
  const handlers = { command: new Map(), panel: new Map(), source: new Map() };
  let seq = 0;
  let settings = boot.settings;
  let ready = Promise.resolve();

  const ask = (op, args) =>
    new Promise((resolve, reject) => {
      const id = ++seq;
      pending.set(id, [resolve, reject]);
      start(id, op, JSON.stringify(args ?? {}));
    });
  const tell = (op, args) => sync(op, JSON.stringify(args ?? {}));

  function toError(e) {
    const err = new Error(e.message);
    err.name = "PumiceError";
    err.code = e.code;
    if (e.hint) err.hint = e.hint;
    return err;
  }
  const need = (fn, what) => {
    if (typeof fn !== "function") throw new TypeError(`${what} must be a function`);
    return fn;
  };

  const show = (v) => {
    if (typeof v === "string") return v;
    if (v instanceof Error) return `${v}${v.stack ? "\n" + v.stack.trimEnd() : ""}`;
    try {
      return JSON.stringify(v) ?? String(v);
    } catch {
      return String(v);
    }
  };
  const logger = (level) => (...a) => tell("log", { level, text: a.map(show).join(" ") });
  const log = Object.assign(logger("info"), {
    debug: logger("debug"),
    info: logger("info"),
    warn: logger("warn"),
    error: logger("error"),
  });

  function timer(fn, ms, args, repeat) {
    need(fn, "The callback");
    const id = ++seq;
    timers.set(id, [fn, args, repeat]);
    try {
      tell("timer", { id, ms: Math.max(0, Number(ms) || 0), repeat });
    } catch (e) {
      timers.delete(id);
      throw e;
    }
    return id;
  }
  function clear(id) {
    if (timers.delete(id)) tell("clearTimer", { id });
  }

  const registry = (kind) => (id, value) => {
    const known = boot[kind];
    if (!known.includes(id)) throw new Error(`"${id}" is not listed under "contributes" in plugin.json`);
    handlers[kind].set(id, value);
  };

  const pumice = {
    plugin: Object.freeze(boot.plugin),
    launcher: Object.freeze(boot.launcher),
    get locale() {
      return boot.locale;
    },
    call: (method, params) => ask("call", { method, params: params ?? {} }),
    on(event, fn) {
      need(fn, "The listener");
      let set = listeners.get(event);
      if (!set) {
        tell("subscribe", { event });
        listeners.set(event, (set = new Set()));
      }
      set.add(fn);
      return () => set.delete(fn);
    },
    commands: {
      register: (id, fn) => registry("command")(id, need(fn, "The command")),
    },
    panels: {
      register(id, panel) {
        if (typeof panel === "function") panel = { render: panel };
        need(panel?.render, "render");
        registry("panel")(id, panel);
      },
      refresh: (id) => void tell("refresh", { panel: id }),
    },
    sources: {
      register: (id, source) => registry("source")(id, source),
    },
    net: {
      async fetch(url, options) {
        const r = await ask("fetch", { url: String(url), ...options });
        return {
          ...r,
          ok: r.status >= 200 && r.status < 300,
          text: () => r.body,
          json: () => JSON.parse(r.body),
        };
      },
    },
    fs: {
      readText: (path, o) => ask("fs.read", { path, ...o }),
      readBase64: (path, o) => ask("fs.read", { path, ...o, base64: true }),
      writeText: (path, data, o) => ask("fs.write", { path, data: String(data), ...o }),
      writeBase64: (path, data, o) => ask("fs.write", { path, data: String(data), ...o, base64: true }),
      list: (path, o) => ask("fs.list", { path, ...o }),
      stat: (path, o) => ask("fs.stat", { path, ...o }),
      remove: (path, o) => ask("fs.remove", { path, ...o }),
    },
    storage: {
      get: async (key, fallback) => (await ask("storage.get", { key })) ?? fallback ?? null,
      set: (key, value) => ask("storage.set", { key, value: value ?? null }),
      delete: (key) => ask("storage.set", { key, value: null }),
      keys: () => ask("storage.keys"),
    },
    settings: {
      get: (key) => (key === undefined ? { ...settings } : settings[key]),
    },
    clipboard: { writeText: (text) => ask("clipboard", { text: String(text) }) },
    notify: (title, options) =>
      ask("notify", { title: String(title), ...(typeof options === "string" ? { body: options } : options) }),
    log,
    t(key, args) {
      let s = boot.texts[key] ?? key;
      for (const [k, v] of Object.entries(args ?? {})) s = s.split(`{${k}}`).join(String(v));
      return s;
    },
  };
  for (const v of Object.values(pumice)) if (v && typeof v === "object") Object.freeze(v);

  const define = (name, value) => Object.defineProperty(globalThis, name, { value, enumerable: false });
  define("pumice", Object.freeze(pumice));
  define("console", Object.freeze({ log, debug: log.debug, info: log.info, warn: log.warn, error: log.error }));
  define("setTimeout", (fn, ms, ...a) => timer(fn, ms, a, false));
  define("setInterval", (fn, ms, ...a) => timer(fn, ms, a, true));
  define("clearTimeout", clear);
  define("clearInterval", clear);

  async function run(fn, args, where) {
    try {
      await fn(...args);
    } catch (e) {
      log.error(`${where}:`, e);
    }
  }

  const find = (kind, id) => {
    const h = handlers[kind].get(id);
    if (!h) throw new Error(`The plugin did not register the ${kind} "${id}"`);
    return h;
  };

  async function invoke({ kind, id, op, params }) {
    await ready;
    if (kind === "command") return find("command", id)(params);
    if (kind === "source") {
      const s = find("source", id);
      if (!Object.hasOwn(s, op) || typeof s[op] !== "function") throw new Error(`The source "${id}" has no "${op}"`);
      return s[op](params);
    }
    const panel = find("panel", id);
    if (op === "event" && panel.onEvent) await panel.onEvent(params.event, params.context);
    return panel.render(params.context);
  }

  return function dispatch(kind, text, extra) {
    switch (kind) {
      case "main":
        ready = Promise.resolve(extra);
        ready.then(
          () => done(0, true, "null"),
          (e) => done(0, false, show(e)),
        );
        return;
      case "settle": {
        const { id, ok, value } = JSON.parse(text);
        const p = pending.get(id);
        pending.delete(id);
        if (p) ok ? p[0](value) : p[1](toError(value));
        return;
      }
      case "event": {
        const { name, payload } = JSON.parse(text);
        if (name === "settings") settings = payload;
        for (const fn of [...(listeners.get(name) ?? [])]) run(fn, [payload], `Listener of "${name}"`);
        return;
      }
      case "timer": {
        const id = Number(text);
        const t = timers.get(id);
        if (!t) return;
        if (!t[2]) timers.delete(id);
        run(t[0], t[1], "Timer");
        return;
      }
      case "invoke": {
        const m = JSON.parse(text);
        invoke(m).then(
          (v) => done(m.req, true, JSON.stringify(v) ?? "null"),
          (e) => done(m.req, false, show(e)),
        );
        return;
      }
    }
  };
})
