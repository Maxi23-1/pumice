// Takes names, addresses and tokens out of log text before it is shared. The same rules as
// `pumice_insight::redact`, which the core applies to crash reports but has no method for.

const GENERIC = new Set(["user", "users", "public", "default", "admin", "administrator", "root", "runner", "minecraft", "player"]);

export function redact(text: string): string {
  const names = new Set<string>();
  const learn = (s: string) => {
    const n = s.trim();
    if (n.length >= 4 && !GENERIC.has(n.toLowerCase())) names.add(n);
  };
  let out = text
    .replace(/([a-z]:[\\/]+(?:users|documents and settings)[\\/]+)([^\\/:*?"<>|\r\n]+)([\\/])/gi, (_, a, n, b) => (learn(n), `${a}<user>${b}`))
    .replace(/(\/(?:home|Users)\/)([^/\s:"']+)/g, (_, a, n) => (learn(n), `${a}<user>`))
    .replace(/(--(?:accessToken|session|uuid|xuid|clientId|username|userProperties|profileProperties)[=\s]+)("[^"]*"|\{[^}]*\}|\S+)/gi, "$1<hidden>")
    .replace(/(session id is |token:)([^\s)]+)/gi, "$1<hidden>")
    .replace(/(bearer\s+)([a-z0-9._~+/=-]{8,})/gi, "$1<hidden>")
    .replace(/("?(?:access_?token|refresh_?token|session_?id|client_?token|id_token|password|authorization|x-?auth-?token)"?\s*[:=]\s*"?)([^\s",}]+)/gi, "$1<hidden>")
    .replace(/eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]*)?/g, "<token>")
    .replace(/(Setting user: |UUID of player )(\S+)/g, (_, a, n) => (learn(n), `${a}<player>`))
    .replace(/\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/gi, "<uuid>")
    .replace(/(Connecting to )([^\s,]+)(, ?[0-9]+)/g, "$1<server>$3")
    .replace(/[A-Za-z0-9._%+-]+@[A-Za-z][A-Za-z0-9-]*(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}\b/g, "<email>")
    .replace(/(?<![0-9A-Za-z._+-])(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)(?![0-9A-Za-z_+-]|\.\d)/g, (ip) => (ip === "127.0.0.1" || ip === "0.0.0.0" ? ip : "<ip>"))
    .replace(/(?<![0-9a-z:.])(?:(?:[0-9a-f]{1,4}:){4,7}[0-9a-f]{1,4}|(?:[0-9a-f]{1,4}:){2,6}(?::[0-9a-f]{1,4}){1,5}|fe80::[0-9a-f:]+)/gi, "<ip>");
  for (const n of [...names].sort((a, b) => b.length - a.length)) {
    out = out.replace(new RegExp(`(?<![\\p{L}0-9_])${n.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}(?![\\p{L}0-9_])`, "giu"), "<user>");
  }
  return out;
}
