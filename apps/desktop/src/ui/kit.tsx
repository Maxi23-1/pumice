// The component kit. Small, typed wrappers over the classes in styles/kit.css.
import {
  type Accessor,
  children,
  type ComponentProps,
  createEffect,
  createMemo,
  createSignal,
  createUniqueId,
  For,
  type JSX,
  Match,
  onCleanup,
  onMount,
  Show,
  splitProps,
  Switch as SwitchFlow,
} from "solid-js";
import { Portal } from "solid-js/web";
import { ApiError } from "../api/client";
import { hasKey, sayError, t } from "../lib/i18n";
import { type IconName, icons } from "./icon-data";
import { iconSet } from "./icon-set";

export type { IconName };
export type Tone = "primary" | "soft" | "ghost" | "danger" | "neutral";
export type Status = "ok" | "warn" | "danger" | "info" | "accent";

// ---- icon ----------------------------------------------------------------------------------

export function Icon(props: { name: IconName; size?: number | string; class?: string; spin?: boolean; style?: JSX.CSSProperties }) {
  return (
    <svg
      class={`icon ${props.class ?? ""}`}
      classList={{ spinner: props.spin }}
      style={{ ...(props.size ? { "font-size": typeof props.size === "number" ? `${props.size}px` : props.size } : {}), ...props.style }}
      viewBox="0 0 24 24"
      aria-hidden="true"
      data-icon={props.name}
      // The markup is generated at build time from the Lucide package.
      innerHTML={iconSet()?.(props.name) ?? icons[props.name]}
    />
  );
}

export const Spinner = (props: { size?: number }) => <Icon name="loader-circle" spin size={props.size} />;

// ---- buttons -------------------------------------------------------------------------------

export interface ButtonProps extends Omit<ComponentProps<"button">, "ref"> {
  tone?: Tone;
  size?: "s" | "m" | "l";
  icon?: IconName;
  iconEnd?: IconName;
  /** Tooltip, and the accessible name of icon-only buttons. */
  tip?: string;
  busy?: boolean;
  pressed?: boolean;
  ref?: (el: HTMLButtonElement) => void;
}

/**
 * When `onClick` returns a promise the button shows a spinner and ignores further clicks until
 * it settles. Errors go to a toast unless the handler deals with them.
 */
export function Button(props: ButtonProps) {
  const [own, rest] = splitProps(props, ["tone", "size", "icon", "iconEnd", "tip", "busy", "pressed", "children", "onClick", "class", "ref"]);
  const [working, setWorking] = createSignal(false);
  const busy = () => own.busy || working();
  const content = children(() => own.children);
  const iconOnly = () => !content() && content() !== 0;
  const click = async (e: MouseEvent) => {
    if (busy()) return;
    const r = (own.onClick as ((e: MouseEvent) => unknown) | undefined)?.(e);
    if (r instanceof Promise) {
      setWorking(true);
      try {
        await r;
      } catch (err) {
        toastError(err);
      } finally {
        setWorking(false);
      }
    }
  };
  return (
    <button
      type="button"
      {...rest}
      ref={(el) => {
        own.ref?.(el);
        if (own.tip) tooltip(el, () => own.tip);
      }}
      class={`btn ${own.class ?? ""}`}
      data-tone={own.tone ?? "neutral"}
      data-size={own.size ?? "m"}
      data-icon-only={iconOnly() ? "" : undefined}
      aria-label={rest["aria-label"] ?? (iconOnly() ? own.tip : undefined)}
      aria-busy={busy() || undefined}
      aria-pressed={own.pressed}
      onClick={click}
    >
      <Show when={busy()} fallback={<Show when={own.icon}>{(n) => <Icon name={n()} />}</Show>}>
        <Spinner />
      </Show>
      {content()}
      <Show when={own.iconEnd}>{(n) => <Icon name={n()} />}</Show>
    </button>
  );
}

// ---- tooltip -------------------------------------------------------------------------------

/** `ref={(el) => tooltip(el, () => "Text")}` */
export function tooltip(el: HTMLElement, text: () => string | undefined, side: () => "top" | "right" | "left" | "bottom" = () => "top") {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let node: HTMLDivElement | undefined;
  const hide = () => {
    clearTimeout(timer);
    node?.remove();
    node = undefined;
  };
  const show = () => {
    hide();
    timer = setTimeout(() => {
      const content = text();
      if (!content || !el.isConnected) return;
      node = document.createElement("div");
      node.className = "tooltip";
      node.setAttribute("role", "tooltip");
      node.textContent = content;
      document.body.append(node);
      place(node, el, side(), 8);
    }, 350);
  };
  const quick = (e: Event) => (e.type === "focus" && !(el.matches(":focus-visible")) ? undefined : show());
  el.addEventListener("pointerenter", show);
  el.addEventListener("focus", quick);
  for (const ev of ["pointerleave", "pointerdown", "blur"]) el.addEventListener(ev, hide);
  onCleanup(hide);
}

