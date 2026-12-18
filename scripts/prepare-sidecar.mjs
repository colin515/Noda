#!/usr/bin/env node
/**
 * Stages bundled Windows installer resources inside `apps/desktop/src-tauri/resources/`
 * so `Noda-Setup.exe` ships with:
 *   - compat.json, LICENSE, NOTICE, THIRD_PARTY_LICENSES.md
 *   - installer/bootstrap-runtime.ps1 & installer/register-elevated-task.ps1
 *   - sidecar/sidecar-manifest.json & @noda/openclaw-plugin manifest/sources
 *   - noda-elevated-worker.exe (when compiled on Windows)
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");

const compat = JSON.parse(fs.readFileSync(path.join(ROOT, "compat.json"), "utf8"));
const resRoot = path.join(ROOT, "apps", "desktop", "src-tauri", "resources");
fs.rmSync(resRoot, { recursive: true, force: true });
const installerDir = path.join(resRoot, "installer");
const sidecarDir = path.join(resRoot, "sidecar");
const pluginDir = path.join(sidecarDir, "plugin");

fs.mkdirSync(installerDir, { recursive: true });
fs.mkdirSync(pluginDir, { recursive: true });

// Copy legal & compatibility manifests
for (const file of ["compat.json", "LICENSE", "NOTICE", "THIRD_PARTY_LICENSES.md"]) {
  const src = path.join(ROOT, file);
  if (fs.existsSync(src)) {
    fs.copyFileSync(src, path.join(resRoot, file));
  }
}

// Copy Windows installer scripts
for (const file of ["bootstrap-runtime.ps1", "register-elevated-task.ps1", "disclaimer.txt"]) {
  const src = path.join(ROOT, "installer", "nsis", file);
  if (fs.existsSync(src)) {
    fs.copyFileSync(src, path.join(installerDir, file));
  }
}

// Copy @noda/openclaw-plugin files
const adapterRoot = path.join(ROOT, "packages", "openclaw-adapter");
fs.copyFileSync(
  path.join(adapterRoot, "openclaw.plugin.json"),
  path.join(pluginDir, "openclaw.plugin.json"),
);
fs.copyFileSync(
  path.join(adapterRoot, "package.json"),
  path.join(pluginDir, "package.json"),
);
fs.cpSync(path.join(adapterRoot, "src"), path.join(pluginDir, "src"), {
  recursive: true,
  filter: (src) => !src.endsWith(".test.ts"),
});

// Copy compiled Windows elevated worker binary if present
const elevatedExe = path.join(ROOT, "target", "release", "noda-elevated.exe");
if (fs.existsSync(elevatedExe)) {
  fs.copyFileSync(elevatedExe, path.join(resRoot, "noda-elevated-worker.exe"));
  console.log("✓ Bundled compiled noda-elevated-worker.exe into Tauri resources.");
}

const manifest = {
  nodaVersion: compat.nodaVersion,
  pinnedOpenClawVersion: compat.recommendedOpenClawVersion,
  requiredNodeRange: compat.requiredNodeRange,
  bundledPlugins: ["noda-host-guard"],
  ollamaNativeEndpoint: "http://127.0.0.1:11434",
  stagedAt: new Date().toISOString(),
};

fs.writeFileSync(
  path.join(sidecarDir, "sidecar-manifest.json"),
  JSON.stringify(manifest, null, 2) + "\n",
  "utf8",
);

console.log(
  `✓ Staged Noda Tauri resources pinned to OpenClaw v${compat.recommendedOpenClawVersion} at ${resRoot}`,
);
