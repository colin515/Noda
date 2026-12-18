import React, { useEffect } from "react";
import { CheckCircle2, ShieldAlert, X } from "lucide-react";
import { useNodaStore } from "./stores/nodaStore";
import { isTauriRuntime, nodaBridge } from "./lib/nodaBridge";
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
    hydratePersistedSettings,
    refreshRuntimeStatus,
    pushLiveTrace,
    setPlanSteps,
    setPendingQuestion,
    setCursorState,
    setPausedFromHost,
    dismissCompletionToast,
    setPullProgress,
  } = useNodaStore();

  useEffect(() => {
    void hydratePersistedSettings().then(() =>
      refreshRuntimeStatus().then(() => runBenchmark()),
    );
    const unsubs: Array<() => void> = [];
    void nodaBridge.subscribeAgentTrace((trace) => pushLiveTrace(trace)).then((u) => unsubs.push(u));
    void nodaBridge.subscribePlanUpdate((steps) => setPlanSteps(steps)).then((u) => unsubs.push(u));
    void nodaBridge.subscribeAskUser((req) => setPendingQuestion(req)).then((u) => unsubs.push(u));
    void nodaBridge.subscribeAskUserResolved(() => setPendingQuestion(null)).then((u) => unsubs.push(u));
    void nodaBridge.subscribeCursorUpdate((c) => setCursorState(c)).then((u) => unsubs.push(u));
    void nodaBridge.subscribePauseToggled((paused) => setPausedFromHost(paused)).then((u) => unsubs.push(u));
    void nodaBridge
      .subscribePullProgress((prog) => setPullProgress(prog.done ? null : prog))
      .then((u) => unsubs.push(u));
    return () => {
      for (const u of unsubs) u();
    };
  }, [
    hydratePersistedSettings,
    refreshRuntimeStatus,
    runBenchmark,
    pushLiveTrace,
    setPlanSteps,
    setPendingQuestion,
    setCursorState,
    setPausedFromHost,
    setPullProgress,
  ]);

  // Auto-dismiss completion toast banner after 6s
  useEffect(() => {
    if (!activeRun.completionToast) return;
    const t = setTimeout(() => dismissCompletionToast(), 6000);
    return () => clearTimeout(t);
  }, [activeRun.completionToast, dismissCompletionToast]);

  // In-window Pause Hotkey fallback (for non-Tauri preview; real Windows app uses global_shortcut)
  useEffect(() => {
    if (isTauriRuntime()) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (settings.pauseHotkey === "Escape" && e.key === "Escape" && activeRun.status !== "idle") {
        e.preventDefault();
        void pauseOrResumeActiveRun();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [settings.pauseHotkey, activeRun.status, pauseOrResumeActiveRun]);

  const inTauri = isTauriRuntime();

  return (
    <div className="h-screen w-screen flex flex-col overflow-hidden bg-[var(--noda-bg)] text-[var(--noda-text)] relative">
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

      {activeRun.completionToast && (
        <div className="px-4 py-2 bg-emerald-500/15 border-b border-emerald-400/35 flex items-center justify-between text-xs text-emerald-100 shrink-0">
          <div className="flex items-center gap-2">
            <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
            <span>{activeRun.completionToast}</span>
          </div>
          <button
            onClick={dismissCompletionToast}
            className="text-emerald-200 hover:text-white"
            title="Dismiss"
          >
            <X className="w-3.5 h-3.5" />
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

      {/* Inside real Tauri Windows app, standalone always-on-top overlay windows handle Mini-HUD & Cursor */}
      {!inTauri && <FloatingMiniHud />}
      {!inTauri && activeRun.virtualCursorActive && (
        <VirtualCursorOverlay state={activeRun.cursorState} />
      )}
      <EphemeralVaultModal />
      <OnboardingModal />
    </div>
  );
};
export default App;