type Side = "top" | "bottom" | "left" | "right";

/** Position a fixed element next to an anchor and keep it on screen. */
export function place(node: HTMLElement, anchor: Element | { x: number; y: number }, side: Side, gap = 6, align: "start" | "center" | "end" = "center") {
  const a = anchor instanceof Element ? anchor.getBoundingClientRect() : new DOMRect(anchor.x, anchor.y, 0, 0);
  const { offsetWidth: w, offsetHeight: h } = node;
  const vw = innerWidth;
  const vh = innerHeight;
  let s = side;
  if (s === "bottom" && a.bottom + gap + h > vh - 8 && a.top - gap - h > 8) s = "top";
  else if (s === "top" && a.top - gap - h < 8) s = "bottom";
  else if (s === "right" && a.right + gap + w > vw - 8) s = "left";
  else if (s === "left" && a.left - gap - w < 8) s = "right";
  const along = (start: number, size: number, own: number) =>
    align === "start" ? start : align === "end" ? start + size - own : start + (size - own) / 2;
  let x: number;
  let y: number;
  if (s === "top" || s === "bottom") {
    x = along(a.left, a.width, w);
    y = s === "top" ? a.top - gap - h : a.bottom + gap;
  } else {
    y = along(a.top, a.height, h);
    x = s === "left" ? a.left - gap - w : a.right + gap;
  }
  node.style.left = `${Math.max(8, Math.min(x, vw - w - 8))}px`;
  node.style.top = `${Math.max(8, Math.min(y, vh - h - 8))}px`;
}

// ---- popover and menu ----------------------------------------------------------------------

export function Popover(props: {
  open: boolean;
  onClose: () => void;
  anchor: Element | { x: number; y: number } | undefined;
  side?: Side;
  align?: "start" | "center" | "end";
  children: JSX.Element;
  class?: string;
  style?: JSX.CSSProperties;
  /** Match at least the anchor's width. */
  matchWidth?: boolean;
  role?: JSX.HTMLAttributes<HTMLDivElement>["role"];
}) {
  return (
    <Show when={props.open && props.anchor}>
      <Portal>
        <PopoverBody {...props} />
      </Portal>
    </Show>
  );
}

function PopoverBody(props: Parameters<typeof Popover>[0]) {
  let el!: HTMLDivElement;
  const back = document.activeElement as HTMLElement | null;
  onMount(() => {
    const update = () => {
      if (props.matchWidth && props.anchor instanceof Element) el.style.minWidth = `${props.anchor.getBoundingClientRect().width}px`;
      place(el, props.anchor!, props.side ?? "bottom", 6, props.align ?? "start");
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    const outside = (e: PointerEvent) => {
      const target = e.target as Node;
      if (el.contains(target)) return;
      if (props.anchor instanceof Element && props.anchor.contains(target)) return;
      // A popover opened from inside this one lives elsewhere in the document.
      if ((target as Element).closest?.(".popover") && !el.contains(target) && nested(el, target as Element)) return;
      props.onClose();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        props.onClose();
      }
    };
    addEventListener("pointerdown", outside, true);
    addEventListener("resize", props.onClose);
    addEventListener("keydown", key, true);
    onCleanup(() => {
      ro.disconnect();
      removeEventListener("pointerdown", outside, true);
      removeEventListener("resize", props.onClose);
      removeEventListener("keydown", key, true);
      if (el.contains(document.activeElement)) back?.focus?.();
    });
  });
  return (
    <div ref={el} class={`popover ${props.class ?? ""}`} style={props.style} role={props.role}>
      {props.children}
    </div>
  );
}

const nested = (own: Element, target: Element) => {
  const all = [...document.querySelectorAll(".popover")];
  return all.indexOf(target.closest(".popover")!) > all.indexOf(own);
};

export type MenuEntry =
  | {
      label: string;
      icon?: IconName;
      tone?: "danger";
      disabled?: boolean;
      checked?: boolean;
      end?: JSX.Element;
      onSelect: () => unknown;
    }
  | { separator: true }
  | { title: string }
  | false
  | undefined;

