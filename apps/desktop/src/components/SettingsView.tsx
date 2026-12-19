import React, { useState } from "react";
import {
  Cpu,
  Download,
  Gauge,
  Keyboard,
  Moon,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Sun,
  Trash2,
} from "lucide-react";
import type { ResourceProfile } from "@noda/shared-types";
import { useNodaStore } from "../stores/nodaStore";
import { nodaBridge } from "../lib/nodaBridge";
import licensesData from "../generated/licenses.json";

const PROFILES: Array<{ id: ResourceProfile; label: string; desc: string }> = [
  {
    id: "heavy_apps_3d",
    label: "Heavy Apps / 3D Mode",
    desc: "Max headroom for Blender, Roblox Studio, games & Chrome (1 lightweight slot, 60s unload).",
  },
  {
    id: "balanced",
    label: "Balanced Mode",
    desc: "Everyday multitasking default (2–3 shared-weight slots, 25% protected VRAM buffer).",
  },
  {
    id: "agent_max_afk",
    label: "Agent-Max / AFK Mode",
    desc: "Maximum parallel sub-agents & GPU/RAM allocation while you are away.",
  },
];

export const SettingsView: React.FC = () => {
  const {
    settings,
    updateSettings,
    setResourceProfile,
    benchmark,
    runBenchmark,
    memoryItems,
    addMemory,
    deleteMemory,
    restoreLastKnownGood,
    triggerSafeModeDemo,
    reopenOnboarding,
  } = useNodaStore();

  const [newFact, setNewFact] = useState("");
  const [backupNotice, setBackupNotice] = useState("");
  const [compatNotice, setCompatNotice] = useState(
    `OpenClaw v${settings.openClawVersion} is verified compatible with Noda v${settings.nodaVersion} via compat.json.`,
  );

  const handleBackup = async () => {
    const res = await nodaBridge.exportLocalBackup();
    setBackupNotice(`Exported ${res.filename} (ephemeral secrets & tokens strictly excluded).`);
  };

  return (
    <div className="flex-1 overflow-y-auto p-6">
      <div className="max-w-4xl mx-auto space-y-6">
        <div className="flex items-center justify-between">
          <div>
            <h1 className="text-xl font-semibold">Settings</h1>
            <p className="text-sm text-[var(--noda-muted)]">
              User data is strictly separated in <code>%APPDATA%\Noda</code> so updates never wipe your chats, Dots, memory, or skills.
            </p>
          </div>
          <button
            onClick={() => updateSettings({ theme: settings.theme === "dark" ? "light" : "dark" })}
            className="px-3 py-2 rounded-xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] text-xs flex items-center gap-2 hover:bg-[var(--noda-surface)]"
          >
            {settings.theme === "dark" ? <Sun className="w-4 h-4" /> : <Moon className="w-4 h-4" />}
            {settings.theme === "dark" ? "Light Mode" : "Dark Mode"}
          </button>
        </div>

        {/* 1. Resource Profiles & Hardware Benchmark */}
        <section className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-4">
          <div className="flex items-center justify-between">
            <div className="font-semibold text-sm flex items-center gap-2">
              <Gauge className="w-4 h-4 text-[#10a37f]" />
              Smart Hardware Resource Profiles & Benchmark
            </div>
            <button
              onClick={() => void runBenchmark()}
              className="px-3 py-1.5 rounded-lg text-xs bg-[var(--noda-surface)] hover:bg-[var(--noda-surface-hover)] flex items-center gap-1.5"
            >
              <Cpu className="w-3.5 h-3.5 text-[#10a37f]" />
              Run Hardware Benchmark
            </button>
          </div>
          <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
            {PROFILES.map((p) => {
              const active = settings.resourceProfile === p.id;
              return (
                <button
                  key={p.id}
                  onClick={() => setResourceProfile(p.id)}
                  className={`p-3.5 rounded-xl border text-left transition space-y-1 ${
                    active
                      ? "border-[#10a37f] bg-[#10a37f]/10"
                      : "border-[var(--noda-border)] bg-[var(--noda-bg)] hover:bg-[var(--noda-surface)]"
                  }`}
                >
                  <div className="text-xs font-semibold">{p.label}</div>
                  <div className="text-[11px] text-[var(--noda-muted)]">{p.desc}</div>
                </button>
              );
            })}
          </div>
          {benchmark && (
            <div className="p-3 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-xs text-[var(--noda-muted)]">
              {benchmark.rationale}
            </div>
          )}
        </section>

        {/* 2. Prompt Pipeline & Hotkey Settings */}
        <section className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-3">
          <div className="font-semibold text-sm flex items-center gap-2">
            <Keyboard className="w-4 h-4 text-[#10a37f]" />
            Prompt Preview & Pause Hotkey
          </div>
          <label className="flex items-center justify-between text-xs py-1">
            <span>Always run prompts immediately without Cost/Speed Preview</span>
            <input
              type="checkbox"
              checked={settings.alwaysRunImmediately}
              onChange={(e) => updateSettings({ alwaysRunImmediately: e.target.checked })}
            />
          </label>
          <div className="flex flex-wrap items-center justify-between gap-2 text-xs py-1">
            <span>Pause Active Run Hotkey (pauses without aborting)</span>
            <select
              value={settings.pauseHotkey}
              onChange={(e) => updateSettings({ pauseHotkey: e.target.value })}
              className="px-2.5 py-1 rounded-lg bg-[var(--noda-bg)] border border-[var(--noda-border)]"
            >
              <option value="Escape">Escape (Default)</option>
              <option value="Ctrl+Shift+Space">Ctrl + Shift + Space</option>
              <option value="Alt+Pause">Alt + Pause</option>
            </select>
          </div>
          <label className="flex items-center justify-between text-xs py-1">
            <span>Auto-suppress bare Escape hotkey while Blender / Roblox Studio / games have focus</span>
            <input
              type="checkbox"
              checked={settings.pauseHotkeyDisableIn3dApps}
              onChange={(e) => updateSettings({ pauseHotkeyDisableIn3dApps: e.target.checked })}
            />
          </label>
        </section>

        {/* 2.5 Agent Mouse Control, Visual Overlay & Notifications */}
        <section className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-3">
          <div className="font-semibold text-sm flex items-center gap-2">
            <ShieldCheck className="w-4 h-4 text-[#10a37f]" />
            Agent Mouse Pointer, Visual Overlay &amp; Notifications
          </div>
          <label className="flex items-center justify-between gap-4 text-xs py-1 cursor-pointer">
            <div>
              <div className="font-medium">Show dedicated Noda virtual mouse pointer</div>
              <div className="text-[11px] text-[var(--noda-muted)]">
                Displays a glowing green cursor with click ripples and live action labels wherever the agent interacts.
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.agentVirtualPointerEnabled}
              onChange={(e) => updateSettings({ agentVirtualPointerEnabled: e.target.checked })}
            />
          </label>
          <label className="flex items-center justify-between gap-4 text-xs py-1 cursor-pointer">
            <div>
              <div className="font-medium">
                Ignore my mouse while Noda is working (until {settings.pauseHotkey})
              </div>
              <div className="text-[11px] text-[var(--noda-muted)]">
                Noda saves &amp; restores your cursor around clicks so your mouse won&apos;t interrupt or fight the agent until you press {settings.pauseHotkey}.
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.ignoreUserMouseWhileWorking}
              onChange={(e) => updateSettings({ ignoreUserMouseWhileWorking: e.target.checked })}
            />
          </label>
          <label className="flex items-center justify-between gap-4 text-xs py-1 cursor-pointer">
            <div>
              <div className="font-medium">Green screen border glow while controlling PC</div>
              <div className="text-[11px] text-[var(--noda-muted)]">
                Lights up your screen edges with a soft emerald shade whenever Noda actively controls apps (amber when paused, blue when asking a question).
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.screenBorderGlowEnabled}
              onChange={(e) => updateSettings({ screenBorderGlowEnabled: e.target.checked })}
            />
          </label>
          <label className="flex items-center justify-between gap-4 text-xs py-1 cursor-pointer">
            <div>
              <div className="font-medium">Show bottom-right Live Mini-HUD while controlling PC</div>
              <div className="text-[11px] text-[var(--noda-muted)]">
                Turn off to keep the bottom-right overlay hidden while Noda works. You can also click the Hide icon on the HUD anytime or restore it from the System Tray.
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.showMiniHudWhileControlling}
              onChange={(e) => updateSettings({ showMiniHudWhileControlling: e.target.checked })}
            />
          </label>
          <label className="flex items-center justify-between gap-4 text-xs py-1 cursor-pointer">
            <div>
              <div className="font-medium">Use separate isolated Chrome debug profile (Advanced)</div>
              <div className="text-[11px] text-[var(--noda-muted)]">
                <strong>OFF by default:</strong> Noda opens your real private Google Chrome with your existing logins, bookmarks, and tabs. Enable only if you want a separate isolated debug profile with raw JS injection.
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.useIsolatedBrowserProfile}
              onChange={(e) => updateSettings({ useIsolatedBrowserProfile: e.target.checked })}
            />
          </label>
          <label className="flex items-center justify-between gap-4 text-xs py-1 cursor-pointer">
            <div>
              <div className="font-medium">Windows notification when a task finishes</div>
              <div className="text-[11px] text-[var(--noda-muted)]">
                Pops up a native desktop notification when Noda finishes a task or needs your input.
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.taskCompleteNotificationEnabled}
              onChange={(e) => updateSettings({ taskCompleteNotificationEnabled: e.target.checked })}
            />
          </label>
          <label className="flex items-center justify-between gap-4 text-xs py-1 cursor-pointer">
            <div>
              <div className="font-medium">Step-by-step isolated context for very long tasks</div>
              <div className="text-[11px] text-[var(--noda-muted)]">
                Splits long prompts into atomic steps and gives each step a fresh, clean context window so local models stay fast and accurate.
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.stepIsolatedLongTasks}
              onChange={(e) => updateSettings({ stepIsolatedLongTasks: e.target.checked })}
            />
          </label>
        </section>

        {/* 3. Hard Security Guard Status */}
        <section className="p-5 rounded-2xl border border-[#10a37f]/35 bg-[#10a37f]/5 space-y-2">
          <div className="font-semibold text-sm flex items-center gap-2 text-[#10a37f]">
            <ShieldCheck className="w-4 h-4" />
            Hard Security Guard (Unbypassable Host Policy — Always Enforced)
          </div>
          <ul className="text-xs text-[var(--noda-muted)] list-disc pl-5 space-y-1">
            <li>Blocks application uninstalls &amp; install-root wipes (<code>msiexec /x</code>, <code>winget uninstall</code>, <code>Program Files</code>).</li>
            <li>Blocks browser password stores &amp; OS credential vaults (Chrome <code>Login Data</code>, Windows Credential Manager).</li>
            <li>Blocks destructive OS/system directory &amp; protected registry deletions (<code>C:\Windows</code>, <code>System32</code>, <code>HKLM\SYSTEM</code>).</li>
            <li>Enforced independently in compiled Rust Host Core, OpenClaw <code>before_tool_call</code> hook, and Elevated Worker.</li>
          </ul>
        </section>

        {/* 4. Compressed Local Memory Viewer/Editor */}
        <section className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-3">
          <div className="flex items-center justify-between">
            <div className="font-semibold text-sm">Compressed Local Memory (MEMORY.md)</div>
            <span className="text-xs text-[var(--noda-muted)]">
              Budget: {settings.memoryTokenBudget} tokens · {memoryItems.length} item(s)
            </span>
          </div>
          <div className="flex gap-2">
            <input
              value={newFact}
              onChange={(e) => setNewFact(e.target.value)}
              placeholder='Add a memory fact (or say "remember this: ..." in chat)'
              className="flex-1 px-3 py-1.5 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-xs outline-none"
            />
            <button
              onClick={() => {
                addMemory(newFact);
                setNewFact("");
              }}
              className="px-3 py-1.5 rounded-xl bg-[#10a37f] text-white text-xs font-medium"
            >
              Remember
            </button>
          </div>
          <div className="space-y-1.5">
            {memoryItems.map((m) => (
              <div
                key={m.id}
                className="flex items-center justify-between gap-2 px-3 py-2 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-xs"
              >
                <span>{m.fact}</span>
                <button
                  onClick={() => deleteMemory(m.id)}
                  className="text-[var(--noda-muted)] hover:text-red-400"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            ))}
          </div>
        </section>

        {/* 5. Dual Auto-Updater, Watchdog Safe Mode & 1-Click Backup */}
        <section className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-3">
          <div className="font-semibold text-sm flex items-center gap-2">
            <RefreshCw className="w-4 h-4 text-[#10a37f]" />
            Dual Auto-Updater, Watchdog Safe Mode &amp; Local Backup
          </div>
          <div className="text-xs text-[var(--noda-muted)]">{compatNotice}</div>
          <div className="flex flex-wrap gap-2">
            <button
              onClick={async () => {
                setCompatNotice("Checking GitHub Releases (colin515/Noda)...");
                try {
                  const info = await nodaBridge.checkNodaGithubRelease(settings.nodaVersion);
                  setCompatNotice(
                    info.update_available
                      ? `New release available: ${info.latest_tag} (current v${info.current_version}). Download: ${info.release_url}`
                      : `Noda v${info.current_version} is up to date (latest: ${info.latest_tag}). %APPDATA%\\Noda is preserved across updates.`,
                  );
                } catch (err) {
                  setCompatNotice(`Release check failed: ${err instanceof Error ? err.message : String(err)}`);
                }
              }}
              className="px-3 py-1.5 rounded-xl bg-[var(--noda-surface)] hover:bg-[var(--noda-surface-hover)] text-xs"
            >
              Check Noda Releases
            </button>
            <button
              onClick={async () => {
                setCompatNotice("Checking OpenClaw compat.json online...");
                try {
                  const res = await nodaBridge.checkOpenClawCompatOnline(
                    settings.openClawVersion,
                    settings.openClawVersion,
                  );
                  setCompatNotice(`compat.json check: ${res.reason}`);
                } catch (err) {
                  setCompatNotice(`compat.json check failed: ${err instanceof Error ? err.message : String(err)}`);
                }
              }}
              className="px-3 py-1.5 rounded-xl bg-[var(--noda-surface)] hover:bg-[var(--noda-surface-hover)] text-xs"
            >
              Check OpenClaw Engine Update (compat.json)
            </button>
            <button
              onClick={() => void handleBackup()}
              className="px-3 py-1.5 rounded-xl bg-[#10a37f] text-white text-xs font-medium flex items-center gap-1.5"
            >
              <Download className="w-3.5 h-3.5" />
              1-Click Local Backup / Export
            </button>
            <button
              onClick={settings.safeModeActive ? restoreLastKnownGood : triggerSafeModeDemo}
              className="px-3 py-1.5 rounded-xl border border-amber-500/40 text-amber-300 text-xs flex items-center gap-1.5"
            >
              <ShieldAlert className="w-3.5 h-3.5" />
              {settings.safeModeActive ? "Restore Last Known-Good Config" : "Test Safe Mode Recovery"}
            </button>
            <button
              onClick={reopenOnboarding}
              className="px-3 py-1.5 rounded-xl border border-[var(--noda-border)] text-xs"
            >
              Open First-Run Setup Wizard
            </button>
          </div>
          {backupNotice && <div className="text-xs text-[#10a37f]">{backupNotice}</div>}
        </section>

        {/* 6. About & Licenses Screen */}
        <section className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-3">
          <div className="font-semibold text-sm">About Noda &amp; Open-Source Licenses</div>
          <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 text-xs">
            <div className="p-2.5 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)]">
              <div className="text-[10px] text-[var(--noda-muted)]">Noda Version</div>
              <div className="font-mono font-semibold">v{settings.nodaVersion} (MIT)</div>
            </div>
            <div className="p-2.5 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)]">
              <div className="text-[10px] text-[var(--noda-muted)]">OpenClaw Engine</div>
              <div className="font-mono font-semibold">v{settings.openClawVersion} (MIT)</div>
            </div>
            <div className="p-2.5 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)]">
              <div className="text-[10px] text-[var(--noda-muted)]">Ollama Runtime</div>
              <div className="font-mono font-semibold">v{settings.ollamaVersion} (MIT)</div>
            </div>
            <div className="p-2.5 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)]">
              <div className="text-[10px] text-[var(--noda-muted)]">License Policy</div>
              <div className="font-semibold text-[#10a37f]">Permissive Only</div>
            </div>
          </div>
          <div className="max-h-48 overflow-y-auto rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] divide-y divide-[var(--noda-border)] text-xs">
            {licensesData.components.map((c) => (
              <div key={c.name} className="px-3 py-2 flex items-center justify-between gap-2">
                <div>
                  <span className="font-medium">{c.name}</span>{" "}
                  <span className="text-[var(--noda-muted)]">— {c.copyright}</span>
                </div>
                <span className="px-2 py-0.5 rounded bg-[var(--noda-surface)] font-mono text-[10px] shrink-0">
                  {c.license}
                </span>
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
};
