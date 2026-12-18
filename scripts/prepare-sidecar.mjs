#!/usr/bin/env node
/**
 * Stages the private OpenClaw sidecar bundle (pinned to compat.json's recommendedOpenClawVersion)
 * and Noda's @noda/openclaw-plugin for Windows 1-click installer packaging.
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");

const compat = JSON.parse(fs.readFileSync(path.join(ROOT, "compat.json"), "utf8"));
const stageDir = path.join(ROOT, "staging", "sidecar");
fs.mkdirSync(stageDir, { recursive: true });

const manifest = {
  nodaVersion: compat.nodaVersion,
  pinnedOpenClawVersion: compat.recommendedOpenClawVersion,
  requiredNodeRange: compat.requiredNodeRange,
  bundledPlugins: ["noda-host-guard"],
  ollamaNativeEndpoint: "http://127.0.0.1:11434",
  stagedAt: new Date().toISOString(),
};

fs.writeFileSync(
  path.join(stageDir, "sidecar-manifest.json"),
  JSON.stringify(manifest, null, 2) + "\n",
  "utf8",
);

console.log(
  `✓ Staged Noda sidecar manifest pinned to OpenClaw v${compat.recommendedOpenClawVersion} at ${stageDir}`,
);