function MenuList(props: { items: MenuEntry[]; close: () => void }) {
  let el!: HTMLDivElement;
  const focusables = () => [...el.querySelectorAll<HTMLElement>(".menu-item:not([aria-disabled=true])")];
  onMount(() => focusables()[0]?.focus({ preventScroll: true }));
  const key = (e: KeyboardEvent) => {
    const list = focusables();
    const i = list.indexOf(document.activeElement as HTMLElement);
    const go = (n: number) => {
      e.preventDefault();
      list[(n + list.length) % list.length]?.focus();
    };
    if (e.key === "ArrowDown") go(i + 1);
    else if (e.key === "ArrowUp") go(i - 1);
    else if (e.key === "Home") go(0);
    else if (e.key === "End") go(list.length - 1);
    else if (e.key.length === 1) {
      const next = [...list.slice(i + 1), ...list.slice(0, i + 1)].find((n) => n.textContent?.trim().toLowerCase().startsWith(e.key.toLowerCase()));
      next?.focus();
    }
  };
  return (
    <div ref={el} role="menu" onKeyDown={key}>
      <For each={props.items.filter(Boolean) as Exclude<MenuEntry, false | undefined>[]}>
        {(item) => (
          <SwitchFlow>
            <Match when={"separator" in item}>
              <div class="menu-sep" role="separator" />
            </Match>
            <Match when={"title" in item && item}>{(i) => <div class="menu-title">{i().title}</div>}</Match>
            <Match when={"label" in item && item}>
              {(i) => (
                <button
                  type="button"
                  role={i().checked === undefined ? "menuitem" : "menuitemcheckbox"}
                  aria-checked={i().checked}
                  class="menu-item"
                  data-tone={i().tone}
                  aria-disabled={i().disabled}
                  onClick={() => {
                    props.close();
                    const r = i().onSelect();
                    if (r instanceof Promise) r.catch(toastError);
                  }}
                >
                  <Show when={i().icon}>{(n) => <Icon name={n()} />}</Show>
                  <span class="truncate">{i().label}</span>
                  <Show when={i().checked}>
                    <span class="end">
                      <Icon name="check" />
                    </span>
                  </Show>
                  <Show when={i().end}>
                    <span class="end">{i().end}</span>
                  </Show>
                </button>
              )}
            </Match>
          </SwitchFlow>
        )}
      </For>
    </div>
  );
}

/** A button that opens a menu. */
export function MenuButton(props: ButtonProps & { items: () => MenuEntry[]; align?: "start" | "end" }) {
  const [own, rest] = splitProps(props, ["items", "align"]);
  const [open, setOpen] = createSignal(false);
  const [el, setEl] = createSignal<HTMLButtonElement>();
  return (
    <>
      <Button {...rest} ref={setEl} aria-haspopup="menu" aria-expanded={open()} onClick={() => void setOpen(!open())} />
      <Popover open={open()} onClose={() => setOpen(false)} anchor={el()} align={own.align ?? "end"}>
        <MenuList items={own.items()} close={() => setOpen(false)} />
      </Popover>
    </>
  );
}

const [contextMenu, setContextMenu] = createSignal<{ x: number; y: number; items: MenuEntry[] }>();

/** `onContextMenu={(e) => openMenu(e, [...])}`. The entries may come later, from code that is not loaded yet. */
export function openMenu(e: MouseEvent, items: MenuEntry[] | Promise<MenuEntry[]>, at = { x: e.clientX, y: e.clientY }) {
  e.preventDefault();
  e.stopPropagation();
  if (Array.isArray(items)) setContextMenu({ ...at, items });
  else items.then((l) => setContextMenu({ ...at, items: l }), toastError);
}

// ---- fields --------------------------------------------------------------------------------

export function TextField(
  props: {
    value: string;
    onInput?: (v: string) => void;
    /** Fires on blur and Enter. */
    onCommit?: (v: string) => void;
    icon?: IconName;
    clearable?: boolean;
    size?: "s";
    invalid?: boolean;
    end?: JSX.Element;
    fieldClass?: string;
    fieldStyle?: JSX.CSSProperties;
  } & Omit<ComponentProps<"input">, "value" | "onInput" | "size">,
) {
  const [own, rest] = splitProps(props, ["value", "onInput", "onCommit", "icon", "clearable", "size", "invalid", "end", "fieldClass", "fieldStyle"]);
  let committed = "";
  const commit = (v: string) => {
    if (v === committed) return;
    committed = v;
    own.onCommit?.(v);
  };
  createEffect(() => (committed = own.value));
  return (
    <label class={`field ${own.fieldClass ?? ""}`} style={own.fieldStyle} data-size={own.size} data-invalid={own.invalid ? "" : undefined}>
      <Show when={own.icon}>{(n) => <Icon name={n()} />}</Show>
      <input
        type="text"
        spellcheck={false}
        autocomplete="off"
        {...rest}
        value={own.value}
        onInput={(e) => own.onInput?.(e.currentTarget.value)}
        onBlur={(e) => commit(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit(e.currentTarget.value);
          (rest.onKeyDown as ((e: KeyboardEvent) => void) | undefined)?.(e);
        }}
      />
      <Show when={own.clearable && own.value}>
        <button type="button" aria-label={t("common.clear")} onClick={() => own.onInput?.("")}>
          <Icon name="x" size={15} />
        </button>
      </Show>
      {own.end}
    </label>
  );
}

export const SearchField = (props: Parameters<typeof TextField>[0]) => <TextField icon="search" clearable type="search" {...props} />;

