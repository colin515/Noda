import React, { useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  ArrowUp,
  ChevronDown,
  ChevronRight,
  Clock,
  Cpu,
  KeyRound,
  Mic,
  Paperclip,
  Pause,
  Play,
  RotateCcw,
  ShieldCheck,
  ShieldX,
  Square,
  Zap,
} from "lucide-react";
import { useNodaStore } from "../stores/nodaStore";
import { BrandMark } from "./BrandMark";

const AVAILABLE_MODELS = [
  "qwen3.5:3b",
  "qwen3.5:4b",
  "qwen3.5:9b",
  "qwen3.5:14b",
  "qwen3.5:27b",
];

const STARTER_PROMPTS = [
  "Open Antigravity, then paste the build prompt, and then verify MCP connection",
  "Edit project config file to enable dark mode and show diff",
  "Remember this: always keep 2 GB VRAM free for Blender and Roblox Studio",
  "winget uninstall Microsoft.Edge (Test Hard Security Guard)",
];

export const ChatView: React.FC = () => {
  const {
    chats,
    activeChatId,
    settings,
    updateSettings,
    submitPrompt,
    pendingPlan,
    confirmPendingPlan,
    cancelPendingPlan,
    slotBlockAlert,
    resolveSlotBlock,
    rollbackTraceSnapshot,
    activeRun,
    pauseOrResumeActiveRun,
    abortActiveRun,
    requestDemoVaultPrompt,
    queuedRuns,
  } = useNodaStore();

  const [input, setInput] = useState("");
  const [runWhenAfk, setRunWhenAfk] = useState(false);
  const [voiceActive, setVoiceActive] = useState(false);
  const [expandedTraces, setExpandedTraces] = useState<Record<string, boolean>>({});

  const activeChat = chats.find((c) => c.id === activeChatId) ?? chats[0];

  const handleSend = async () => {
    const text = input.trim();
    if (!text) return;
    setInput("");
    await submitPrompt(text, { runWhenAfk });
  };

  const toggleTrace = (msgId: string) =>
    setExpandedTraces((prev) => ({ ...prev, [msgId]: !prev[msgId] }));

  return (
    <div className="flex-1 flex flex-col h-full min-w-0">
      {/* Subtle ChatGPT Top Bar */}
      <header className="h-12 px-4 flex items-center justify-between border-b border-[var(--noda-border)] shrink-0">
        <div className="flex items-center gap-2">
          <select
            value={settings.activeModel}
            onChange={(e) => updateSettings({ activeModel: e.target.value })}
            className="bg-transparent text-sm font-medium px-2 py-1 rounded-lg hover:bg-[var(--noda-surface)] outline-none cursor-pointer"
            aria-label="Active local Ollama model"
          >
            {AVAILABLE_MODELS.map((m) => (
              <option key={m} value={m} className="bg-[#212121] text-[#ececec]">
                {m} (Ollama Local)
              </option>
            ))}
          </select>
          <span className="text-[11px] px-2 py-0.5 rounded-full bg-[#10a37f]/15 text-[#10a37f] font-medium flex items-center gap-1">
            <ShieldCheck className="w-3 h-3" />
            Guard Active
          </span>
        </div>

        <div className="flex items-center gap-2">
          <button
            onClick={requestDemoVaultPrompt}
            className="text-xs px-2.5 py-1 rounded-lg border border-[var(--noda-border)] hover:bg-[var(--noda-surface)] flex items-center gap-1.5 text-[var(--noda-muted)] hover:text-[var(--noda-text)] transition"
            title="Test Ephemeral Login / 2FA Vault prompt"
          >
            <KeyRound className="w-3.5 h-3.5 text-[#10a37f]" />
            <span>Vault Prompt</span>
          </button>

          <div
            className="text-xs px-2.5 py-1 rounded-full bg-[var(--noda-surface)] border border-[var(--noda-border)] flex items-center gap-1.5"
            title="Smart Hardware VRAM/RAM Slot Guard"
          >
            <Cpu className="w-3.5 h-3.5 text-[#10a37f]" />
            <span>
              Active Slots: <strong>{activeRun.activeSlots}</strong> / {activeRun.maxSafeSlots}
            </span>
          </div>
        </div>
      </header>

      {/* Centered Conversation Stream */}
      <main className="flex-1 overflow-y-auto px-4 py-6">
        <div className="max-w-3xl mx-auto space-y-6">
          {activeChat && activeChat.messages.length === 0 ? (
            <div className="pt-16 pb-8 text-center space-y-6">
              <div className="flex justify-center">
                <BrandMark size={44} />
              </div>
              <div className="space-y-1.5">
                <h1 className="text-2xl font-semibold tracking-tight">What can Noda help you build or automate?</h1>
                <p className="text-sm text-[var(--noda-muted)]">
                  Local-first Windows agent powered by OpenClaw + Ollama ({settings.activeModel}) · Profile:{" "}
                  <span className="capitalize">{settings.resourceProfile.replace(/_/g, " ")}</span>
                </p>
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 text-left pt-2">
                {STARTER_PROMPTS.map((sp) => (
                  <button
                    key={sp}
                    onClick={() => setInput(sp)}
                    className="p-3.5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-surface)]/40 hover:bg-[var(--noda-surface)] text-xs text-[var(--noda-text)] leading-relaxed transition"
                  >
                    {sp}
                  </button>
                ))}
              </div>
            </div>
          ) : (
            activeChat?.messages.map((msg) => (
              <div
                key={msg.id}
                className={`flex ${msg.role === "user" ? "justify-end" : "justify-start"}`}
              >
                {msg.role === "user" ? (
                  <div className="max-w-[80%] px-4 py-3 rounded-3xl bg-[var(--noda-surface)] text-sm leading-relaxed">
                    {msg.content}
                  </div>
                ) : msg.role === "system" ? (
                  <div className="w-full px-4 py-2.5 rounded-xl bg-[#10a37f]/10 border border-[#10a37f]/30 text-xs text-[#ececec]">
                    <ReactMarkdown remarkPlugins={[remarkGfm]}>{msg.content}</ReactMarkdown>
                  </div>
                ) : (
                  <div className="w-full flex gap-3 items-start">
                    <div className="mt-0.5 shrink-0">
                      {msg.guardBlocked ? (
                        <div className="w-7 h-7 rounded-full bg-red-500/20 flex items-center justify-center text-red-400">
                          <ShieldX className="w-4 h-4" />
                        </div>
                      ) : (
                        <BrandMark size={28} />
                      )}
                    </div>
                    <div className="flex-1 min-w-0 space-y-2.5">
                      <div className="prose prose-invert prose-sm max-w-none leading-relaxed">
                        <ReactMarkdown remarkPlugins={[remarkGfm]}>{msg.content}</ReactMarkdown>
                      </div>

                      {/* Expandable Plain-Text Live-Trace & 1-Click Action Rollback */}
                      {msg.traces && msg.traces.length > 0 && (
                        <div className="rounded-xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] overflow-hidden">
                          <button
                            onClick={() => toggleTrace(msg.id)}
                            className="w-full px-3 py-2 flex items-center justify-between text-xs text-[var(--noda-muted)] hover:text-[var(--noda-text)] transition"
                          >
                            <span className="flex items-center gap-1.5 font-medium">
                              {expandedTraces[msg.id] ? (
                                <ChevronDown className="w-3.5 h-3.5" />
                              ) : (
                                <ChevronRight className="w-3.5 h-3.5" />
                              )}
                              Live-Trace ("Why did it do that?") · {msg.traces.length} step
                              {msg.traces.length > 1 ? "s" : ""}
                            </span>
                            <span className="text-[10px] uppercase tracking-wider">
                              {msg.isDryRun ? "Dry-Run" : msg.guardBlocked ? "Guard Blocked" : "Recorded"}
                            </span>
                          </button>

                          {expandedTraces[msg.id] && (
                            <div className="px-3 pb-3 pt-1 space-y-2 border-t border-[var(--noda-border)] font-mono text-[11px]">
                              {msg.traces.map((tr) => (
                                <div
                                  key={tr.id}
                                  className="p-2.5 rounded-lg bg-[var(--noda-bg)] border border-[var(--noda-border)] space-y-1"
                                >
                                  <div className="flex items-center justify-between gap-2">
                                    <span className="text-[#10a37f] font-semibold">
                                      Goal → {tr.chosen_step}
                                    </span>
                                    <span
                                      className={`px-1.5 py-0.5 rounded text-[10px] ${
                                        tr.status === "blocked"
                                          ? "bg-red-500/20 text-red-300"
                                          : tr.status === "rolled_back"
                                            ? "bg-amber-500/20 text-amber-300"
                                            : "bg-emerald-500/20 text-emerald-300"
                                      }`}
                                    >
                                      {tr.status}
                                    </span>
                                  </div>
                                  <div className="text-[var(--noda-muted)]">
                                    Tool/Command: <span className="text-[var(--noda-text)]">{tr.command_or_args}</span>
                                  </div>
                                  <div className="text-[var(--noda-muted)]">
                                    Result: <span className="text-[var(--noda-text)]">{tr.result_summary}</span>
                                  </div>

                                  {tr.unified_diff && (
                                    <div className="pt-1.5 space-y-1.5">
                                      <pre className="p-2 rounded bg-black/40 text-[10px] overflow-x-auto text-emerald-200">
                                        {tr.unified_diff}
                                      </pre>
                                      {tr.status !== "rolled_back" && (
                                        <button
                                          onClick={() =>
                                            rollbackTraceSnapshot(activeChat.id, msg.id, tr.id)
                                          }
                                          className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-amber-500/20 hover:bg-amber-500/30 text-amber-200 text-[11px] font-sans font-medium transition"
                                        >
                                          <RotateCcw className="w-3 h-3" />
                                          Rollback / Undo File Edit ({tr.file_path})
                                        </button>
                                      )}
                                    </div>
                                  )}
                                </div>
                              ))}
                            </div>
                          )}
                        </div>
                      )}
                    </div>
                  </div>
                )}
              </div>
            ))
          )}

          {/* Prompt Cost / Speed Preview Card */}
          {pendingPlan && (
            <div className="p-4 rounded-2xl border border-[#10a37f]/40 bg-[var(--noda-sidebar)] space-y-3">
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-2 text-sm font-semibold">
                  <Zap className="w-4 h-4 text-[#10a37f]" />
                  Prompt Efficiency Plan Preview
                </div>
                <span className="text-xs text-[var(--noda-muted)]">
                  ~{pendingPlan.plan.estimated_seconds}s on {settings.activeModel} ·{" "}
                  {pendingPlan.plan.filler_chars_removed} filler chars stripped
                </span>
              </div>
              <ol className="space-y-1.5 text-xs">
                {pendingPlan.plan.steps.map((st) => (
                  <li
                    key={st.step}
                    className="flex items-center justify-between px-3 py-2 rounded-lg bg-[var(--noda-surface)]/70"
                  >
                    <span>
                      <strong className="text-[#10a37f]">Step {st.step}:</strong> {st.goal}
                    </span>
                    <code className="text-[11px] px-1.5 py-0.5 rounded bg-black/30">{st.tool}</code>
                  </li>
                ))}
              </ol>
              <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                <label className="flex items-center gap-2 text-xs text-[var(--noda-muted)] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={settings.alwaysRunImmediately}
                    onChange={(e) => updateSettings({ alwaysRunImmediately: e.target.checked })}
                  />
                  Always run immediately without preview
                </label>
                <div className="flex items-center gap-2">
                  <button
                    onClick={cancelPendingPlan}
                    className="px-3 py-1.5 rounded-lg text-xs border border-[var(--noda-border)] hover:bg-[var(--noda-surface)]"
                  >
                    Cancel
                  </button>
                  <button
                    onClick={confirmPendingPlan}
                    className="px-3.5 py-1.5 rounded-lg text-xs font-medium bg-[#10a37f] hover:bg-[#0e8f6f] text-white"
                  >
                    Run Plan
                  </button>
                </div>
              </div>
            </div>
          )}

          {/* Smart VRAM/RAM Slot Block Alert */}
          {slotBlockAlert && (
            <div className="p-4 rounded-2xl border border-amber-500/40 bg-amber-500/10 space-y-3">
              <div className="text-sm font-semibold text-amber-200">
                Smart Hardware Slot Guard — Concurrent Start Blocked
              </div>
              <p className="text-xs text-amber-100/90">{slotBlockAlert.reason}</p>
              <div className="flex flex-wrap gap-2">
                <button
                  onClick={() => resolveSlotBlock("queue")}
                  className="px-3 py-1.5 rounded-lg text-xs font-medium bg-[var(--noda-surface)] hover:bg-[var(--noda-surface-hover)]"
                >
                  Queue (Auto-start on free slot)
                </button>
                <button
                  onClick={() => resolveSlotBlock("fallback")}
                  className="px-3 py-1.5 rounded-lg text-xs font-medium bg-[#10a37f] hover:bg-[#0e8f6f] text-white"
                >
                  Run on Smaller Fallback ({slotBlockAlert.fallbackModel})
                </button>
                <button
                  onClick={() => resolveSlotBlock("afk")}
                  className="px-3 py-1.5 rounded-lg text-xs border border-[var(--noda-border)] hover:bg-[var(--noda-surface)]"
                >
                  Run When AFK
                </button>
              </div>
            </div>
          )}

          {/* AFK / Queued Tasks Indicator */}
          {queuedRuns.length > 0 && (
            <div className="p-3 rounded-xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] text-xs space-y-1">
              <div className="font-medium text-[var(--noda-muted)]">
                Queued / AFK Tasks ({queuedRuns.length})
              </div>
              {queuedRuns.map((q) => (
                <div key={q.id} className="flex items-center justify-between text-[11px]">
                  <span className="truncate">{q.prompt}</span>
                  <span className="uppercase text-[10px] px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-300">
                    {q.mode}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>
      </main>

      {/* Bottom ChatGPT-Style Prompt Composer */}
      <footer className="px-4 pb-4 pt-2 shrink-0">
        <div className="max-w-3xl mx-auto">
          <div className="rounded-3xl bg-[var(--noda-surface)] border border-[var(--noda-border)] px-4 py-3 shadow-lg">
            <textarea
              rows={2}
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  void handleSend();
                }
              }}
              placeholder={
                runWhenAfk
                  ? "Tag task for Run Later / When AFK..."
                  : "Message Noda (local OpenClaw + Ollama)..."
              }
              className="w-full resize-none bg-transparent text-sm outline-none placeholder:text-[var(--noda-muted)]"
            />
            <div className="flex items-center justify-between pt-2">
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  className="p-2 rounded-full hover:bg-[var(--noda-surface-hover)] text-[var(--noda-muted)] hover:text-[var(--noda-text)] transition"
                  title="Attach file or PDF"
                >
                  <Paperclip className="w-4 h-4" />
                </button>
                <button
                  type="button"
                  onClick={() => setVoiceActive((v) => !v)}
                  className={`p-2 rounded-full transition ${
                    voiceActive
                      ? "bg-[#10a37f]/20 text-[#10a37f]"
                      : "hover:bg-[var(--noda-surface-hover)] text-[var(--noda-muted)]"
                  }`}
                  title="Voice / TTS mode"
                >
                  <Mic className="w-4 h-4" />
                </button>
                <button
                  type="button"
                  onClick={() => setRunWhenAfk((v) => !v)}
                  className={`flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs border transition ${
                    runWhenAfk
                      ? "border-amber-400/50 bg-amber-500/15 text-amber-300"
                      : "border-[var(--noda-border)] text-[var(--noda-muted)] hover:text-[var(--noda-text)]"
                  }`}
                  title="Queue prompt to execute automatically when PC is AFK or VRAM is free"
                >
                  <Clock className="w-3.5 h-3.5" />
                  <span>Run Later / AFK</span>
                </button>
              </div>

              <div className="flex items-center gap-2">
                {activeRun.status !== "idle" && (
                  <>
                    <button
                      type="button"
                      onClick={pauseOrResumeActiveRun}
                      className="p-2 rounded-full bg-amber-500/20 text-amber-300 hover:bg-amber-500/30 transition"
                      title={`Pause / Resume (${settings.pauseHotkey})`}
                    >
                      {activeRun.status === "paused" ? (
                        <Play className="w-4 h-4" />
                      ) : (
                        <Pause className="w-4 h-4" />
                      )}
                    </button>
                    <button
                      type="button"
                      onClick={() => void abortActiveRun()}
                      className="p-2 rounded-full bg-red-500/25 text-red-300 hover:bg-red-500/40 transition"
                      title="Abort / Kill-Switch"
                    >
                      <Square className="w-4 h-4 fill-current" />
                    </button>
                  </>
                )}
                <button
                  type="button"
                  onClick={() => void handleSend()}
                  disabled={!input.trim()}
                  className="p-2 rounded-full bg-[var(--noda-text)] text-[var(--noda-bg)] disabled:opacity-30 hover:opacity-90 transition"
                  title="Send prompt"
                >
                  <ArrowUp className="w-4 h-4" />
                </button>
              </div>
            </div>
          </div>
          <div className="text-center text-[11px] text-[var(--noda-muted)] mt-2">
            Noda runs 100% locally via OpenClaw + Ollama · User data stored in{" "}
            <code>%APPDATA%\Noda</code> · Press <code>{settings.pauseHotkey}</code> to pause active runs
          </div>
        </div>
      </footer>
    </div>
  );
};
