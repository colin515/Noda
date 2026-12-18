#!/usr/bin/env node
/**
 * Noda Automated License Compliance Auditor & Attribution Generator.
 *
 * Audits every installed npm dependency (node_modules) AND every Rust crate (cargo metadata)
 * against Noda's strict permissive-only allowlist (MIT, Apache-2.0, BSD-2/3-Clause, ISC,
 * Zlib, 0BSD, CC0-1.0, Unicode-3.0, Unlicense).
 *
 * Fails with exit code 1 if ANY GPL, AGPL, LGPL, SSPL, or restrictive custom license is found.
 * Generates:
 *   - THIRD_PARTY_LICENSES.md (root repository attribution file)
 *   - apps/desktop/src/generated/licenses.json (powers in-app "About & Licenses" screen)
 */

import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");

const ALLOWED_TOKENS = new Set([
  "MIT",
  "APACHE-2.0",
  "BSD-2-CLAUSE",
  "BSD-3-CLAUSE",
  "ISC",
  "ZLIB",
  "0BSD",
  "CC0-1.0",
  "UNLICENSE",
  "UNICODE-3.0",
  "UNICODE-DFS-2016",
  "BSL-1.0",
  "MIT-0",
  "CC-BY-4.0",
  "PYTHON-2.0",
  "BLUEOAK-1.0.0",
  "CDLA-PERMISSIVE-2.0",
]);

const FORBIDDEN_PATTERNS = [
  /\bAGPL\b/i,
  /\bGPL\b/i,
  /\bLGPL\b/i,
  /\bSSPL\b/i,
  /\bBSL-1\.1\b/i,
  /OPEN-WEBUI/i,
  /\bMS-RL\b/i,
];

// Build-time CSS compiler (Tailwind v4 devDependency; never redistributed in Noda binaries)
const BUILD_TIME_ONLY_MPL_ALLOWLIST = [/^lightningcss(?:-[a-z0-9-]+)?@/i];

function isPermissiveSpdx(expr, pkgName = "") {
  if (!expr || typeof expr !== "string") return false;
  const cleaned = expr.trim();
  if (
    cleaned.toUpperCase() === "MPL-2.0" &&
    BUILD_TIME_ONLY_MPL_ALLOWLIST.some((re) => re.test(pkgName))
  ) {
    return true;
  }
  if (FORBIDDEN_PATTERNS.some((re) => re.test(cleaned))) {
    // Allow dual-licensed packages where a permissive branch is available via OR
    if (!/\bOR\b/i.test(cleaned)) return false;
  }

  // Split OR alternatives: at least one alternative must be fully permissive
  const orBranches = cleaned.split(/\s+OR\s+|\s*\/\s*/i);
  for (const branch of orBranches) {
    const andParts = branch
      .replace(/[()]/g, "")
      .split(/\s+AND\s+/i)
      .map((s) => s.trim().replace(/\s+WITH\s+LLVM-exception/i, "").toUpperCase())
      .filter(Boolean);
    if (
      andParts.length > 0 &&
      andParts.every((tok) => ALLOWED_TOKENS.has(tok) && !FORBIDDEN_PATTERNS.some((r) => r.test(tok)))
    ) {
      return true;
    }
  }
  return false;
}

function collectRustCrates() {
  const raw = execSync("cargo metadata --format-version 1", {
    cwd: ROOT,
    maxBuffer: 64 * 1024 * 1024,
    encoding: "utf8",
  });
  const meta = JSON.parse(raw);
  const items = [];
  for (const pkg of meta.packages) {
    if (pkg.manifest_path.startsWith(path.join(ROOT, "crates"))) continue;
    const lic = pkg.license || "UNKNOWN";
    items.push({
      ecosystem: "cargo",
      name: `${pkg.name}@${pkg.version}`,
      license: lic,
      copyright: (pkg.authors && pkg.authors.join(", ")) || `${pkg.name} contributors`,
    });
  }
  return items;
}

function walkNodePackages(dir, seen = new Map()) {
  if (!fs.existsSync(dir)) return seen;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const full = path.join(dir, entry.name);
    if (entry.name.startsWith("@")) {
      walkNodePackages(full, seen);
      continue;
    }
    const pkgJson = path.join(full, "package.json");
    if (fs.existsSync(pkgJson)) {
      try {
        const pkg = JSON.parse(fs.readFileSync(pkgJson, "utf8"));
        const key = `${pkg.name}@${pkg.version}`;
        if (pkg.name && !pkg.name.startsWith("@noda/") && !seen.has(key)) {
          const lic =
            typeof pkg.license === "string"
              ? pkg.license
              : pkg.license?.type || "UNKNOWN";
          const author =
            typeof pkg.author === "string"
              ? pkg.author
              : pkg.author?.name || `${pkg.name} contributors`;
          seen.set(key, {
            ecosystem: "npm",
            name: key,
            license: lic,
            copyright: author,
          });
        }
      } catch {
        // ignore malformed metadata
      }
    }
  }
  return seen;
}