export interface Option<T extends string | number = string> {
  value: T;
  label: string;
  icon?: IconName;
  hint?: string;
  group?: string;
}

export function Select<T extends string | number>(props: {
  value: T | undefined;
  options: Option<T>[];
  onChange: (v: T) => void;
  label?: string;
  placeholder?: string;
  icon?: IconName;
  size?: "s";
  disabled?: boolean;
  /** Adds a filter box. On by default for long lists. */
  searchable?: boolean;
  style?: JSX.CSSProperties;
}) {
  const [open, setOpen] = createSignal(false);
  const [el, setEl] = createSignal<HTMLButtonElement>();
  const [filter, setFilter] = createSignal("");
  const [active, setActive] = createSignal(0);
  const current = () => props.options.find((o) => o.value === props.value);
  const searchable = () => props.searchable ?? props.options.length > 12;
  const shown = createMemo(() => {
    const f = filter().trim().toLowerCase();
    return f ? props.options.filter((o) => `${o.label} ${o.hint ?? ""}`.toLowerCase().includes(f)) : props.options;
  });
  const show = () => {
    setFilter("");
    setActive(Math.max(0, props.options.findIndex((o) => o.value === props.value)));
    setOpen(true);
  };
  const pick = (o: Option<T> | undefined) => {
    if (!o) return;
    setOpen(false);
    el()?.focus();
    if (o.value !== props.value) props.onChange(o.value);
  };
  const key = (e: KeyboardEvent) => {
    if (!open()) {
      if (["ArrowDown", "ArrowUp", " ", "Enter"].includes(e.key)) {
        e.preventDefault();
        show();
      }
      return;
    }
    const n = shown().length;
    if (e.key === "ArrowDown") setActive((active() + 1) % n);
    else if (e.key === "ArrowUp") setActive((active() - 1 + n) % n);
    else if (e.key === "Home") setActive(0);
    else if (e.key === "End") setActive(n - 1);
    else if (e.key === "Enter") pick(shown()[active()]);
    else return;
    e.preventDefault();
  };
  return (
    <>
      <button
        ref={setEl}
        type="button"
        class="btn select"
        data-size={props.size}
        disabled={props.disabled}
        style={props.style}
        role="combobox"
        aria-expanded={open()}
        aria-label={props.label}
        onClick={() => (open() ? setOpen(false) : show())}
        onKeyDown={key}
      >
        <Show when={current()?.icon ?? props.icon}>{(n) => <Icon name={n()} />}</Show>
        <span class="truncate grow">{current()?.label ?? props.placeholder ?? ""}</span>
        <Icon name="chevrons-up-down" />
      </button>
      <Popover open={open()} onClose={() => setOpen(false)} anchor={el()} matchWidth role="listbox">
        <Show when={searchable()}>
          <div style={{ padding: "2px 2px 6px" }}>
            <SearchField
              size="s"
              value={filter()}
              placeholder={t("common.filter")}
              onInput={(v) => {
                setFilter(v);
                setActive(0);
              }}
              onKeyDown={key}
              ref={(i: HTMLInputElement) => setTimeout(() => i.focus())}
            />
          </div>
        </Show>
        <For each={shown()} fallback={<div class="menu-title">{t("common.noResults")}</div>}>
          {(o, i) => (
            <>
              <Show when={o.group && o.group !== shown()[i() - 1]?.group}>
                <div class="menu-title">{o.group}</div>
              </Show>
              <button
                type="button"
                class="menu-item"
                role="option"
                tabindex={-1}
                aria-selected={o.value === props.value}
                data-active={i() === active() ? "" : undefined}
                ref={(b) =>
                  createEffect(() => {
                    if (i() === active()) b.scrollIntoView({ block: "nearest" });
                  })
                }
                onPointerMove={() => setActive(i())}
                onClick={() => pick(o)}
              >
                <Show when={o.icon}>{(n) => <Icon name={n()} />}</Show>
                <span class="truncate">{o.label}</span>
                <Show when={o.hint}>
                  <span class="end">{o.hint}</span>
                </Show>
                <Show when={o.value === props.value}>
                  <Icon name="check" style={{ "margin-inline-start": o.hint ? "0" : "auto" }} />
                </Show>
              </button>
            </>
          )}
        </For>
      </Popover>
    </>
  );
}

export function Switch(props: { checked: boolean; onChange: (v: boolean) => unknown; label?: string; disabled?: boolean }) {
  return (
    <button
      type="button"
      role="switch"
      class="switch"
      aria-checked={props.checked}
      aria-label={props.label}
      disabled={props.disabled}
      onClick={(e) => {
        e.stopPropagation();
        const r = props.onChange(!props.checked);
        if (r instanceof Promise) r.catch(toastError);
      }}
    />
  );
}

