import React, { useState } from "react";
import { MessageCircle, Pause, Play, Send, Square, X } from "lucide-react";
import { useNodaStore } from "../stores/nodaStore";
import { BrandMark } from "./BrandMark";

interface FloatingMiniHudProps {
  /** When rendered inside the standalone Tauri `mini-hud` window, always show compact HUD */
  standalone?: boolean;
}

export const FloatingMiniHud: React.FC<FloatingMiniHudProps> = ({ standalone = false }) => {
  const { activeRun, settings, pauseOrResumeActiveRun, abortActiveRun, sendMiniHudSteering } =
    useNodaStore();
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [steerInput, setSteerInput] = useState("");

  if (!standalone && !activeRun.miniHudOpen && activeRun.status === "idle") {
    return null;
  }

  const handleSteer = (e: React.FormEvent) => {
    e.preventDefault();
    if (!steerInput.trim()) return;
    sendMiniHudSteering(steerInput);
    setSteerInput("");
  };

  return (
    <div
      className={
        standalone
          ? "w-full h-full flex flex-col justify-end p-2"
          : "fixed bottom-4 right-4 z-40 w-[320px] flex flex-col gap-2"
      }
    >
      {/* 1-Click Live Mini-Chat Drawer */}
      {drawerOpen && (
        <div className="rounded-2xl border border-[var(--noda-border)] bg-[#171717]/95 backdrop-blur-md shadow-2xl overflow-hidden">
          <div className="px-3 py-2 border-b border-[var(--noda-border)] flex items-center justify-between text-xs font-medium">
            <span>Live Mini-Chat (Steer Agent)</span>
            <button
              onClick={() => setDrawerOpen(false)}
              className="text-[var(--noda-muted)] hover:text-white"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
          <div className="max-h-40 overflow-y-auto p-3 space-y-2 text-xs">
            {activeRun.miniChatMessages.length === 0 ? (
              <div className="text-[var(--noda-muted)]">
                Send a live correction without opening the main window.
              </div>
            ) : (
              activeRun.miniChatMessages.map((m, idx) => (
                <div
                  key={idx}
                  className={`px-2.5 py-1.5 rounded-xl ${
                    m.role === "user"
                      ? "bg-[#2f2f2f] ml-6"
                      : "bg-[#10a37f]/15 text-emerald-100 mr-4"
                  }`}
                >
                  {m.text}
                </div>
              ))
            )}
          </div>
          <form onSubmit={handleSteer} className="p-2 border-t border-[var(--noda-border)] flex gap-1.5">
            <input
              value={steerInput}
              onChange={(e) => setSteerInput(e.target.value)}
              placeholder="Steer or correct Noda live..."
              className="flex-1 px-2.5 py-1.5 rounded-lg bg-[#212121] border border-[var(--noda-border)] text-xs outline-none"
            />
            <button
              type="submit"
              className="p-1.5 rounded-lg bg-[#10a37f] text-white hover:bg-[#0e8f6f]"
              title="Send steering message"
            >
              <Send className="w-3.5 h-3.5" />
            </button>
          </form>
        </div>
      )}

      {/* Compact Bottom-Right Floating Control Bar */}
      <div className="rounded-2xl border border-[var(--noda-border)] bg-[#171717]/95 backdrop-blur-md shadow-2xl px-3 py-2.5 flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <BrandMark size={22} />
          <div className="min-w-0">
            <div className="text-xs font-semibold flex items-center gap-1.5">
              <span
                className={`w-2 h-2 rounded-full ${
                  activeRun.status === "paused"
                    ? "bg-amber-400"
                    : activeRun.status === "running"
                      ? "bg-[#10a37f] animate-pulse"
                      : "bg-zinc-500"
                }`}
              />
              <span className="truncate">
                {activeRun.status === "paused"
                  ? "Paused"
                  : activeRun.status === "running"
                    ? "Noda Active"
                    : "Standby"}
              </span>
            </div>
            <div className="text-[10px] text-[var(--noda-muted)] truncate">
              {activeRun.currentStepLabel || `Press ${settings.pauseHotkey} to pause`}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-1 shrink-0">
          <button
            onClick={() => setDrawerOpen((v) => !v)}
            className={`p-1.5 rounded-lg transition ${
              drawerOpen
                ? "bg-[#10a37f]/25 text-[#10a37f]"
                : "bg-[#2f2f2f] text-[var(--noda-text)] hover:bg-[#3a3a3a]"
            }`}
            title="Open Live Mini-Chat Drawer"
          >
            <MessageCircle className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={() => void pauseOrResumeActiveRun()}
            className="p-1.5 rounded-lg bg-amber-500/20 text-amber-300 hover:bg-amber-500/30 transition"
            title={`Pause / Resume (${settings.pauseHotkey})`}
          >
            {activeRun.status === "paused" ? (
              <Play className="w-3.5 h-3.5" />
            ) : (
              <Pause className="w-3.5 h-3.5" />
            )}
          </button>
          <button
            onClick={() => void abortActiveRun()}
            className="px-2 py-1.5 rounded-lg bg-red-600 hover:bg-red-700 text-white text-[11px] font-semibold flex items-center gap-1 transition"
            title="Abort / Stop Kill-Switch"
          >
            <Square className="w-3 h-3 fill-current" />
            Stop
          </button>
        </div>
      </div>
    </div>
  );
};
