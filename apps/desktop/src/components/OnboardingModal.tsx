import React, { useEffect, useState } from "react";
import { CheckCircle2, Cpu, Send, ShieldAlert } from "lucide-react";
import { useNodaStore } from "../stores/nodaStore";
import { BrandMark } from "./BrandMark";

export const OnboardingModal: React.FC = () => {
  const { showOnboarding, benchmark, runBenchmark, completeOnboarding, setSection } = useNodaStore();
  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [acceptedDisclaimer, setAcceptedDisclaimer] = useState(false);
  const [selectedModel, setSelectedModel] = useState("qwen3.5:9b");

  useEffect(() => {
    if (showOnboarding && !benchmark) {
      void runBenchmark();
    }
  }, [showOnboarding, benchmark, runBenchmark]);

  useEffect(() => {
    if (benchmark) {
      setSelectedModel(benchmark.recommended.tag);
    }
  }, [benchmark]);

  if (!showOnboarding) return null;

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-xl rounded-2xl border border-[var(--noda-border)] bg-[#1b1b1b] p-6 shadow-2xl space-y-5">
        <div className="flex items-center gap-3">
          <BrandMark size={32} />
          <div>
            <h2 className="text-base font-semibold">Welcome to Noda</h2>
            <p className="text-xs text-[var(--noda-muted)]">
              Local-First Windows AI Desktop Agent · Powered by OpenClaw + Ollama
            </p>
          </div>
        </div>

        {step === 1 && (
          <div className="space-y-4">
            <div className="p-4 rounded-xl bg-amber-500/10 border border-amber-500/35 text-xs space-y-2">
              <div className="font-semibold text-amber-200 flex items-center gap-1.5">
                <ShieldAlert className="w-4 h-4" />
                First-Run Safety Disclaimer &amp; PC Permissions
              </div>
              <p className="text-amber-100/90 leading-relaxed">
                Noda can run shell commands, edit files, control desktop apps, and execute elevated admin tasks via your local Windows service. Noda's compiled Hard Security Guard permanently blocks app uninstalls, browser password store theft, and destructive OS directory wipes, but autonomous actions still carry inherent risk. Use at your own risk.
              </p>
            </div>
            <label className="flex items-center gap-2 text-xs cursor-pointer">
              <input
                type="checkbox"
                checked={acceptedDisclaimer}
                onChange={(e) => setAcceptedDisclaimer(e.target.checked)}
              />
              I understand full PC rights and accept the "use at your own risk" terms.
            </label>
            <div className="flex justify-end">
              <button
                disabled={!acceptedDisclaimer}
                onClick={() => setStep(2)}
                className="px-4 py-2 rounded-xl bg-[#10a37f] disabled:opacity-40 text-white text-xs font-medium"
              >
                Continue to Hardware Benchmark
              </button>
            </div>
          </div>
        )}

        {step === 2 && (
          <div className="space-y-4">
            <div className="flex items-center gap-2 text-sm font-medium">
              <Cpu className="w-4 h-4 text-[#10a37f]" />
              Automatic Hardware Benchmark &amp; Model Recommendation
            </div>
            {benchmark ? (
              <div className="space-y-3">
                <div className="p-3.5 rounded-xl bg-[#212121] border border-[var(--noda-border)] text-xs space-y-1">
                  <div className="font-medium text-[#10a37f] flex items-center gap-1.5">
                    <CheckCircle2 className="w-4 h-4" />
                    Recommended: {benchmark.recommended.display_name} ({benchmark.recommended.quantization})
                  </div>
                  <p className="text-[var(--noda-muted)]">{benchmark.rationale}</p>
                </div>
                <div className="space-y-1.5">
                  <div className="text-xs font-medium">Accept recommendation or pick another model:</div>
                  <select
                    value={selectedModel}
                    onChange={(e) => setSelectedModel(e.target.value)}
                    className="w-full px-3 py-2 rounded-xl bg-[#212121] border border-[var(--noda-border)] text-xs"
                  >
                    {benchmark.alternatives.map((m) => (
                      <option key={m.tag} value={m.tag}>
                        {m.tag} — {m.display_name} (~{m.estimated_vram_mb} MB VRAM)
                      </option>
                    ))}
                  </select>
                </div>
              </div>
            ) : (
              <div className="text-xs text-[var(--noda-muted)]">Detecting GPU VRAM, RAM, and CPU...</div>
            )}
            <div className="flex justify-end">
              <button
                onClick={() => setStep(3)}
                className="px-4 py-2 rounded-xl bg-[#10a37f] text-white text-xs font-medium"
              >
                Use {selectedModel} &amp; Continue
              </button>
            </div>
          </div>
        )}

        {step === 3 && (
          <div className="space-y-4">
            <div className="flex items-center gap-2 text-sm font-medium">
              <Send className="w-4 h-4 text-sky-400" />
              Connect Telegram Remote Control (Optional)
            </div>
            <p className="text-xs text-[var(--noda-muted)] leading-relaxed">
              Control Noda remotely from work with strict Owner ID lock, anti-spam Live-View screenshots, and 50 MB file transfers. You can connect now via Manual or "Do It For Me" BotFather setup, or skip and configure anytime in <strong>Connectors</strong>.
            </p>
            <div className="flex justify-between">
              <button
                onClick={() => completeOnboarding(selectedModel)}
                className="px-4 py-2 rounded-xl border border-[var(--noda-border)] text-xs"
              >
                Skip for Now
              </button>
              <button
                onClick={() => {
                  completeOnboarding(selectedModel);
                  setSection("connectors");
                }}
                className="px-4 py-2 rounded-xl bg-[#10a37f] text-white text-xs font-medium"
              >
                Connect Telegram Now
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