export function Checkbox(props: { checked: boolean | "mixed"; onChange: (v: boolean, e: MouseEvent) => void; label?: string }) {
  return (
    <button
      type="button"
      role="checkbox"
      class="check"
      aria-checked={props.checked}
      aria-label={props.label}
      onClick={(e) => {
        e.stopPropagation();
        props.onChange(props.checked !== true, e);
      }}
    >
      <Icon name={props.checked === "mixed" ? "minus" : "check"} />
    </button>
  );
}

export function Slider(props: {
  value: number;
  min: number;
  max: number;
  step?: number;
  onInput?: (v: number) => void;
  onCommit?: (v: number) => void;
  label?: string;
}) {
  const [live, setLive] = createSignal(props.value);
  createEffect(() => setLive(props.value));
  return (
    <input
      type="range"
      class="slider"
      min={props.min}
      max={props.max}
      step={props.step ?? 1}
      value={live()}
      aria-label={props.label}
      style={{ "--fill": `${((live() - props.min) / (props.max - props.min || 1)) * 100}%` }}
      onInput={(e) => {
        setLive(e.currentTarget.valueAsNumber);
        props.onInput?.(e.currentTarget.valueAsNumber);
      }}
      onChange={(e) => props.onCommit?.(e.currentTarget.valueAsNumber)}
    />
  );
}

export function Segmented<T extends string>(props: { value: T; options: Option<T>[]; onChange: (v: T) => void; label?: string }) {
  return (
    <div class="segmented" role="radiogroup" aria-label={props.label}>
      <For each={props.options}>
        {(o) => (
          <button type="button" role="radio" aria-checked={o.value === props.value} onClick={() => props.onChange(o.value)}>
            <Show when={o.icon}>{(n) => <Icon name={n()} size={16} />}</Show>
            {o.label}
          </button>
        )}
      </For>
    </div>
  );
}

/** Tabs that do not fit go into a menu at the end, so none is ever cut off. */
export function Tabs<T extends string>(props: { value: T; tabs: (Option<T> & { badge?: JSX.Element })[]; onChange: (v: T) => void; label?: string }) {
  let bar!: HTMLDivElement;
  let more!: HTMLDivElement;
  const [room, setRoom] = createSignal(Infinity);
  // Measured with everything in place, before the browser paints.
  const measure = () => {
    const tabs = [...bar.querySelectorAll<HTMLElement>("[data-tab]")];
    bar.dataset.measure = "";
    const gap = Number.parseFloat(getComputedStyle(bar).columnGap) || 0;
    const width = bar.clientWidth;
    const sizes = tabs.map((x) => x.offsetWidth + gap);
    const end = more.offsetWidth + gap;
    delete bar.dataset.measure;
    if (!width || sizes.reduce((a, b) => a + b, -gap) <= width) return setRoom(Infinity);
    let n = 0;
    for (let used = end; n < sizes.length && used + sizes[n]! <= width; n++) used += sizes[n]!;
    setRoom(Math.max(1, n));
  };
  // Runs again when the window, a language or a number on a tab changes the widths.
  const seen = new ResizeObserver(measure);
  createEffect(() => {
    void props.tabs.length;
    seen.disconnect();
    seen.observe(bar);
    for (const x of bar.querySelectorAll("[data-tab]")) seen.observe(x);
  });
  onCleanup(() => seen.disconnect());
  const hidden = () => props.tabs.slice(room());
  const current = () => hidden().find((x) => x.value === props.value);
  const key = (e: KeyboardEvent) => {
    const d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!d) return;
    const i = props.tabs.findIndex((x) => x.value === props.value);
    const next = props.tabs[(i + d + props.tabs.length) % props.tabs.length]!;
    props.onChange(next.value);
    ((e.currentTarget as HTMLElement).querySelector(`[data-tab="${next.value}"]:not([hidden])`) as HTMLElement | null)?.focus();
  };
  return (
    <div class="tabs" role="tablist" aria-label={props.label} ref={bar} onKeyDown={key}>
      <For each={props.tabs}>
        {(o, i) => (
          <button
            type="button"
            role="tab"
            data-tab={o.value}
            hidden={i() >= room()}
            aria-selected={o.value === props.value}
            tabindex={o.value === props.value ? 0 : -1}
            onClick={() => props.onChange(o.value)}
          >
            <Show when={o.icon}>{(n) => <Icon name={n()} size={17} />}</Show>
            {o.label}
            {o.badge}
          </button>
        )}
      </For>
      <div class="tabs-more" ref={more} hidden={!hidden().length} data-on={current() ? "" : undefined}>
        <MenuButton
          tone="ghost"
          iconEnd="chevron-down"
          items={() => hidden().map((x) => ({ label: x.label, icon: x.icon, checked: x.value === props.value, onSelect: () => props.onChange(x.value) }))}
        >
          {current()?.label ?? t("common.more")}
        </MenuButton>
      </div>
    </div>
  );
}

