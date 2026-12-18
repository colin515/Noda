import React, { useState } from "react";
import { Bot, MessageSquare, Plus, Trash2 } from "lucide-react";
import { useNodaStore } from "../stores/nodaStore";

export const DotsView: React.FC = () => {
  const { dots, createDot, deleteDot, newChat, settings } = useNodaStore();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [soulMd, setSoulMd] = useState("# SOUL.md\nFocused, concise Windows specialist.");
  const [agentsMd, setAgentsMd] = useState("# AGENTS.md\nPrefer CLI/UIA/MCP over raw mouse clicks.");

  const handleCreate = (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim()) return;
    createDot({
      name: name.trim(),
      description: description.trim() || "Custom specialized OpenClaw Dot",
      icon: "Bot",
      model: settings.activeModel,
      soulMd,
      agentsMd,
    });
    setName("");
    setDescription("");
  };

  return (
    <div className="flex-1 overflow-y-auto p-6">
      <div className="max-w-4xl mx-auto space-y-6">
        <div>
          <h1 className="text-xl font-semibold">Dots (Specialized Agents)</h1>
          <p className="text-sm text-[var(--noda-muted)] mt-1">
            Each Dot maps directly to an isolated OpenClaw multi-agent workspace with its own{" "}
            <code>SOUL.md</code> and <code>AGENTS.md</code>.
          </p>
        </div>

        <form
          onSubmit={handleCreate}
          className="p-4 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-3"
        >
          <div className="text-sm font-medium flex items-center gap-2">
            <Plus className="w-4 h-4 text-[#10a37f]" />
            Create New Dot
          </div>
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Dot Name (e.g., Roblox Studio Helper)"
              className="px-3 py-2 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-sm outline-none"
            />
            <input
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              placeholder="Short role description"
              className="px-3 py-2 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-sm outline-none"
            />
          </div>
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <textarea
              rows={3}
              value={soulMd}
              onChange={(e) => setSoulMd(e.target.value)}
              className="p-2.5 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-xs font-mono outline-none"
              placeholder="SOUL.md"
            />
            <textarea
              rows={3}
              value={agentsMd}
              onChange={(e) => setAgentsMd(e.target.value)}
              className="p-2.5 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-xs font-mono outline-none"
              placeholder="AGENTS.md"
            />
          </div>
          <button
            type="submit"
            className="px-4 py-2 rounded-xl bg-[#10a37f] hover:bg-[#0e8f6f] text-white text-xs font-medium transition"
          >
            Save Dot Workspace
          </button>
        </form>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {dots.map((dot) => (
            <div
              key={dot.id}
              className="p-4 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-surface)]/40 flex flex-col justify-between gap-3"
            >
              <div className="space-y-1.5">
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2 font-medium text-sm">
                    <Bot className="w-4 h-4 text-[#10a37f]" />
                    {dot.name}
                  </div>
                  <button
                    onClick={() => deleteDot(dot.id)}
                    className="p-1 text-[var(--noda-muted)] hover:text-red-400 transition"
                    title="Delete Dot"
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                </div>
                <p className="text-xs text-[var(--noda-muted)]">{dot.description}</p>
                <div className="text-[11px] text-[var(--noda-muted)]">
                  Model: <code>{dot.model}</code>
                </div>
              </div>
              <button
                onClick={() => newChat(dot.id)}
                className="w-full py-2 rounded-xl bg-[var(--noda-surface)] hover:bg-[var(--noda-surface-hover)] text-xs font-medium flex items-center justify-center gap-1.5 transition"
              >
                <MessageSquare className="w-3.5 h-3.5 text-[#10a37f]" />
                Start Chat with Dot
              </button>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
};
