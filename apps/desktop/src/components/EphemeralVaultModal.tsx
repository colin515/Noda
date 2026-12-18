import React, { useState } from "react";
import { KeyRound, Lock, ShieldCheck, X } from "lucide-react";
import { useNodaStore } from "../stores/nodaStore";

export const EphemeralVaultModal: React.FC = () => {
  const { vaultPrompt, submitVaultSecret, dismissVaultPrompt } = useNodaStore();
  const [secretInput, setSecretInput] = useState("");

  if (!vaultPrompt) return null;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!secretInput) return;
    const val = secretInput;
    // Immediately clear React state before awaiting IPC
    setSecretInput("");
    await submitVaultSecret(val);
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-md rounded-2xl border border-[#10a37f]/40 bg-[#1b1b1b] p-5 shadow-2xl space-y-4">
        <div className="flex items-start justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-9 h-9 rounded-xl bg-[#10a37f]/15 text-[#10a37f] flex items-center justify-center">
              <KeyRound className="w-5 h-5" />
            </div>
            <div>
              <h2 className="text-sm font-semibold">Ephemeral Login &amp; 2FA Vault</h2>
              <p className="text-[11px] text-[var(--noda-muted)]">
                Requested by {vaultPrompt.requestedByAgent} · TTL {vaultPrompt.ttlSeconds}s
              </p>
            </div>
          </div>
          <button
            onClick={() => {
              setSecretInput("");
              dismissVaultPrompt();
            }}
            className="text-[var(--noda-muted)] hover:text-white"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-3 rounded-xl bg-[#212121] border border-[var(--noda-border)] text-xs space-y-1">
          <div className="flex items-center gap-1.5 font-medium text-[#10a37f]">
            <Lock className="w-3.5 h-3.5" />
            Strict Target Binding: <code>{vaultPrompt.domainOrProcess}</code>
          </div>
          <p className="text-[11px] text-[var(--noda-muted)]">
            Stored strictly in RAM inside Rust <code>zeroize</code>. The LLM receives only an opaque handle and cannot read, log, paste elsewhere, or save this secret. Wiped the instant login completes.
          </p>
        </div>

        <form onSubmit={(e) => void handleSubmit(e)} className="space-y-3">
          <input
            type="password"
            autoComplete="off"
            spellCheck={false}
            autoFocus
            value={secretInput}
            onChange={(e) => setSecretInput(e.target.value)}
            placeholder={
              vaultPrompt.kind === "two_factor_code"
                ? "Enter 2FA code (wiped immediately after fill)"
                : `Enter password for ${vaultPrompt.domainOrProcess}`
            }
            className="w-full px-3.5 py-2.5 rounded-xl bg-[#141414] border border-[var(--noda-border)] text-sm outline-none focus:border-[#10a37f]"
          />

          <div className="flex items-center justify-between pt-1">
            <span className="inline-flex items-center gap-1 text-[11px] text-[var(--noda-muted)]">
              <ShieldCheck className="w-3.5 h-3.5 text-[#10a37f]" />
              Zero-retention RAM wipe
            </span>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => {
                  setSecretInput("");
                  dismissVaultPrompt();
                }}
                className="px-3 py-1.5 rounded-xl border border-[var(--noda-border)] text-xs"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={!secretInput}
                className="px-4 py-1.5 rounded-xl bg-[#10a37f] hover:bg-[#0e8f6f] disabled:opacity-40 text-white text-xs font-medium"
              >
                Fill Once &amp; Wipe
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
};