export function Setting(props: { title: string; hint?: JSX.Element; stack?: boolean; children: JSX.Element }) {
  return (
    <div class="setting" data-stack={props.stack ? "" : undefined}>
      <div class="text">
        <b>{props.title}</b>
        <Show when={props.hint}>
          <span>{props.hint}</span>
        </Show>
      </div>
      <div class="control">{props.children}</div>
    </div>
  );
}

// ---- small pieces --------------------------------------------------------------------------

export const Badge = (props: { tone?: Status; icon?: IconName; children: JSX.Element; tip?: string }) => (
  <span class="badge" data-tone={props.tone} ref={(el) => props.tip && tooltip(el, () => props.tip)}>
    <Show when={props.icon}>{(n) => <Icon name={n()} />}</Show>
    {props.children}
  </span>
);

export const Kbd = (props: { children: JSX.Element }) => <kbd class="kbd">{props.children}</kbd>;

/** `value` from 0 to 1; undefined shows an indeterminate bar. */
export const Progress = (props: { value?: number | null; label?: string }) => (
  <div
    class="progress"
    role="progressbar"
    aria-label={props.label}
    aria-valuenow={props.value == null ? undefined : Math.round(props.value * 100)}
    data-indeterminate={props.value == null ? "" : undefined}
  >
    <i style={props.value == null ? undefined : { transform: `scaleX(${Math.min(1, Math.max(0, props.value))})` }} />
  </div>
);

export function Callout(props: { tone?: Status; icon?: IconName; title?: JSX.Element; children?: JSX.Element; actions?: JSX.Element }) {
  const icon = (): IconName =>
    props.icon ??
    ({ ok: "circle-check", warn: "triangle-alert", danger: "circle-x", info: "info", accent: "sparkles" } as const)[props.tone ?? "info"];
  return (
    <div class="callout" data-tone={props.tone} role={props.tone === "danger" ? "alert" : undefined}>
      <Icon name={icon()} />
      <div class="grow">
        <Show when={props.title}>
          <b>{props.title}</b>
        </Show>
        <div class="soft">{props.children}</div>
      </div>
      <Show when={props.actions}>
        <div class="row gap-s">{props.actions}</div>
      </Show>
    </div>
  );
}

export const Empty = (props: { icon: IconName; title: string; children?: JSX.Element; actions?: JSX.Element }) => (
  <div class="empty">
    <Icon name={props.icon} />
    <h3>{props.title}</h3>
    <Show when={props.children}>
      <p>{props.children}</p>
    </Show>
    <Show when={props.actions}>
      <div class="row wrap">{props.actions}</div>
    </Show>
  </div>
);

export const Skeleton = (props: { h?: string; w?: string; r?: string }) => (
  <div class="skeleton" style={{ height: props.h ?? "1em", width: props.w ?? "100%", "border-radius": props.r }} />
);

/** Explain an API error, translated when its key is known. */
export function errorText(e: unknown): { title: string; hint?: string } {
  if (e instanceof ApiError) {
    const key = e.key && `backend.${e.key}`;
    return { title: key && hasKey(key) ? t(key) : sayError(e.message), hint: e.hint && sayError(e.hint) };
  }
  return { title: e instanceof Error ? e.message : String(e) };
}

export function ErrorNote(props: { error: unknown; retry?: () => unknown }) {
  const e = () => errorText(props.error);
  return (
    <Callout
      tone="danger"
      title={e().title}
      actions={
        <Show when={props.retry}>
          <Button size="s" icon="rotate-cw" onClick={() => props.retry!()}>
            {t("common.retry")}
          </Button>
        </Show>
      }
    >
      {e().hint}
    </Callout>
  );
}

// ---- dialogs -------------------------------------------------------------------------------

export function Dialog(props: {
  open: boolean;
  onClose: () => void;
  title: JSX.Element;
  width?: number;
  children: JSX.Element;
  footer?: JSX.Element;
  /** Marks login, permission and confirmation dialogs, which themes may not restyle. */
  secure?: boolean;
  /** Do not close on Escape or a click outside. */
  sticky?: boolean;
}) {
  return (
    <Show when={props.open}>
      <Portal>
        <DialogBody {...props} />
      </Portal>
    </Show>
  );
}

