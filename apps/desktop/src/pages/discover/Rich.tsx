// Shows text written by strangers. The source becomes a tree in a document that runs nothing and loads
// nothing; then a new tree is built from the few elements and attributes named here. Whatever is not
// on the lists never reaches the page: no scripts, frames, forms, styles, classes or event handlers.
import { createEffect } from "solid-js";
import { remoteImage } from "../../api/client";
import { openExternal } from "../../lib/files";
import { t } from "../../lib/i18n";
import { navigate } from "../../lib/router";
import { markdown } from "./md";

const KEEP = new Set(
  "a b blockquote br center code dd del details div dl dt em figcaption figure h1 h2 h3 h4 h5 h6 hr i img ins kbd li mark ol p pre s small span strong sub summary sup table tbody td tfoot th thead tr u ul".split(" "),
);
/** Left out together with what is inside them. */
const DROP = new Set("script style template noscript object embed applet form input button select textarea svg math audio canvas head title link meta base".split(" "));
const MAX_NODES = 12000;

/** Sites whose pictures the core agrees to fetch: see `image_hosts` of each source. */
const PICTURES = /^https:\/\/(cdn(-raw)?\.modrinth\.com|(media|mediafilez|edge|mediafiles)\.forgecdn\.net|hangarcdn\.papermc\.io|hangar\.papermc\.io|(avatars\d?|raw)\.githubusercontent\.com|hielkemaps\.com|horizon-rust\.github\.io)\//i;
/** Little status labels. They are drawings the core refuses on purpose, and they say nothing useful here. */
const BADGE = /(shields\.io|badgen\.net|badge|\.svg(\?|$))/i;

const PROJECT = /^https?:\/\/(?:www\.)?modrinth\.com\/(?:mod|plugin|datapack|shader|resourcepack|modpack|project)\/([\w!@$()`.+,"\-']{3,64})\/?(?:[?#].*)?$/;

function host(url: string) {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return "";
  }
}

function linkTo(el: HTMLElement, url: string) {
  const own = PROJECT.exec(url);
  el.setAttribute("role", "link");
  el.tabIndex = 0;
  el.title = url;
  const go = (e: Event) => {
    e.preventDefault();
    e.stopPropagation();
    if (own) navigate(`/project/modrinth/${encodeURIComponent(own[1]!)}`);
    else void openExternal(url);
  };
  el.addEventListener("click", go);
  el.addEventListener("keydown", (e) => e.key === "Enter" && go(e));
}

function outside(label: string, url: string, inLink: boolean) {
  const el = document.createElement(inLink ? "span" : "a");
  el.className = "disc-outside";
  el.textContent = label;
  if (!inLink) linkTo(el, url);
  return el;
}

export function sanitise(html: string): DocumentFragment {
  const doc = new DOMParser().parseFromString(html, "text/html");
  const out = document.createDocumentFragment();
  let count = 0;

  const walk = (from: Node, to: Node, inLink: boolean) => {
    for (const n of from.childNodes) {
      if (++count > MAX_NODES) return;
      if (n.nodeType === Node.TEXT_NODE) {
        to.appendChild(document.createTextNode(n.nodeValue ?? ""));
        continue;
      }
      if (n.nodeType !== Node.ELEMENT_NODE) continue;
      const e = n as Element;
      const tag = e.localName;
      if (DROP.has(tag)) continue;
      if (tag === "iframe" || tag === "video") {
        const src = e.getAttribute("src") ?? e.querySelector("source")?.getAttribute("src") ?? "";
        const yt = /(?:youtube(?:-nocookie)?\.com\/embed\/|youtu\.be\/)([\w-]{6,20})/.exec(src);
        const url = yt ? `https://www.youtube.com/watch?v=${yt[1]}` : src;
        if (/^https:\/\//.test(url)) to.appendChild(outside(t("discover.watchOn", { site: yt ? "YouTube" : host(url) }), url, inLink));
        continue;
      }
      if (tag === "img") {
        const src = (e.getAttribute("src") ?? "").trim();
        const alt = (e.getAttribute("alt") ?? "").trim();
        if (!/^https:\/\//i.test(src) || BADGE.test(src)) {
          if (inLink && alt) to.appendChild(document.createTextNode(alt));
          continue;
        }
        if (!PICTURES.test(src)) {
          to.appendChild(outside(alt && alt.length < 60 ? t("discover.pictureNamed", { name: alt, site: host(src) }) : t("discover.pictureOn", { site: host(src) }), src, inLink));
          continue;
        }
        const img = document.createElement("img");
        img.loading = "lazy";
        img.decoding = "async";
        img.alt = alt;
        const w = Number.parseInt(e.getAttribute("width") ?? "", 10);
        if (w > 0 && w < 2000 && !(e.getAttribute("width") ?? "").includes("%")) img.style.width = `${w}px`;
        img.onerror = () => img.replaceWith(outside(t("discover.pictureOn", { site: host(src) }), src, inLink));
        img.src = remoteImage(src, 960)!;
        to.appendChild(img);
        continue;
      }
      if (!KEEP.has(tag)) {
        // Unknown wrappers go, their text stays.
        walk(e, to, inLink);
        continue;
      }
      const el = document.createElement(tag === "center" ? "div" : tag);
      const align = tag === "center" ? "center" : (e.getAttribute("align") ?? /text-align:\s*(\w+)/.exec(e.getAttribute("style") ?? "")?.[1] ?? "").toLowerCase();
      if (align === "center" || align === "right") el.style.textAlign = align;
      if (tag === "ol") {
        const start = Number.parseInt(e.getAttribute("start") ?? "", 10);
        if (start > 1) (el as HTMLOListElement).start = start;
      }
      if (tag === "details" && e.hasAttribute("open")) (el as HTMLDetailsElement).open = true;
      let link = inLink;
      if (tag === "a") {
        const href = (e.getAttribute("href") ?? "").trim().replace(/^http:/i, "https:");
        if (/^https:\/\//i.test(href)) {
          linkTo(el, href);
          link = true;
        }
      }
      walk(e, el, link);
      // Empty paragraphs used as spacers would leave holes.
      if (/^(p|div|h\d|a|span|center)$/.test(tag) && !el.querySelector("img, hr, .disc-outside") && !(el.textContent ?? "").replace(/\u00a0/g, " ").trim()) continue;
      to.appendChild(el);
    }
  };
  walk(doc.body, out, false);
  return out;
}

export function Rich(props: { text: string; format?: unknown }) {
  let el!: HTMLDivElement;
  createEffect(() => {
    const html = props.format === "html" ? props.text : markdown(props.text);
    el.replaceChildren(sanitise(html));
  });
  return <div ref={el} class="prose disc-prose" />;
}
