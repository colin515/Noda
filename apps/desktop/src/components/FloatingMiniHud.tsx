import React, { useEffect, useState } from "react";
import type { HudStateSnapshot } from "@noda/shared-types";
import {
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  ExternalLink,
  EyeOff,
  HelpCircle,
  Loader2,
  Pause,
  Play,
  Send,
  Square,
} from "lucide-react";
import { useNodaStore } from "../stores/nodaStore";
import { nodaBridge } from "../lib/nodaBridge";
import { BrandMark } from "./BrandMark";

interface FloatingMiniHudProps {
  /** When rendered inside the standalone always-on-top Tauri `mini-hud` window */
  standalone?: boolean;
}

const EMPTY_HUD: HudStateSnapshot = {
  status: "idle",
  goal: "",
  current_step_label: "",
  current_step_index: 0,
  total_steps: 0,
  plan_steps: [],
  recent_actions: [],
  mini_chat: [],
  pending_question: null,
  completion_summary: null,
  ignore_user_mouse: true,
  pause_hotkey: "Escape",
};

export const FloatingMiniHud: React.FC<FloatingMiniHudProps> = ({ standalone = false }) => {
  const store = useNodaStore();
  const [hostHud, setHostHud] = useState<HudStateSnapshot>(EMPTY_HUD);
  const [steerInput, setSteerInput] = useState("");
  const [answerInput, setAnswerInput] = useState("");
  const [stepsExpanded, setStepsExpanded] = useState(false);

  useEffect(() => {
    if (!standalone) return;
    let unsub: (() => void) | undefined;
    void nodaBridge.getHudState().then((s) => setHostHud(s));
    void nodaBridge
      .subscribeHudState((s) => setHostHud(s))
      .then((fn) => {
        unsub = fn;
      });
    return () => {
      unsub?.();
    };
  }, [standalone]);

  const hud: HudStateSnapshot = standalone
    ? hostHud
    : {
        status: store.activeRun.status,
        goal: store.activeRun.currentGoal,
        current_step_label: store.activeRun.currentStepLabel,
        current_step_index:
          store.activeRun.planSteps.find((s) => s.status === "in_progress")?.index ??
          store.activeRun.planSteps.filter((s) => s.status === "done").length,
        total_steps: store.activeRun.planSteps.length,
        plan_steps: store.activeRun.planSteps,
        recent_actions: store.activeRun.liveTraces.slice(-4).map((t) => ({
          tool: t.tool_name,
          summary: t.result_summary,
          status: t.status,
        })),
        mini_chat: store.activeRun.miniChatMessages,
        pending_question: store.activeRun.pendingQuestion,
        completion_summary: store.activeRun.completionToast,
        ignore_user_mouse: store.settings.ignoreUserMouseWhileWorking,
        pause_hotkey: store.settings.pauseHotkey,
      };

  if (!standalone && !store.activeRun.miniHudOpen && hud.status === "idle") {
    return null;
  }

  const handleSteer = (e: React.FormEvent) => {
    e.preventDefault();
    const clean = steerInput.trim();
    if (!clean) return;
    if (standalone) {
      void nodaBridge.sendAgentSteering(clean);
    } else {
      store.sendMiniHudSteering(clean);
    }
    setSteerInput("");
  };

  const handleAnswer = (requestId: string, answer: string) => {
    const clean = answer.trim();
    if (!clean) return;
    if (standalone) {
      void nodaBridge.answerAgentQuestion(requestId, clean);
    } else {
      void store.answerAgentQuestion(requestId, clean);
    }
    setAnswerInput("");
  };

  const handlePause = () => {
    if (standalone) {
      void nodaBridge.togglePauseActiveRun();
    } else {
      void store.pauseOrResumeActiveRun();
    }
  };

  const handleStop = () => {
    if (standalone) {
      void nodaBridge.triggerKillSwitch();
    } else {
      void store.abortActiveRun();
    }
  };

  const handleHide = () => {
    if (standalone) {
      void nodaBridge.hideMiniHud();
    } else {
      store.hideMiniHud();
    }
  };

  const statusColor =
    hud.status === "paused"
      ? "bg-amber-400"
      : hud.status === "waiting_user"
        ? "bg-sky-400 animate-pulse"
        : hud.status === "completed"
          ? "bg-emerald-400"
          : hud.status === "running"
            ? "bg-emerald-400 animate-pulse"
            : "bg-zinc-500";

  const statusTitle =
    hud.status === "paused"
      ? "Paused"
      : hud.status === "waiting_user"
        ? "Needs Input"
        : hud.status === "completed"
          ? "Done ✓"
          : hud.status === "running"
            ? "Noda Controlling PC"
            : "Standby";

  const borderAccent =
    hud.status === "paused"
      ? "border-amber-400/50"
      : hud.status === "waiting_user"
        ? "border-sky-400/60"
        : "border-emerald-400/45";

  return (
    <div
      className={
        standalone
          ? "w-full h-full flex flex-col justify-end p-2 bg-transparent"
          : "fixed bottom-4 right-4 z-40 w-[348px] flex flex-col gap-2"
      }
    >
      <div
        className={`rounded-2xl border ${borderAccent} bg-[#141615]/95 backdrop-blur-xl shadow-[0_12px_40px_rgba(0,0,0,0.65)] overflow-hidden flex flex-col max-h-[370px]`}
      >
        {/* Header Bar */}
        <div className="px-3 py-2.5 border-b border-white/10 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <BrandMark size={22} />
            <div className="min-w-0">
              <div className="text-xs font-semibold flex items-center gap-1.5 text-white">
                <span className={`w-2 h-2 rounded-full shrink-0 ${statusColor}`} />
                <span className="truncate">{statusTitle}</span>
                {hud.total_steps > 0 && (
                  <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-200 shrink-0">
                    {hud.current_step_index}/{hud.total_steps}
                  </span>
                )}
              </div>
              <div className="text-[10px] text-zinc-400 truncate max-w-[140px]">
                {hud.current_step_label || `Press ${hud.pause_hotkey} to pause`}
              </div>
            </div>
          </div>

          <div className="flex items-center gap-1 shrink-0">
            <button
              onClick={handleHide}
              className="p-1.5 rounded-lg bg-white/10 text-zinc-200 hover:bg-white/20 transition"
              title="Hide overlay while Noda keeps controlling PC (restore from System Tray)"
            >
              <EyeOff className="w-3.5 h-3.5" />
            </button>
            {standalone && (
              <button
                onClick={() => void nodaBridge.focusMainWindow()}
                className="p-1.5 rounded-lg bg-white/10 text-zinc-200 hover:bg-white/20 transition"
                title="Open main Noda window"
              >
                <ExternalLink className="w-3.5 h-3.5" />
              </button>
            )}
            {hud.status !== "completed" && hud.status !== "idle" && (
              <button
                onClick={handlePause}
                className="p-1.5 rounded-lg bg-amber-500/20 text-amber-300 hover:bg-amber-500/35 transition"
                title={`Pause / Resume (${hud.pause_hotkey})`}
              >
                {hud.status === "paused" ? (
                  <Play className="w-3.5 h-3.5" />
                ) : (
                  <Pause className="w-3.5 h-3.5" />
                )}
              </button>
            )}
            <button
              onClick={handleStop}
              className="px-2 py-1.5 rounded-lg bg-red-600 hover:bg-red-700 text-white text-[11px] font-semibold flex items-center gap-1 transition"
              title="Stop immediately (Kill-Switch)"
            >
              <Square className="w-2.5 h-2.5 fill-current" />
              Stop
            </button>
          </div>
        </div>

        {/* Scrollable Live Activity, Plan Steps & Inline Ask-User Question */}
        <div className="flex-1 overflow-y-auto px-3 py-2 space-y-2 text-[11px]">
          {hud.status === "completed" && hud.completion_summary && (
            <div className="p-2.5 rounded-xl bg-emerald-500/15 border border-emerald-400/35 text-emerald-100 flex items-start gap-2">
              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
              <div className="leading-snug">{hud.completion_summary}</div>
            </div>
          )}

          {/* Inline ask_user clarification prompt */}
          {hud.pending_question && (
            <div className="p-2.5 rounded-xl bg-sky-500/15 border border-sky-400/45 space-y-2">
              <div className="flex items-start gap-1.5 font-semibold text-sky-200">
                <HelpCircle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                <span>{hud.pending_question.question}</span>
              </div>
              {hud.pending_question.options.length > 0 && (
                <div className="flex flex-wrap gap-1.5">
                  {hud.pending_question.options.map((opt) => (
                    <button
                      key={opt}
                      onClick={() => handleAnswer(hud.pending_question!.request_id, opt)}
                      className="px-2 py-1 rounded-lg bg-sky-500/30 hover:bg-sky-500/45 text-white text-[10px] font-medium transition"
                    >
                      {opt}
                    </button>
                  ))}
                </div>
              )}
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  handleAnswer(hud.pending_question!.request_id, answerInput);
                }}
                className="flex gap-1"
              >
                <input
                  value={answerInput}
                  onChange={(e) => setAnswerInput(e.target.value)}
                  placeholder="Type your answer..."
                  className="flex-1 px-2 py-1 rounded-lg bg-black/40 border border-sky-400/30 text-[11px] text-white outline-none"
                />
                <button
                  type="submit"
                  className="px-2 py-1 rounded-lg bg-sky-500 text-white hover:bg-sky-600"
                >
                  Reply
                </button>
              </form>
            </div>
          )}

          {/* Collapsible Step Checklist for Long Tasks */}
          {hud.plan_steps.length > 0 && (
            <div className="rounded-xl bg-white/5 border border-white/10 overflow-hidden">
              <button
                onClick={() => setStepsExpanded((v) => !v)}
                className="w-full px-2.5 py-1.5 flex items-center justify-between text-[10px] font-medium text-zinc-300 hover:text-white"
              >
                <span>
                  Step Plan ({hud.plan_steps.filter((s) => s.status === "done").length}/
                  {hud.plan_steps.length} done)
                </span>
                {stepsExpanded ? (
                  <ChevronUp className="w-3 h-3" />
                ) : (
                  <ChevronDown className="w-3 h-3" />
                )}
              </button>
              {stepsExpanded && (
                <div className="px-2 pb-2 space-y-1 max-h-28 overflow-y-auto">
                  {hud.plan_steps.map((s) => (
                    <div key={s.index} className="flex items-center gap-1.5 text-[10px]">
                      {s.status === "done" ? (
                        <CheckCircle2 className="w-3 h-3 text-emerald-400 shrink-0" />
                      ) : s.status === "in_progress" ? (
                        <Loader2 className="w-3 h-3 text-emerald-300 animate-spin shrink-0" />
                      ) : (
                        <span className="w-3 h-3 rounded-full border border-zinc-600 shrink-0" />
                      )}
                      <span
                        className={`truncate ${
                          s.status === "done"
                            ? "text-zinc-400 line-through"
                            : s.status === "in_progress"
                              ? "text-white font-medium"
                              : "text-zinc-500"
                        }`}
                      >
                        {s.index}. {s.title}
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {/* Latest tool actions */}
          {hud.recent_actions.length > 0 && (
            <div className="space-y-1">
              {hud.recent_actions.slice(-3).map((act, i) => (
                <div
                  key={i}
                  className="px-2 py-1 rounded-lg bg-black/35 border border-white/5 font-mono text-[10px] truncate text-zinc-300"
                >
                  <span className="text-emerald-400 font-semibold">{act.tool}</span>{" "}
                  <span>{act.summary}</span>
                </div>
              ))}
            </div>
          )}

          {/* Steering message history */}
          {hud.mini_chat.length > 0 && (
            <div className="space-y-1">
              {hud.mini_chat.slice(-4).map((m, idx) => (
                <div
                  key={idx}
                  className={`px-2 py-1 rounded-lg text-[10px] ${
                    m.role === "user"
                      ? "bg-emerald-500/20 text-emerald-100 ml-5"
                      : "bg-white/5 text-zinc-300 mr-4"
                  }`}
                >
                  {m.text}
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Always-Visible Live Redirect / Ask-for-Changes Input */}
        {hud.status !== "completed" && (
          <form
            onSubmit={handleSteer}
            className="p-2 border-t border-white/10 flex gap-1.5 bg-black/25"
          >
            <input
              value={steerInput}
              onChange={(e) => setSteerInput(e.target.value)}
              placeholder="Ask for changes or redirect Noda..."
              className="flex-1 px-2.5 py-1.5 rounded-lg bg-[#202422] border border-white/10 text-[11px] text-white outline-none focus:border-emerald-400/60 placeholder:text-zinc-500"
            />
            <button
              type="submit"
              className="p-1.5 rounded-lg bg-[#10a37f] text-white hover:bg-[#0e8f6f] transition shrink-0"
              title="Send live redirect"
            >
              <Send className="w-3.5 h-3.5" />
            </button>
          </form>
        )}
      </div>
    </div>
  );
};