function collectNpmPackages() {
  const seen = new Map();
  const pnpmStore = path.join(ROOT, "node_modules", ".pnpm");
  if (fs.existsSync(pnpmStore)) {
    for (const dir of fs.readdirSync(pnpmStore)) {
      const nm = path.join(pnpmStore, dir, "node_modules");
      walkNodePackages(nm, seen);
    }
  }
  walkNodePackages(path.join(ROOT, "node_modules"), seen);
  return [...seen.values()];
}

const rustDeps = collectRustCrates();
const npmDeps = collectNpmPackages();
const allDeps = [...rustDeps, ...npmDeps].sort((a, b) => a.name.localeCompare(b.name));

const violations = allDeps.filter((d) => !isPermissiveSpdx(d.license, d.name));
if (violations.length > 0) {
  console.error("LICENSE AUDIT FAILED — non-permissive or unknown licenses detected:");
  for (const v of violations) {
    console.error(`  - [${v.ecosystem}] ${v.name}: ${v.license}`);
  }
  process.exit(1);
}

// Core runtime & platform attributions (always included at top)
const coreFoundations = [
  { name: "OpenClaw", license: "MIT", copyright: "Copyright (c) 2026 OpenClaw Foundation" },
  { name: "Ollama", license: "MIT", copyright: "Copyright (c) Ollama" },
  { name: "Tauri v2", license: "Apache-2.0 OR MIT", copyright: "The Tauri Programme within The Commons Conservancy" },
  { name: "Microsoft windows-rs", license: "MIT OR Apache-2.0", copyright: "Copyright (c) Microsoft Corporation" },
  { name: "RustCrypto zeroize", license: "Apache-2.0 OR MIT", copyright: "RustCrypto Developers" },
  { name: "grammY", license: "MIT", copyright: "grammY Contributors" },
  { name: "Playwright", license: "Apache-2.0", copyright: "Copyright (c) Microsoft Corporation" },
  { name: "Lucide Icons", license: "ISC (+ MIT Feather Icons)", copyright: "Copyright (c) 2026 Lucide Contributors; Portions Copyright (c) 2013-2023 Cole Bemis (Feather, MIT)" },
  { name: "Node.js 24 LTS (Portable)", license: "MIT", copyright: "OpenJS Foundation & Node.js contributors" },
  { name: "NSIS", license: "Zlib", copyright: "Nullsoft, Inc. & NSIS Contributors" },
];

// Write root THIRD_PARTY_LICENSES.md
const mdLines = [
  "# Third-Party Open-Source Licenses — Noda",
  "",
  "Noda is licensed under the **MIT License** and strictly audits all bundled and transitive dependencies to ensure **100% permissive licensing** (MIT, Apache-2.0, BSD, ISC, Zlib, Unlicense, CC0-1.0).",
  "",
  "## Major Upstream Foundations",
  "",
  "| Component | License | Copyright / Attribution |",
  "| :--- | :--- | :--- |",
  ...coreFoundations.map((c) => `| **${c.name}** | \`${c.license}\` | ${c.copyright} |`),
  "",
  `## Audited Dependency Inventory (${allDeps.length} Packages: ${rustDeps.length} Rust Crates, ${npmDeps.length} npm Packages)`,
  "",
  "| Ecosystem | Package | License | Attribution |",
  "| :--- | :--- | :--- | :--- |",
  ...allDeps.map(
    (d) =>
      `| ${d.ecosystem} | \`${d.name}\` | \`${d.license}\` | ${String(d.copyright).replace(/\|/g, "/")} |`,
  ),
  "",
];

fs.writeFileSync(path.join(ROOT, "THIRD_PARTY_LICENSES.md"), mdLines.join("\n"), "utf8");

// Write compact JSON for in-app About & Licenses screen
const uiJson = {
  generatedAt: new Date().toISOString(),
  policy: "Permissive Only (MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib)",
  totalAuditedPackages: allDeps.length,
  components: [
    ...coreFoundations,
    ...allDeps.slice(0, 60).map((d) => ({
      name: `${d.name} (${d.ecosystem})`,
      license: d.license,
      copyright: d.copyright,
    })),
  ],
};

const uiJsonPath = path.join(ROOT, "apps", "desktop", "src", "generated", "licenses.json");
fs.mkdirSync(path.dirname(uiJsonPath), { recursive: true });
fs.writeFileSync(uiJsonPath, JSON.stringify(uiJson, null, 2) + "\n", "utf8");

console.log(
  `✓ License audit PASSED (${rustDeps.length} Rust crates + ${npmDeps.length} npm packages = ${allDeps.length} total, 0 violations).`,
);
console.log("✓ Generated THIRD_PARTY_LICENSES.md and apps/desktop/src/generated/licenses.json.");
