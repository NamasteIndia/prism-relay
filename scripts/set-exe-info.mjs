// Tauri's beforeBundleCommand (runs from app/): Windows shows the exe's FileDescription in
// Task Manager, firewall and antivirus prompts. tauri-build fills it with productName
// ("Prism", kept so installed copies update in place), so rename it here before bundling
// and signing.
import { existsSync } from "node:fs";
import { createRequire } from "node:module";
import { resolve } from "node:path";

if (process.platform !== "win32") process.exit(0);

// rcedit is a devDependency of app/, the folder Tauri runs this from.
const rcedit = createRequire(resolve(process.cwd(), "package.json"))("rcedit");
const triple = process.env.TAURI_ENV_TARGET_TRIPLE;
const root = resolve(process.cwd(), "..", "target");
const candidates = [
  triple && resolve(root, triple, "release", "prism-relay.exe"),
  resolve(root, "release", "prism-relay.exe"),
].filter(Boolean);
const exes = candidates.filter((p) => existsSync(p));
if (exes.length === 0) {
  console.warn(`set-exe-info: prism-relay.exe not found (looked in ${candidates.join(", ")})`);
  process.exit(0);
}
for (const exe of exes) {
  await rcedit(exe, { "version-string": { FileDescription: "Prism Relay", ProductName: "Prism Relay" } });
  console.log(`set-exe-info: ${exe} is now described as Prism Relay`);
}
