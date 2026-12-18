import React, { useState } from "react";
import { Eye, Play, Plus, Trash2, Wrench } from "lucide-react";
import { useNodaStore } from "../stores/nodaStore";
import { nodaBridge } from "../lib/nodaBridge";

export const SkillsView: React.FC = () => {
  const { skills, createSkill, deleteSkill, dryRunSkill, submitPrompt, setSection } = useNodaStore();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [instructions, setInstructions] = useState("");

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim() || !instructions.trim()) return;
    const plan = await nodaBridge.buildPromptPlan(instructions.trim(), 38, true);
    createSkill({
      name: name.trim(),
      description: description.trim() || "Custom user-authored skill",
      instructions: instructions.trim(),
      steps: plan.steps,
    });
    setName("");
    setDescription("");
    setInstructions("");
  };

  return (
    <div className="flex-1 overflow-y-auto p-6">
      <div className="max-w-4xl mx-auto space-y-6">
        <div>
          <h1 className="text-xl font-semibold">Custom Skills</h1>
          <p className="text-sm text-[var(--noda-muted)] mt-1">
            Noda ships with an <strong>empty skill base (zero pre-installed bloat)</strong>. Build your own reusable workflows and test them safely in <strong>Dry-Run / Preview Mode</strong> before running with full PC rights.
          </p>
        </div>

        {/* Clean Skill Builder */}
        <form
          onSubmit={(e) => void handleCreate(e)}
          className="p-4 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-3"
        >
          <div className="text-sm font-medium flex items-center gap-2">
            <Plus className="w-4 h-4 text-[#10a37f]" />
            Skill Builder
          </div>
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder='Skill Name (e.g., "Antigravity MCP Boot")'
              className="px-3 py-2 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-sm outline-none"
            />
            <input
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              placeholder="Short description"
              className="px-3 py-2 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-sm outline-none"
            />
          </div>
          <textarea
            rows={3}
            value={instructions}
            onChange={(e) => setInstructions(e.target.value)}
            placeholder='Describe exact steps (e.g., "Open Antigravity, then paste prompt, and then verify MCP connection")'
            className="w-full p-3 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] text-sm outline-none"
          />
          <button
            type="submit"
            className="px-4 py-2 rounded-xl bg-[#10a37f] hover:bg-[#0e8f6f] text-white text-xs font-medium transition"
          >
            Create Custom Skill
          </button>
        </form>

        {/* Empty State or User-Created Skills */}
        {skills.length === 0 ? (
          <div className="p-10 rounded-2xl border border-dashed border-[var(--noda-border)] text-center space-y-2">
            <Wrench className="w-8 h-8 text-[var(--noda-muted)] mx-auto" />
            <div className="text-sm font-medium">No skills installed yet</div>
            <p className="text-xs text-[var(--noda-muted)] max-w-md mx-auto">
              By design, Noda starts completely clean with zero pre-installed bloat skills. Create your first custom skill above and test it with <strong>Dry-Run Preview</strong>.
            </p>
          </div>
        ) : (
          <div className="space-y-3">
            {skills.map((skill) => (
              <div
                key={skill.id}
                className="p-4 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-surface)]/40 space-y-3"
              >
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <div className="font-medium text-sm">{skill.name}</div>
                    <div className="text-xs text-[var(--noda-muted)]">{skill.description}</div>
                  </div>
                  <button
                    onClick={() => deleteSkill(skill.id)}
                    className="p-1 text-[var(--noda-muted)] hover:text-red-400"
                    title="Delete skill"
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                </div>
                <div className="text-xs bg-[var(--noda-bg)] p-2.5 rounded-xl border border-[var(--noda-border)]">
                  {skill.instructions}
                </div>
                <div className="flex flex-wrap gap-2">
                  <button
                    onClick={() => void dryRunSkill(skill)}
                    className="px-3 py-1.5 rounded-lg text-xs font-medium border border-[#10a37f]/50 text-[#10a37f] hover:bg-[#10a37f]/10 flex items-center gap-1.5 transition"
                  >
                    <Eye className="w-3.5 h-3.5" />
                    Dry-Run / Preview Mode
                  </button>
                  <button
                    onClick={() => {
                      setSection("chat");
                      void submitPrompt(skill.instructions);
                    }}
                    className="px-3 py-1.5 rounded-lg text-xs font-medium bg-[#10a37f] hover:bg-[#0e8f6f] text-white flex items-center gap-1.5 transition"
                  >
                    <Play className="w-3.5 h-3.5" />
                    Run Skill
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