function DialogBody(props: Parameters<typeof Dialog>[0]) {
  const id = createUniqueId();
  let el!: HTMLDivElement;
  const back = document.activeElement as HTMLElement | null;
  onMount(() => {
    const first = el.querySelector<HTMLElement>("[autofocus], .body :is(input, textarea):not(:disabled), footer .btn[data-tone=primary]:not(:disabled)");
    (first ?? el).focus({ preventScroll: true });
    onCleanup(() => back?.focus?.({ preventScroll: true }));
  });
  const key = (e: KeyboardEvent) => {
    if (e.key === "Escape" && !props.sticky) {
      e.stopPropagation();
      props.onClose();
    }
    if (e.key === "Tab") {
      const list = [...el.querySelectorAll<HTMLElement>("button:not(:disabled), input, textarea, a[href], [tabindex='0']")].filter((n) => n.offsetParent);
      const first = list[0];
      const last = list[list.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last?.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first?.focus();
      }
    }
  };
  return (
    <div class="scrim" onPointerDown={(e) => e.target === e.currentTarget && !props.sticky && props.onClose()} onKeyDown={key}>
      <div
        ref={el}
        class="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby={id}
        tabindex={-1}
        data-secure={props.secure ? "" : undefined}
        style={{ "--w": `${props.width ?? 520}px` }}
      >
        <header>
          <h2 id={id}>{props.title}</h2>
          <Show when={!props.sticky}>
            <Button tone="ghost" size="s" icon="x" tip={t("common.close")} onClick={props.onClose} />
          </Show>
        </header>
        <div class="body">{props.children}</div>
        <Show when={props.footer}>
          <footer>{props.footer}</footer>
        </Show>
      </div>
    </div>
  );
}

interface Confirm {
  title: string;
  body?: JSX.Element;
  confirm: string;
  tone?: Tone;
  icon?: IconName;
  /** A second way to say yes. */
  other?: { label: string; icon?: IconName; run: () => void };
  resolve: (v: boolean) => void;
}
const [confirmState, setConfirmState] = createSignal<Confirm>();

/** `if (await confirm({ title, body, confirm: "Delete", tone: "danger" })) ...` */
export function confirm(o: Omit<Confirm, "resolve">): Promise<boolean> {
  return new Promise((resolve) => setConfirmState({ ...o, resolve }));
}

interface Prompt {
  title: string;
  label?: string;
  value?: string;
  placeholder?: string;
  confirm: string;
  validate?: (v: string) => string | undefined;
  resolve: (v: string | undefined) => void;
}
const [promptState, setPromptState] = createSignal<Prompt>();

/** Ask for one line of text. Resolves to undefined when cancelled. */
export function prompt(o: Omit<Prompt, "resolve">): Promise<string | undefined> {
  return new Promise((resolve) => setPromptState({ ...o, resolve }));
}

function PromptDialog(props: { state: Prompt }) {
  const [v, setV] = createSignal(props.state.value ?? "");
  const problem = () => props.state.validate?.(v());
  const done = (out?: string) => {
    props.state.resolve(out);
    setPromptState();
  };
  return (
    <Dialog
      open
      width={440}
      title={props.state.title}
      onClose={() => done()}
      footer={
        <>
          <Button onClick={() => done()}>{t("common.cancel")}</Button>
          <Button tone="primary" disabled={!v().trim() || !!problem()} onClick={() => done(v().trim())}>
            {props.state.confirm}
          </Button>
        </>
      }
    >
      <form
        class="label"
        onSubmit={(e) => {
          e.preventDefault();
          if (v().trim() && !problem()) done(v().trim());
        }}
      >
        <Show when={props.state.label}>
          <span>{props.state.label}</span>
        </Show>
        <TextField value={v()} onInput={setV} placeholder={props.state.placeholder} invalid={!!v() && !!problem()} autofocus />
        <Show when={v() && problem()}>
          <span class="hint" data-tone="danger">
            {problem()}
          </span>
        </Show>
      </form>
    </Dialog>
  );
}

// ---- toasts --------------------------------------------------------------------------------

interface Toast {
  id: number;
  tone: Status;
  title: string;
  body?: string;
  action?: { label: string; run: () => unknown };
}
const [toasts, setToasts] = createSignal<Toast[]>([]);
let toastId = 0;

export function toast(o: Omit<Toast, "id"> & { ms?: number }) {
  const id = ++toastId;
  setToasts((l) => [...l.slice(-3), { ...o, id }]);
  setTimeout(() => dismiss(id), o.ms ?? (o.action || o.tone === "danger" ? 9000 : 4500));
  return id;
}

const dismiss = (id: number) => setToasts((l) => l.filter((x) => x.id !== id));

export function toastError(e: unknown) {
  if (e instanceof ApiError && e.code === "cancelled") return;
  console.error(e);
  const { title, hint } = errorText(e);
  toast({ tone: "danger", title, body: hint });
}

