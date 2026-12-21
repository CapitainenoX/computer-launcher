// Writes release/latest.json (Tauri updater format) next to the signed installer.
// Usage: node tools/latest-json.mjs [baseUrl]
import { readFileSync, readdirSync, mkdirSync, copyFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const conf = JSON.parse(readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8"));
const version = conf.version;
const base = process.argv[2] || `https://github.com/CapitainenoX/computer-launcher/releases/download/v${version}`;
const dir = join(root, "src-tauri/target/release/bundle/nsis");
const setup = readdirSync(dir).find((f) => f.includes(version) && f.endsWith("-setup.exe"));
if (!setup) throw new Error(`No installer for ${version} in ${dir}`);
const signature = readFileSync(join(dir, setup + ".sig"), "utf8").trim();
const out = join(root, "release");
mkdirSync(out, { recursive: true });
const name = setup.replace(/ /g, ".");
copyFileSync(join(dir, setup), join(out, name));
copyFileSync(join(root, "modpack/modpack.json"), join(out, "modpack.json"));
const latest = {
  version,
  notes: process.env.NOTES || "",
  pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": { signature, url: `${base}/${encodeURIComponent(name)}` } },
};
writeFileSync(join(out, "latest.json"), JSON.stringify(latest, null, 2));
console.log(`release/latest.json for ${version} -> ${name}`);
