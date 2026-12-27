// Types of the Pumice plugin API, version 1. MIT licensed.
//
// Copy this file next to your plugin and add `/// <reference path="./index.d.ts" />` to main.js, or
// list it in the "types" of a tsconfig.

export {};

declare global {
  /** Everything a plugin can reach. Each call is checked against the permissions the user granted. */
  const pumice: Pumice;

  function setTimeout<A extends unknown[]>(fn: (...args: A) => void, ms?: number, ...args: A): number;
  /** The shortest interval is 50 ms. A plugin can have 256 timers. */
  function setInterval<A extends unknown[]>(fn: (...args: A) => void, ms?: number, ...args: A): number;
  function clearTimeout(id: number | undefined): void;
  function clearInterval(id: number | undefined): void;
  /** Writes to the plugin's log, like `pumice.log`. */
  const console: Record<"log" | "debug" | "info" | "warn" | "error", (...values: unknown[]) => void>;

  type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

  interface Pumice {
    readonly plugin: { readonly id: string; readonly name: string; readonly version: string };
    readonly launcher: { readonly version: string; readonly apiVersion: string; readonly os: string };
    /** Language of the launcher, such as `es-AR`. */
    readonly locale: string;

    /**
     * Call a launcher method, for example `pumice.call("instances.list")`. `docs/api.md` lists all of
     * them with their permission. Parameters that would run a program or name a file outside an
     * instance are refused whatever the permission.
     */
    call<T = any>(method: string, params?: object): Promise<T>;

    /** Listen to an event. Returns a function that stops listening. */
    on<E extends keyof PumiceEvents>(event: E, fn: (payload: PumiceEvents[E]) => void | Promise<void>): () => void;

    commands: {
      /** `id` must be listed under `contributes.commands`. The result goes back to the caller. */
      register(id: string, fn: (args: any) => Json | void | Promise<Json | void>): void;
    };
    panels: {
      /** `id` must be listed under `contributes.panels`. */
      register(id: string, panel: Panel | Panel["render"]): void;
      /** Ask the launcher to draw the panel again, if it is on screen. */
      refresh(id: string): void;
    };
    sources: {
      /** `id` must be listed under `contributes.contentSources` or `contributes.serverSources`. */
      register(id: string, source: ContentSource | ServerSource): void;
    };

    net: {
      /** Needs `permissions.net`. The launcher makes the request and follows at most 5 redirects, each checked again. */
      fetch(url: string, options?: FetchOptions): Promise<FetchResponse>;
    };

    /**
     * Files. Paths start with `$PLUGIN_DATA` (yours, always allowed), `$PLUGIN` (your package, read
     * only) or `$INSTANCE` (a game folder, needs `permissions.fs` and the `instance` option).
     */
    fs: {
      readText(path: string, options?: FsOptions): Promise<string>;
      readBase64(path: string, options?: FsOptions): Promise<string>;
      writeText(path: string, text: string, options?: FsOptions): Promise<null>;
      writeBase64(path: string, data: string, options?: FsOptions): Promise<null>;
      list(path: string, options?: FsOptions): Promise<FileInfo[]>;
      /** `null` when there is no such file. */
      stat(path: string, options?: FsOptions): Promise<FileInfo | null>;
      /** Files of instances go to the system trash. */
      remove(path: string, options?: FsOptions): Promise<null>;
    };

    /** A small key-value store on disk, up to 4 MB. */
    storage: {
      get(key: string, fallback?: unknown): Promise<any>;
      /** Any JSON value. `null` deletes the key. */
      set(key: string, value: unknown): Promise<null>;
      delete(key: string): Promise<null>;
      keys(): Promise<string[]>;
    };

    /** Values of `contributes.settings`. Always current; listen to `settings` to react to changes. */
    settings: {
      get(): Record<string, any>;
      get<T = any>(key: string): T;
    };

    /** Needs `permissions.clipboard`. Reading the clipboard is not possible. */
    clipboard: { writeText(text: string): Promise<null> };

    /** Needs `permissions.notifications`. Your plugin's name is always shown. */
    notify(title: string, options?: string | NotifyOptions): Promise<null>;

    log: ((...values: unknown[]) => void) & Record<"debug" | "info" | "warn" | "error", (...values: unknown[]) => void>;

    /** Text from `contributes.locales`, with `{name}` replaced. Falls back to English, then to the key. */
    t(key: string, args?: Record<string, string | number>): string;
  }

  /** What rejected promises hold. */
  interface PumiceError extends Error {
    name: "PumiceError";
    code:
      | "internal"
      | "invalid_input"
      | "not_found"
      | "conflict"
      | "network"
      | "auth_required"
      | "permission_denied"
      | "unsupported"
      | "io"
      | "corrupt"
      | "external"
      | "cancelled";
    hint?: string;
  }

  // ---- events -------------------------------------------------------------------------------

  interface PumiceEvents {
    /** One of your settings changed. Holds all of them. */
    settings: Record<string, any>;
    /** A background task started, progressed or ended. */
    task: TaskInfo;
    themes: null;
    /** Needs `instances:read`. An empty list means "everything may have changed". */
    instances: { ids: string[] };
    /** Needs `instances:read`. Mods, packs or shaders of an instance changed. */
    content: { instance: string };
    /** Needs `instances:read`. */
    game: GameState;
    /** Needs `instances:read`. The game ended with a crash. */
    crash: GameState;
    /** Needs `game:logs`. */
    gameLog: { session: string; instance: string; lines: LogLine[] };
    /** Needs `game:logs`. One sample per second. */
    gameMetrics: { session: string; instance: string; cpu: number; rss: number; heap_used: number | null; heap_max: number | null };
    /** Needs `worlds:read`. */
    worlds: { instance: string };
    /** Needs `servers:read`. */
    servers: { instance: string | null };
    /** Needs `screenshots:read`. */
    screenshots: null;
    /** Needs `"accounts": "names"`. */
    accounts: null;
    /** Needs `settings:read`. */
    launcherSettings: null;
    /** Needs `hosting`. */
    hosting: { server: string };
  }

  interface GameState {
    session: string;
    instance: string;
    phase: "preparing" | "starting" | "running" | "exited" | "crashed";
    pid: number | null;
    /** Milliseconds since 1970, as every time here. */
    startedAt: number;
    spawnedAt: number | null;
    readyAt: number | null;
    endedAt: number | null;
    exitCode: number | null;
    /** Always `null` for plugins. */
    account: null;
    target: { type: "world"; folder: string } | { type: "server"; address: string } | { type: "realm"; id: string } | null;
    crashReport: string | null;
    killed: boolean;
  }

  interface LogLine {
    t: number;
    level: "trace" | "debug" | "info" | "warn" | "error" | "fatal";
    src?: string;
    msg: string;
  }

  interface TaskInfo {
    id: string;
    kind: string;
    title: { key: string; en: string };
    subject: string | null;
    state: "running" | "done" | "failed" | "cancelled";
    /** 0 to 1, or `null` when unknown. */
    progress: number | null;
    [more: string]: any;
  }

  // ---- requests -----------------------------------------------------------------------------

  interface FetchOptions {
    method?: "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD";
    headers?: Record<string, string>;
    body?: string;
    /** `body` is base64. */
    bodyBase64?: boolean;
    /** Get the answer as base64, for binary files. */
    base64?: boolean;
    /** 100 to 60000. Default 20000. */
    timeoutMs?: number;
  }

  interface FetchResponse {
    status: number;
    ok: boolean;
    /** Address after redirects. */
    url: string;
    headers: Record<string, string>;
    /** Up to 8 MB. */
    body: string;
    text(): string;
    json<T = any>(): T;
  }

  interface FsOptions {
    /** Instance id. Required for paths under `$INSTANCE`. */
    instance?: string;
  }

  interface FileInfo {
    name: string;
    isDir: boolean;
    size: number;
    modified: number | null;
  }

  interface NotifyOptions {
    body?: string;
    /** One of your commands, run when the button of the notification is pressed. */
    command?: string;
    /** Text of the button. */
    label?: string;
  }

  // ---- sources ------------------------------------------------------------------------------

  /** Functions the launcher may ask for. Each gets one object and returns JSON. */
  interface ContentSource {
    search(params: { query: string; kind: string; mcVersion?: string; loader?: string; offset?: number; limit?: number }): Promise<Json> | Json;
    project?(params: { id: string }): Promise<Json> | Json;
    versions?(params: { id: string; mcVersion?: string; loader?: string }): Promise<Json> | Json;
  }

  interface ServerSource {
    search(params: { query: string; offset?: number; limit?: number }): Promise<Json> | Json;
  }

  // ---- panels -------------------------------------------------------------------------------

  interface PanelContext {
    /** Set for panels in an instance tab. */
    instance: string | null;
  }

  interface PanelEvent {
    /** `action` of the element that was used. */
    action: string;
    /** New value of an input, select or switch, or the `value` of a button or list item. */
    value: any;
  }

  /** A list is shown as a column. */
  type PanelTree = PanelNode | PanelNode[] | null;

  interface Panel {
    render(context: PanelContext): PanelTree | Promise<PanelTree>;
    /** `render` runs again afterwards. */
    onEvent?(event: PanelEvent, context: PanelContext): void | Promise<void>;
  }

  type Tone = "normal" | "muted" | "accent" | "ok" | "warn" | "danger";

  type PanelNode =
    | { type: "text"; text: string; tone?: Tone }
    | { type: "heading"; text: string; level?: 1 | 2 | 3 }
    /** No raw HTML and no images. */
    | { type: "markdown"; text: string }
    | {
        type: "button";
        label: string;
        action: string;
        value?: Json;
        style?: "primary" | "normal" | "ghost" | "danger";
        disabled?: boolean;
        /** Question to ask first. */
        confirm?: string;
      }
    | { type: "list"; items: ListItem[]; empty?: string }
    | { type: "table"; columns: string[]; rows: Json[][] }
    | { type: "input"; label: string; action: string; value?: string; placeholder?: string; kind?: "text" | "number" | "multiline" }
    | { type: "select"; label: string; action: string; value: string; options: { value: string; label: string }[] }
    | { type: "switch"; label: string; action: string; value: boolean; description?: string }
    /** `value` from 0 to 1, or `null` when the amount is unknown. */
    | { type: "progress"; value: number | null; label?: string; tone?: Tone }
    /** `$PLUGIN/<file>` or a `data:image/...;base64,` address. */
    | { type: "image"; src: string; alt?: string; width?: number }
    | { type: "chart"; kind?: "bar" | "line" | "area"; labels: string[]; series: { name: string; values: (number | null)[] }[]; unit?: string }
    | { type: "row"; children: PanelNode[]; wrap?: boolean }
    | { type: "column"; children: PanelNode[] }
    | { type: "card"; children: PanelNode[]; title?: string };

  interface ListItem {
    title: string;
    subtitle?: string;
    /** Short text at the end of the row. */
    meta?: string;
    image?: string;
    /** Makes the row clickable. */
    action?: string;
    value?: Json;
  }

  // ---- plugin.json --------------------------------------------------------------------------

  type PluginScope =
    | "basic"
    | "instances:read"
    | "instances:write"
    | "game:launch"
    | "game:logs"
    | "content:read"
    | "content:write"
    | "worlds:read"
    | "worlds:write"
    | "servers:read"
    | "servers:write"
    | "hosting"
    | "screenshots:read"
    | "screenshots:write"
    | "settings:read"
    | "settings:write"
    | "themes";

  interface PluginManifest {
    pumicePlugin: 1;
    /** Reverse domain in lowercase, such as `com.example.goals`. */
    id: string;
    name: string;
    /** Semantic version. */
    version: string;
    apiVersion: "1";
    minLauncher?: string;
    author?: string;
    description?: string;
    license?: string;
    homepage?: string;
    /** PNG, JPEG, WebP or GIF of the package. */
    icon?: string;
    /** Script to run. Leave it out when the plugin only brings data. */
    main?: string;
    /** Minisign public key. Once a signed version is installed, updates must be signed with it. */
    publicKey?: string;
    activation?: ("onStartup" | "onInstance" | "onGame" | "onCrash" | `onCommand:${string}` | `onPanel:${string}` | `onSource:${string}`)[];
    permissions?: {
      api?: PluginScope[];
      /** Such as `https://api.example.com/v1/*`. */
      net?: string[];
      fs?: { path: string; access: "read" | "write" }[];
      accounts?: "none" | "names";
      notifications?: boolean;
      clipboard?: boolean;
    };
    contributes?: {
      commands?: { id: string; title: string; description?: string; icon?: string }[];
      panels?: { id: string; title: string; location: "sidebar" | "home" | "instance-tab" | "settings"; icon?: string }[];
      contentSources?: { id: string; name: string; description?: string; kinds?: string[] }[];
      serverSources?: { id: string; name: string; description?: string }[];
      /** JSON files with crash rules. */
      crashRules?: string[];
      /** Theme files in format v1. */
      themes?: string[];
      /** Language tag to a JSON file with texts. */
      locales?: Record<string, string>;
      settings?: SettingDefinition[];
    };
  }

  type SettingDefinition = { key: string; title: string; description?: string } & (
    | { type: "text"; default: string }
    | { type: "number"; default: number; min?: number; max?: number }
    | { type: "switch"; default: boolean }
    | { type: "select"; default: string; options: { value: string; label: string }[] }
  );
}
