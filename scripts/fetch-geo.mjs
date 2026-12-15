// Puts DB-IP's free country database (IP to Country Lite, CC BY 4.0) in packaging/geo/, where the
// app bundles it for the server flags in a download's details. Run before `tauri build`:
//   node scripts/fetch-geo.mjs
// It comes from the npm package @ip-location-db/dbip-country-mmdb, which republishes DB-IP's
// monthly release. Without the file the app still works; it just shows no countries.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const dest = join(root, "packaging", "geo", "dbip-country.mmdb");
const tmp = mkdtempSync(join(tmpdir(), "prism-geo-"));
const npm = process.platform === "win32" ? "npm.cmd" : "npm";
try {
  const tgz = execFileSync(npm, ["pack", "@ip-location-db/dbip-country-mmdb", "--silent", "--pack-destination", tmp], {
    encoding: "utf8",
    shell: process.platform === "win32",
  }).trim().split(/\r?\n/).pop();
  execFileSync("tar", ["-xzf", tgz, "-C", tmp, "package/dbip-country.mmdb"], { cwd: tmp });
  copyFileSync(join(tmp, "package", "dbip-country.mmdb"), dest);
  console.log(`${dest}: ${(statSync(dest).size / 1048576).toFixed(1)} MB (${tgz})`);
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
