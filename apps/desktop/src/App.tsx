import React, { useEffect } from "react";
import { ShieldAlert } from "lucide-react";
import { useNodaStore } from "./stores/nodaStore";
import { nodaBridge } from "./lib/nodaBridge";
import { Sidebar } from "./components/Sidebar";
import { ChatView } from "./components/ChatView";
import { DotsView } from "./components/DotsView";
import { SkillsView } from "./components/SkillsView";
import { AutomationsView } from "./components/AutomationsView";
import { ConnectorsView } from "./components/ConnectorsView";
import { SettingsView } from "./components/SettingsView";
import { FloatingMiniHud } from "./components/FloatingMiniHud";
import { VirtualCursorOverlay } from "./components/VirtualCursorOverlay";
import { EphemeralVaultModal } from "./components/EphemeralVaultModal";
import { OnboardingModal } from "./components/OnboardingModal";

export const App: React.FC = () => {
  const {
    activeSection,
    settings,
    activeRun,
    pauseOrResumeActiveRun,
    restoreLastKnownGood,
    runBenchmark,
    refreshRuntimeStatus,
    pushLiveTrace,
    setPullProgress,
  } = useNodaStore();

  useEffect(() => {
    void refreshRuntimeStatus().then(() => runBenchmark());
    const unsubs: Array<() => void> = [];
    void nodaBridge.subscribeAgentTrace((trace) => pushLiveTrace(trace)).then((u) => unsubs.push(u));
    void nodaBridge
      .subscribePullProgress((prog) => setPullProgress(prog.done ? null : prog))
      .then((u) => unsubs.push(u));
    return () => {
      for (const u of unsubs) u();
    };
  }, [refreshRuntimeStatus, runBenchmark, pushLiveTrace, setPullProgress]);

  // Configurable Pause Hotkey (default Escape -> pauses without aborting)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (settings.pauseHotkey === "Escape" && e.key === "Escape" && activeRun.status !== "idle") {
        e.preventDefault();
        void pauseOrResumeActiveRun();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [settings.pauseHotkey, activeRun.status, pauseOrResumeActiveRun]);

  return (
    <div className="h-screen w-screen flex flex-col overflow-hidden bg-[var(--noda-bg)] text-[var(--noda-text)]">
      {settings.safeModeActive && (
        <div className="px-4 py-2 bg-amber-500/20 border-b border-amber-500/40 flex items-center justify-between text-xs text-amber-200 shrink-0">
          <div className="flex items-center gap-2">
            <ShieldAlert className="w-4 h-4 shrink-0" />
            <span>
              <strong>Safe Mode Active:</strong> Watchdog detected consecutive crashes or corrupted config. Automations &amp; PC actions are paused.
            </span>
          </div>
          <button
            onClick={restoreLastKnownGood}
            className="px-3 py-1 rounded-lg bg-amber-400 text-black font-semibold hover:bg-amber-300 transition"
          >
            Restore Last Known-Good Config
          </button>
        </div>
      )}

      <div className="flex-1 flex min-h-0">
        <Sidebar />
        {activeSection === "chat" && <ChatView />}
        {activeSection === "dots" && <DotsView />}
        {activeSection === "skills" && <SkillsView />}
        {activeSection === "automations" && <AutomationsView />}
        {activeSection === "connectors" && <ConnectorsView />}
        {activeSection === "settings" && <SettingsView />}
      </div>

      <FloatingMiniHud />
      {activeRun.virtualCursorActive && <VirtualCursorOverlay />}
      <EphemeralVaultModal />
      <OnboardingModal />
    </div>
  );
};
export default App;
