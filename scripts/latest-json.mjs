// Builds the updater manifest from the signed artifacts of a release.
import { readdirSync, readFileSync } from "node:fs";

const [dir, tag] = process.argv.slice(2);
const files = readdirSync(dir);
const base = `https://github.com/${process.env.GITHUB_REPOSITORY ?? "Maxi23-1/pumice"}/releases/download/${tag}/`;
const rules = {
  "windows-x86_64": /_x64-setup\.exe$/,
  "windows-aarch64": /_arm64-setup\.exe$/,
  "windows-x86_64-portable": /_x64_portable\.zip$/,
  "windows-aarch64-portable": /_arm64_portable\.zip$/,
  "darwin-aarch64": /aarch64-apple-darwin\.app\.tar\.gz$/,
  "darwin-x86_64": /x86_64-apple-darwin\.app\.tar\.gz$/,
  "linux-x86_64": /_amd64\.AppImage$/,
  "linux-aarch64": /_aarch64\.AppImage$/,
};
const platforms = {};
for (const [name, rule] of Object.entries(rules)) {
  const file = files.find((f) => rule.test(f));
  if (!file || !files.includes(`${file}.sig`)) {
    console.error(`no signed artifact for ${name}`);
    continue;
  }
  platforms[name] = { url: base + encodeURIComponent(file), signature: readFileSync(`${dir}/${file}.sig`, "utf8").trim() };
}
console.log(JSON.stringify({ version: tag.replace(/^v/, ""), notes: `https://github.com/Maxi23-1/pumice/releases/tag/${tag}`, pub_date: new Date().toISOString(), platforms }, null, 2));
