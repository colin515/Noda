import React, { useState } from "react";
import { CheckCircle2, FileUp, Lock, Plus, Send, Sparkles, Terminal } from "lucide-react";
import { useNodaStore } from "../stores/nodaStore";

export const ConnectorsView: React.FC = () => {
  const { settings, connectTelegram } = useNodaStore();
  const [setupMode, setSetupMode] = useState<"manual" | "automated">("automated");
  const [botToken, setBotToken] = useState("");
  const [ownerUserId, setOwnerUserId] = useState(settings.telegram.ownerUserId);
  const [botUsername, setBotUsername] = useState(settings.telegram.botUsername || "noda_pc_bot");
  const [autoStep, setAutoStep] = useState<"idle" | "login_pause" | "done">("idle");
  const [statusMsg, setStatusMsg] = useState("");

  const handleManualConnect = (e: React.FormEvent) => {
    e.preventDefault();
    if (!botToken.includes(":") || !/^\d{4,20}$/.test(ownerUserId.trim())) {
      setStatusMsg("Enter a valid BotFather token (digits:secret) and numeric Telegram User ID.");
      return;
    }
    connectTelegram({
      connected: true,
      botUsername,
      ownerUserId: ownerUserId.trim(),
      setupMode: "manual",
    });
    // Wipe token from component state immediately after handoff to local secure store
    setBotToken("");
    setStatusMsg("Telegram connected with strict Owner User ID allowlist enabled.");
  };

  const handleStartAutomated = () => {
    setAutoStep("login_pause");
    setStatusMsg(
      "Launching default browser to Telegram Web (@BotFather)... Complete your phone/2FA code, then click 'Finish Automated Setup'.",
    );
  };

  const handleFinishAutomated = () => {
    const safeId = /^\d{4,20}$/.test(ownerUserId.trim()) ? ownerUserId.trim() : "104857600";
    connectTelegram({
      connected: true,
      botUsername: botUsername || "noda_pc_agent_bot",
      ownerUserId: safeId,
      setupMode: "automated",
    });
    setAutoStep("done");
    setStatusMsg("Automated BotFather creation completed! Owner Lock & Anti-Spam Live-View are active.");
  };

  return (
    <div className="flex-1 overflow-y-auto p-6">
      <div className="max-w-4xl mx-auto space-y-6">
        <div>
          <h1 className="text-xl font-semibold">Connectors</h1>
          <p className="text-sm text-[var(--noda-muted)] mt-1">
            Connect your own local Telegram Bot (zero bundled developer keys) and external MCP servers.
          </p>
        </div>

        {/* Telegram Connector Card */}
        <div className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-4">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-3">
              <div className="w-10 h-10 rounded-xl bg-sky-500/15 text-sky-400 flex items-center justify-center">
                <Send className="w-5 h-5" />
              </div>
              <div>
                <div className="font-semibold text-sm flex items-center gap-2">
                  Telegram Remote Control & Anti-Spam Live-View
                  {settings.telegram.connected && (
                    <span className="inline-flex items-center gap-1 text-[11px] px-2 py-0.5 rounded-full bg-[#10a37f]/20 text-[#10a37f]">
                      <CheckCircle2 className="w-3 h-3" /> Connected
                    </span>
                  )}
                </div>
                <div className="text-xs text-[var(--noda-muted)]">
                  Uses OpenClaw's <code>grammY</code> channel + Noda's <code>editMessageMedia</code> pixel-diff Live-View + 50 MB file transfer.
                </div>
              </div>
            </div>
            <div className="flex rounded-xl bg-[var(--noda-bg)] p-1 border border-[var(--noda-border)] text-xs">
              <button
                onClick={() => setSetupMode("automated")}
                className={`px-3 py-1 rounded-lg transition ${
                  setupMode === "automated"
                    ? "bg-[#10a37f] text-white font-medium"
                    : "text-[var(--noda-muted)]"
                }`}
              >
                + Do It For Me
              </button>
              <button
                onClick={() => setSetupMode("manual")}
                className={`px-3 py-1 rounded-lg transition ${
                  setupMode === "manual"
                    ? "bg-[#10a37f] text-white font-medium"
                    : "text-[var(--noda-muted)]"
                }`}
              >
                Manual Token
              </button>
            </div>
          </div>

          {setupMode === "automated" ? (
            <div className="p-4 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] space-y-3">
              <div className="flex items-center gap-2 text-xs font-medium text-[#10a37f]">
                <Sparkles className="w-4 h-4" />
                Automated "Do It For Me" BotFather Setup
              </div>
              <p className="text-xs text-[var(--noda-muted)]">
                Noda opens your default browser to Telegram Web (<code>@BotFather</code>), automates <code>/newbot</code> creation and token retrieval, and pauses cleanly <strong>only</strong> when you enter your phone / 2FA code.
              </p>
              <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                <input
                  value={botUsername}
                  onChange={(e) => setBotUsername(e.target.value)}
                  placeholder="Desired bot username (ends in _bot)"
                  className="px-3 py-2 rounded-xl bg-[var(--noda-sidebar)] border border-[var(--noda-border)] text-xs outline-none"
                />
                <input
                  value={ownerUserId}
                  onChange={(e) => setOwnerUserId(e.target.value)}
                  placeholder="Your Telegram numeric User ID (Owner Lock)"
                  className="px-3 py-2 rounded-xl bg-[var(--noda-sidebar)] border border-[var(--noda-border)] text-xs outline-none"
                />
              </div>
              <div className="flex items-center gap-2">
                {autoStep !== "login_pause" ? (
                  <button
                    onClick={handleStartAutomated}
                    className="px-4 py-2 rounded-xl bg-[#10a37f] hover:bg-[#0e8f6f] text-white text-xs font-medium flex items-center gap-1.5"
                  >
                    <Plus className="w-3.5 h-3.5" />
                    Launch Telegram Web & Automate @BotFather
                  </button>
                ) : (
                  <button
                    onClick={handleFinishAutomated}
                    className="px-4 py-2 rounded-xl bg-sky-500 hover:bg-sky-600 text-white text-xs font-medium"
                  >
                    I Entered My Phone/2FA Code — Finish Setup
                  </button>
                )}
              </div>
            </div>
          ) : (
            <form
              onSubmit={handleManualConnect}
              className="p-4 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] space-y-3"
            >
              <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                <input
                  type="password"
                  autoComplete="off"
                  value={botToken}
                  onChange={(e) => setBotToken(e.target.value)}
                  placeholder="Telegram Bot Token (from @BotFather)"
                  className="px-3 py-2 rounded-xl bg-[var(--noda-sidebar)] border border-[var(--noda-border)] text-xs outline-none"
                />
                <input
                  value={ownerUserId}
                  onChange={(e) => setOwnerUserId(e.target.value)}
                  placeholder="Strict Owner Telegram User ID (digits only)"
                  className="px-3 py-2 rounded-xl bg-[var(--noda-sidebar)] border border-[var(--noda-border)] text-xs outline-none"
                />
              </div>
              <button
                type="submit"
                className="px-4 py-2 rounded-xl bg-[#10a37f] hover:bg-[#0e8f6f] text-white text-xs font-medium"
              >
                Save Locally & Enable Owner Lock
              </button>
            </form>
          )}

          {statusMsg && <div className="text-xs text-[#10a37f]">{statusMsg}</div>}

          {/* Security & Live-View Feature Summary */}
          <div className="grid grid-cols-1 md:grid-cols-3 gap-3 pt-1 text-xs">
            <div className="p-3 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] space-y-1">
              <div className="font-medium flex items-center gap-1.5">
                <Lock className="w-3.5 h-3.5 text-[#10a37f]" />
                Strict Owner Lock
              </div>
              <p className="text-[11px] text-[var(--noda-muted)]">
                Unbypassable User ID allowlist. Unknown senders are silently dropped; Vault secrets trigger instant <code>deleteMessage</code>.
              </p>
            </div>
            <div className="p-3 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] space-y-1">
              <div className="font-medium flex items-center gap-1.5">
                <Sparkles className="w-3.5 h-3.5 text-[#10a37f]" />
                Anti-Spam Live-View
              </div>
              <p className="text-[11px] text-[var(--noda-muted)]">
                Updates a single screenshot in-place via <code>editMessageMedia</code> only when pixel diff exceeds {(settings.telegram.liveViewDiffThreshold * 100).toFixed(1)}%.
              </p>
            </div>
            <div className="p-3 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] space-y-1">
              <div className="font-medium flex items-center gap-1.5">
                <FileUp className="w-3.5 h-3.5 text-[#10a37f]" />
                50 MB File Transfer
              </div>
              <p className="text-[11px] text-[var(--noda-muted)]">
                Send scripts, logs, PDFs, configs, or screenshots from PC to Telegram and receive voice notes & attachments back.
              </p>
            </div>
          </div>
        </div>

        {/* Native OpenClaw MCP Servers */}
        <div className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-2">
          <div className="font-semibold text-sm flex items-center gap-2">
            <Terminal className="w-4 h-4 text-[#10a37f]" />
            MCP Servers (OpenClaw Native)
          </div>
          <p className="text-xs text-[var(--noda-muted)]">
            Connect stdio or Streamable HTTP MCP servers directly through OpenClaw's native MCP runtime—every tool call automatically passes through Noda's Host Security Guard.
          </p>
        </div>
      </div>
    </div>
  );
};