/** Rendered once by the shell. */
export function Overlays() {
  return (
    <>
      <Popover open={!!contextMenu()} onClose={() => setContextMenu()} anchor={contextMenu()} align="start">
        <MenuList items={contextMenu()!.items} close={() => setContextMenu()} />
      </Popover>
      <Show when={confirmState()} keyed>
        {(c) => {
          const done = (v: boolean) => {
            c.resolve(v);
            setConfirmState();
          };
          return (
            <Dialog
              open
              secure
              width={c.other ? 540 : 440}
              title={c.title}
              onClose={() => done(false)}
              footer={
                <>
                  {/* With two ways to say yes, the cross in the corner is enough for no. */}
                  <Show when={c.other} fallback={<Button onClick={() => done(false)}>{t("common.cancel")}</Button>}>
                    {(o) => (
                      <Button icon={o().icon} onClick={() => (o().run(), done(false))}>
                        {o().label}
                      </Button>
                    )}
                  </Show>
                  <Button tone={c.tone ?? "primary"} icon={c.icon} onClick={() => done(true)}>
                    {c.confirm}
                  </Button>
                </>
              }
            >
              <div class="soft">{c.body}</div>
            </Dialog>
          );
        }}
      </Show>
      <Show when={promptState()} keyed>
        {(p) => <PromptDialog state={p} />}
      </Show>
      <Portal>
        <div class="toasts" aria-live="polite">
          <For each={toasts()}>
            {(x) => (
              <div class="toast" data-tone={x.tone} role="status">
                <Icon name={({ ok: "circle-check", warn: "triangle-alert", danger: "circle-x", info: "info", accent: "sparkles" } as const)[x.tone]} />
                <div class="grow toast-text" data-line={x.body ? undefined : ""}>
                  <b>{x.title}</b>
                  <Show when={x.body}>
                    <div class="soft">{x.body}</div>
                  </Show>
                  <Show when={x.action}>
                    {(a) => (
                      <Button
                        size="s"
                        tone="soft"
                        onClick={async () => {
                          dismiss(x.id);
                          await a().run();
                        }}
                      >
                        {a().label}
                      </Button>
                    )}
                  </Show>
                </div>
                <button type="button" aria-label={t("common.close")} onClick={() => dismiss(x.id)}>
                  <Icon name="x" size={15} class="muted" />
                </button>
              </div>
            )}
          </For>
        </div>
      </Portal>
    </>
  );
}

// ---- virtual list --------------------------------------------------------------------------

/**
 * Renders only what is visible, for lists of any length. Rows have a fixed height; `columns`
 * turns it into a grid. It scrolls with the nearest scrolling ancestor.
 */
export function VirtualList<T>(props: {
  items: readonly T[];
  rowHeight: number;
  columns?: number;
  gap?: number;
  overscan?: number;
  children: (item: T, index: Accessor<number>) => JSX.Element;
}) {
  let el!: HTMLDivElement;
  const [range, setRange] = createSignal<[number, number]>([0, 20], { equals: (a, b) => a[0] === b[0] && a[1] === b[1] });
  const cols = () => Math.max(1, props.columns ?? 1);
  const step = () => props.rowHeight + (props.gap ?? 0);
  const rows = () => Math.ceil(props.items.length / cols());
  onMount(() => {
    let scroller: HTMLElement | null = el.parentElement;
    while (scroller && !/(auto|scroll)/.test(getComputedStyle(scroller).overflowY)) scroller = scroller.parentElement;
    const root = scroller ?? document.documentElement;
    const update = () => {
      const top = root.getBoundingClientRect().top - el.getBoundingClientRect().top;
      const over = props.overscan ?? 4;
      const from = Math.max(0, Math.floor(top / step()) - over);
      const to = Math.ceil((top + root.clientHeight) / step()) + over;
      setRange([from, Math.max(from, to)]);
    };
    update();
    root.addEventListener("scroll", update, { passive: true });
    const ro = new ResizeObserver(update);
    ro.observe(root);
    ro.observe(el);
    createEffect(() => {
      props.items.length;
      cols();
      step();
      queueMicrotask(update);
    });
    onCleanup(() => {
      root.removeEventListener("scroll", update);
      ro.disconnect();
    });
  });
  const visible = createMemo(() => {
    const [from, to] = range();
    const last = Math.min(to, rows());
    return props.items.slice(from * cols(), last * cols());
  });
  return (
    <div ref={el} style={{ position: "relative", height: `${Math.max(0, rows() * step() - (props.gap ?? 0))}px` }}>
      <div
        style={{
          position: "absolute",
          inset: "0 0 auto 0",
          transform: `translateY(${range()[0] * step()}px)`,
          display: "grid",
          gap: `${props.gap ?? 0}px`,
          "grid-template-columns": `repeat(${cols()}, minmax(0, 1fr))`,
          "grid-auto-rows": `${props.rowHeight}px`,
        }}
      >
        <For each={visible()}>{(item, i) => props.children(item, () => range()[0] * cols() + i())}</For>
      </div>
    </div>
  );
}

/** Reactive element width, for choosing a column count. */
export function useWidth(): [(el: HTMLElement) => void, Accessor<number>] {
  const [w, setW] = createSignal(0);
  return [
    (el) => {
      const ro = new ResizeObserver(([e]) => setW(e!.contentRect.width));
      ro.observe(el);
      onCleanup(() => ro.disconnect());
    },
    w,
  ];
}
