import React, { useState } from "react";
import { Clock, Plus, Send, Trash2 } from "lucide-react";
import { useNodaStore } from "../stores/nodaStore";

const COMMON_TIMEZONES = [
  Intl.DateTimeFormat().resolvedOptions().timeZone || "Europe/Zurich",
  "Europe/Zurich",
  "Europe/Berlin",
  "Europe/London",
  "America/New_York",
  "America/Los_Angeles",
  "UTC",
].filter((v, i, arr) => arr.indexOf(v) === i);

export const AutomationsView: React.FC = () => {
  const { automations, createAutomation, toggleAutomation, deleteAutomation } = useNodaStore();
  const [name, setName] = useState("");
  const [cronExpression, setCronExpression] = useState("0 8 * * *");
  const [timezone, setTimezone] = useState(COMMON_TIMEZONES[0] ?? "UTC");
  const [prompt, setPrompt] = useState("");
  const [deliverToTelegram, setDeliverToTelegram] = useState(true);

  const handleAdd = (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim() || !prompt.trim()) return;
    createAutomation({
      name: name.trim(),
      cronExpression: cronExpression.trim() || "0 8 * * *",
      timezone,
      prompt: prompt.trim(),
      deliverToTelegram,
      enabled: true,
      nextRunLabel: `Scheduled (${cronExpression} · ${timezone})`,
    });
    setName("");
    setPrompt("");
  };

  return (
    <div className="flex-1 overflow-y-auto p-6">
      <div className="max-w-4xl mx-auto space-y-6">
        <div>
          <h1 className="text-xl font-semibold">Scheduled Automations (Cron UI)</h1>
          <p className="text-sm text-[var(--noda-muted)] mt-1">
            Backed by OpenClaw's native cron scheduler with explicit local timezone evaluation and optional Telegram delivery.
          </p>
        </div>

        <form
          onSubmit={handleAdd}
          className="p-4 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-3"
        >
          <div className="text-sm font-medium flex items-center gap-2">
            <Plus className="w-4 h-4 text-[#10a37f]" />
            New Scheduled Automation
          </div>
          <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Rule Name (e.g., 08:00 Daily Report)"
              className="px-3 py-2 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-sm outline-none"
            />
            <input
              value={cronExpression}
              onChange={(e) => setCronExpression(e.target.value)}
              placeholder="Cron (e.g. 0 8 * * 1-5)"
              className="px-3 py-2 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-sm font-mono outline-none"
            />
            <select
              value={timezone}
              onChange={(e) => setTimezone(e.target.value)}
              className="px-3 py-2 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-sm outline-none"
            >
              {COMMON_TIMEZONES.map((tz) => (
                <option key={tz} value={tz}>
                  {tz}
                </option>
              ))}
            </select>
          </div>
          <textarea
            rows={2}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            placeholder="Task prompt to run automatically at the scheduled time..."
            className="w-full p-3 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-sm outline-none"
          />
          <div className="flex items-center justify-between">
            <label className="flex items-center gap-2 text-xs text-[var(--noda-muted)] cursor-pointer">
              <input
                type="checkbox"
                checked={deliverToTelegram}
                onChange={(e) => setDeliverToTelegram(e.target.checked)}
              />
              Send results & generated files to Telegram (up to 50 MB)
            </label>
            <button
              type="submit"
              className="px-4 py-2 rounded-xl bg-[#10a37f] hover:bg-[#0e8f6f] text-white text-xs font-medium"
            >
              Save Automation
            </button>
          </div>
        </form>

        <div className="space-y-3">
          {automations.map((auto) => (
            <div
              key={auto.id}
              className="p-4 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-surface)]/40 flex items-center justify-between gap-4"
            >
              <div className="space-y-1 min-w-0">
                <div className="flex items-center gap-2">
                  <Clock className="w-4 h-4 text-[#10a37f]" />
                  <span className="font-medium text-sm">{auto.name}</span>
                  <code className="text-[11px] px-2 py-0.5 rounded bg-[var(--noda-bg)]">
                    {auto.cronExpression}
                  </code>
                  <span className="text-[11px] text-[var(--noda-muted)]">{auto.timezone}</span>
                </div>
                <p className="text-xs text-[var(--noda-muted)] truncate">{auto.prompt}</p>
                {auto.deliverToTelegram && (
                  <div className="inline-flex items-center gap-1 text-[11px] text-[#10a37f]">
                    <Send className="w-3 h-3" />
                    Delivers summary & files to Telegram
                  </div>
                )}
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  onClick={() => toggleAutomation(auto.id)}
                  className={`px-3 py-1 rounded-full text-xs font-medium transition ${
                    auto.enabled
                      ? "bg-[#10a37f]/20 text-[#10a37f]"
                      : "bg-[var(--noda-bg)] text-[var(--noda-muted)]"
                  }`}
                >
                  {auto.enabled ? "Enabled" : "Paused"}
                </button>
                <button
                  onClick={() => deleteAutomation(auto.id)}
                  className="p-1.5 text-[var(--noda-muted)] hover:text-red-400"
                >
                  <Trash2 className="w-4 h-4" />
                </button>
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
};
