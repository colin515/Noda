import React, { useEffect, useState } from "react";
import type { LanHostStatus } from "@noda/shared-types";
import {
  CheckCircle2,
  ExternalLink,
  FileUp,
  Loader2,
  Lock,
  Plus,
  Send,
  Sparkles,
  Terminal,
  Unplug,
  Wifi,
} from "lucide-react";
import { useNodaStore } from "../stores/nodaStore";
import { nodaBridge } from "../lib/nodaBridge";

const TELEGRAM_CMD_CHIPS = [
  "/help",
  "/stop",
  "/pause",
  "/resume",
  "/info",
  "/status",
  "/screenshot",
  "/liveview on|off",
  "/host",
  "/steer",
  "/model",
  "/profile",
  "/memory",
  "/chrome",
  "/hud",
  "/sendfile",
];

export const ConnectorsView: React.FC = () => {
  const { settings, connectTelegram } = useNodaStore();
  const [setupMode, setSetupMode] = useState<"manual" | "automated">("automated");
  const [botName, setBotName] = useState("Noda PC Agent");
  const [botToken, setBotToken] = useState("");
  const [ownerUserId, setOwnerUserId] = useState(settings.telegram.ownerUserId);
  const [botUsername, setBotUsername] = useState(settings.telegram.botUsername || "noda_pc_bot");
  const [autoStep, setAutoStep] = useState<"idle" | "login_pause" | "needs_owner_start" | "done">(
    "idle",
  );
  const [botLink, setBotLink] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [pollerRunning, setPollerRunning] = useState(false);
  const [statusMsg, setStatusMsg] = useState("");
  const [statusError, setStatusError] = useState("");
  const [lanStatus, setLanStatus] = useState<LanHostStatus>({
    running: false,
    port: 18890,
    urls: [],
    primary_url: "",
    viewer_count: 0,
    user_takeover: false,
    error: null,
  });

  useEffect(() => {
    void nodaBridge.telegramGetStatus().then((st) => {
      setPollerRunning(st.poller_running);
      if (st.connected) {
        connectTelegram({
          connected: true,
          botUsername: st.bot_username,
          ownerUserId: st.owner_user_id,
          setupMode: st.setup_mode === "manual" ? "manual" : "automated",
        });
        setBotUsername(st.bot_username);
        setOwnerUserId(st.owner_user_id);
        if (!st.owner_user_id) {
          setAutoStep("needs_owner_start");
          setBotLink(`https://t.me/${st.bot_username}`);
        }
      }
      if (st.last_error) {
        setStatusError(st.last_error);
      }
    });
    void nodaBridge.getLanHostStatus().then((s) => setLanStatus(s));
  }, [connectTelegram]);

  const handleManualConnect = async (e: React.FormEvent) => {
    e.preventDefault();
    setStatusError("");
    setStatusMsg("");
    if (!botToken.includes(":")) {
      setStatusError("Enter a valid BotFather token (digits:secret).");
      return;
    }
    setBusy(true);
    try {
      const st = await nodaBridge.telegramConnectManual(
        botToken.trim(),
        ownerUserId.trim() || undefined,
      );
      setBotToken("");
      setPollerRunning(st.poller_running);
      connectTelegram({
        connected: st.connected,
        botUsername: st.bot_username,
        ownerUserId: st.owner_user_id,
        setupMode: "manual",
      });
      setBotUsername(st.bot_username);
      setOwnerUserId(st.owner_user_id);
      if (!st.owner_user_id) {
        setBotLink(`https://t.me/${st.bot_username}`);
        setAutoStep("needs_owner_start");
        setStatusMsg(
          `Verified @${st.bot_username}! Tap START in https://t.me/${st.bot_username} once, then enter your numeric User ID or click Connect again to auto-detect.`,
        );
      } else {
        setStatusMsg(
          `Connected @${st.bot_username} and locked exclusively to Telegram ID ${st.owner_user_id}! Saved permanently in %APPDATA%\\Noda (never wiped by updates).`,
        );
      }
    } catch (err) {
      setStatusError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleStartAutomated = async () => {
    setBusy(true);
    setStatusError("");
    setStatusMsg("Opening your real Google Chrome to Telegram Web (@BotFather)...");
    try {
      const res = await nodaBridge.telegramStartAutoConnect(botUsername);
      if (res.suggested_bot_username) setBotUsername(res.suggested_bot_username);
      if (res.detected_owner_user_id && !ownerUserId.trim()) {
        setOwnerUserId(res.detected_owner_user_id);
      }
      if (res.opened) {
        setAutoStep("login_pause");
      }
      setStatusMsg(res.message);
    } catch (err) {
      setStatusError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleFinishAutomated = async () => {
    setBusy(true);
    setStatusError("");
    setStatusMsg("Automating @BotFather /newbot in Chrome and verifying your token...");
    try {
      const res = await nodaBridge.telegramCompleteAutoConnect(
        botName.trim() || "Noda PC Agent",
        botUsername.trim() || "noda_pc_bot",
        ownerUserId.trim() || undefined,
      );
      if (!res.ok) {
        setStatusError(res.message);
        if (res.needs_login) setAutoStep("login_pause");
        return;
      }
      if (res.bot_username) setBotUsername(res.bot_username);
      if (res.owner_user_id) setOwnerUserId(res.owner_user_id);
      if (res.bot_link) setBotLink(res.bot_link);

      connectTelegram({
        connected: true,
        botUsername: res.bot_username ?? botUsername,
        ownerUserId: res.owner_user_id ?? ownerUserId,
        setupMode: "automated",
      });

      if (res.needs_owner_start) {
        setAutoStep("needs_owner_start");
        setStatusMsg(res.message);
      } else {
        setAutoStep("done");
        setPollerRunning(true);
        setStatusMsg(res.message);
      }
    } catch (err) {
      setStatusError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleTestMessage = async () => {
    setBusy(true);
    setStatusError("");
    try {
      const msg = await nodaBridge.telegramTestMessage();
      setStatusMsg(msg);
    } catch (err) {
      setStatusError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDisconnect = async () => {
    setBusy(true);
    setStatusError("");
    try {
      await nodaBridge.telegramDisconnect();
      setPollerRunning(false);
      setAutoStep("idle");
      connectTelegram({
        connected: false,
        botUsername: "",
        ownerUserId: "",
      });
      setStatusMsg("Telegram disconnected and local token deleted.");
    } catch (err) {
      setStatusError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleToggleLanHost = async () => {
    setStatusError("");
    try {
      const next = lanStatus.running
        ? await nodaBridge.stopLanHost()
        : await nodaBridge.startLanHost(18890);
      setLanStatus(next);
    } catch (err) {
      setStatusError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="flex-1 overflow-y-auto p-6">
      <div className="max-w-4xl mx-auto space-y-6">
        <div>
          <h1 className="text-xl font-semibold">Connectors</h1>
          <p className="text-sm text-[var(--noda-muted)] mt-1">
            Connect your own local Telegram Bot (strictly preserved across all updates in <code>%APPDATA%\Noda</code>) and zero-password WLAN Live-View.
          </p>
        </div>

        {/* Telegram Connector Card */}
        <div className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-3">
              <div className="w-10 h-10 rounded-xl bg-sky-500/15 text-sky-400 flex items-center justify-center">
                <Send className="w-5 h-5" />
              </div>
              <div>
                <div className="font-semibold text-sm flex flex-wrap items-center gap-2">
                  Telegram Remote Control &amp; Anti-Spam Live-View
                  {settings.telegram.connected && (
                    <span className="inline-flex items-center gap-1 text-[11px] px-2 py-0.5 rounded-full bg-[#10a37f]/20 text-[#10a37f]">
                      <CheckCircle2 className="w-3 h-3" />
                      Connected {settings.telegram.botUsername ? `(@${settings.telegram.botUsername})` : ""}
                      {pollerRunning ? " · Live" : ""}
                    </span>
                  )}
                </div>
                <div className="text-xs text-[var(--noda-muted)]">
                  Non-blocking command suite · In-place Live-View (<code>editMessageMedia</code>) · Press <code>Esc</code> on PC to abort remote runs.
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
                Automated &quot;Do It For Me&quot; @BotFather Setup (Uses Your Real Chrome)
              </div>
              <p className="text-xs text-[var(--noda-muted)]">
                Step 1 opens <strong>your real private Google Chrome</strong> directly to Telegram Web (<code>@BotFather</code>). Sign in if needed. Step 2 automatically sends <code>/newbot</code>, creates your bot, extracts &amp; verifies the token via Telegram&apos;s API, and registers all slash commands.
              </p>
              <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
                <input
                  value={botName}
                  onChange={(e) => setBotName(e.target.value)}
                  placeholder="Bot display name (e.g. Noda PC)"
                  className="px-3 py-2 rounded-xl bg-[var(--noda-sidebar)] border border-[var(--noda-border)] text-xs outline-none"
                />
                <input
                  value={botUsername}
                  onChange={(e) => setBotUsername(e.target.value)}
                  placeholder="Bot username (ends in _bot)"
                  className="px-3 py-2 rounded-xl bg-[var(--noda-sidebar)] border border-[var(--noda-border)] text-xs outline-none"
                />
                <input
                  value={ownerUserId}
                  onChange={(e) => setOwnerUserId(e.target.value)}
                  placeholder="Owner User ID (auto-detected if blank)"
                  className="px-3 py-2 rounded-xl bg-[var(--noda-sidebar)] border border-[var(--noda-border)] text-xs outline-none"
                />
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <button
                  disabled={busy}
                  onClick={() => void handleStartAutomated()}
                  className="px-4 py-2 rounded-xl bg-[#10a37f] disabled:opacity-50 hover:bg-[#0e8f6f] text-white text-xs font-medium flex items-center gap-1.5"
                >
                  {busy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Plus className="w-3.5 h-3.5" />}
                  1. Launch Chrome to Telegram Web (@BotFather)
                </button>
                <button
                  disabled={busy}
                  onClick={() => void handleFinishAutomated()}
                  className={`px-4 py-2 rounded-xl text-white text-xs font-medium flex items-center gap-1.5 disabled:opacity-50 ${
                    autoStep === "login_pause"
                      ? "bg-sky-500 hover:bg-sky-600"
                      : "bg-[var(--noda-surface)] hover:bg-[var(--noda-surface-hover)] border border-[var(--noda-border)]"
                  }`}
                >
                  {busy && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                  2. Automate @BotFather &amp; Connect Now
                </button>
                {botLink && autoStep === "needs_owner_start" && (
                  <a
                    href={botLink}
                    target="_blank"
                    rel="noreferrer"
                    className="px-3 py-2 rounded-xl bg-sky-500/20 text-sky-300 text-xs font-medium inline-flex items-center gap-1"
                  >
                    Open {botLink} <ExternalLink className="w-3 h-3" />
                  </a>
                )}
              </div>
            </div>
          ) : (
            <form
              onSubmit={(e) => void handleManualConnect(e)}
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
                  placeholder="Owner Telegram User ID (blank = auto-detect from /start)"
                  className="px-3 py-2 rounded-xl bg-[var(--noda-sidebar)] border border-[var(--noda-border)] text-xs outline-none"
                />
              </div>
              <button
                type="submit"
                disabled={busy}
                className="px-4 py-2 rounded-xl bg-[#10a37f] disabled:opacity-50 hover:bg-[#0e8f6f] text-white text-xs font-medium flex items-center gap-1.5"
              >
                {busy && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                Verify Token &amp; Enable Owner Lock
              </button>
            </form>
          )}

          {settings.telegram.connected && (
            <div className="flex flex-wrap items-center gap-2 pt-1">
              <button
                disabled={busy}
                onClick={() => void handleTestMessage()}
                className="px-3.5 py-1.5 rounded-xl bg-sky-500/20 hover:bg-sky-500/30 text-sky-200 text-xs font-medium flex items-center gap-1.5"
              >
                <Send className="w-3.5 h-3.5" />
                Send Test Message
              </button>
              <button
                disabled={busy}
                onClick={() => void handleDisconnect()}
                className="px-3.5 py-1.5 rounded-xl border border-red-500/40 hover:bg-red-500/15 text-red-300 text-xs font-medium flex items-center gap-1.5"
              >
                <Unplug className="w-3.5 h-3.5" />
                Disconnect
              </button>
            </div>
          )}

          {statusMsg && <div className="text-xs text-[#10a37f]">{statusMsg}</div>}
          {statusError && (
            <div className="p-3 rounded-xl bg-red-500/15 border border-red-500/35 text-xs text-red-200">
              {statusError}
            </div>
          )}

          {/* Command chips */}
          <div className="space-y-1.5">
            <div className="text-[11px] font-medium text-[var(--noda-muted)]">
              Telegram Slash Commands (with fuzzy &quot;Did you mean?&quot; suggestions):
            </div>
            <div className="flex flex-wrap gap-1.5">
              {TELEGRAM_CMD_CHIPS.map((c) => (
                <code
                  key={c}
                  className="px-2 py-0.5 rounded-md bg-[var(--noda-bg)] border border-[var(--noda-border)] text-[10px] text-emerald-300"
                >
                  {c}
                </code>
              ))}
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-3 pt-1 text-xs">
            <div className="p-3 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] space-y-1">
              <div className="font-medium flex items-center gap-1.5">
                <Lock className="w-3.5 h-3.5 text-[#10a37f]" />
                Update-Safe Owner Lock
              </div>
              <p className="text-[11px] text-[var(--noda-muted)]">
                Stored strictly in <code>%APPDATA%\Noda\telegram.secret.json</code> — never overwritten by updates and excluded from backups.
              </p>
            </div>
            <div className="p-3 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] space-y-1">
              <div className="font-medium flex items-center gap-1.5">
                <Sparkles className="w-3.5 h-3.5 text-[#10a37f]" />
                Live-View + Esc Abort
              </div>
              <p className="text-[11px] text-[var(--noda-muted)]">
                Updates one screenshot in-place via <code>editMessageMedia</code> whenever the screen changes. Green border + <code>Esc</code> aborts instantly.
              </p>
            </div>
            <div className="p-3 rounded-xl bg-[var(--noda-bg)] border border-[var(--noda-border)] space-y-1">
              <div className="font-medium flex items-center gap-1.5">
                <FileUp className="w-3.5 h-3.5 text-[#10a37f]" />
                50 MB File Transfer
              </div>
              <p className="text-[11px] text-[var(--noda-muted)]">
                Send files from your PC to Telegram via <code>/sendfile &lt;path&gt;</code> (Hard Security Guard enforced).
              </p>
            </div>
          </div>
        </div>

        {/* Zero-Password WLAN Live-View Server (/host) */}
        <div className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-3">
              <div className="w-10 h-10 rounded-xl bg-emerald-500/15 text-emerald-400 flex items-center justify-center">
                <Wifi className="w-5 h-5" />
              </div>
              <div>
                <div className="font-semibold text-sm flex items-center gap-2">
                  WLAN Live-View &amp; Remote Control (<code>/host</code>)
                  {lanStatus.running && (
                    <span className="text-[11px] px-2 py-0.5 rounded-full bg-emerald-500/20 text-emerald-300">
                      Live · {lanStatus.viewer_count} viewer(s)
                    </span>
                  )}
                </div>
                <div className="text-xs text-[var(--noda-muted)]">
                  Zero-password local Wi-Fi web app for phones &amp; MacBooks with <strong>Take Over Control / Give Back Control</strong>.
                </div>
              </div>
            </div>
            <button
              onClick={() => void handleToggleLanHost()}
              className={`px-4 py-2 rounded-xl text-xs font-medium text-white transition ${
                lanStatus.running
                  ? "bg-red-600 hover:bg-red-700"
                  : "bg-[#10a37f] hover:bg-[#0e8f6f]"
              }`}
            >
              {lanStatus.running ? "Stop LAN Server" : "Start LAN Server"}
            </button>
          </div>
          {lanStatus.running && lanStatus.primary_url && (
            <div className="p-3 rounded-xl bg-[var(--noda-bg)] border border-emerald-400/35 flex flex-wrap items-center justify-between gap-2 text-xs">
              <span>
                Open on any phone or MacBook on your Wi-Fi:{" "}
                <a
                  href={lanStatus.primary_url}
                  target="_blank"
                  rel="noreferrer"
                  className="font-mono text-emerald-300 underline"
                >
                  {lanStatus.primary_url}
                </a>
              </span>
              {lanStatus.user_takeover && (
                <span className="px-2 py-0.5 rounded-full bg-amber-500/20 text-amber-300 font-medium">
                  Remote Takeover Active
                </span>
              )}
            </div>
          )}
        </div>

        {/* Native OpenClaw MCP Servers */}
        <div className="p-5 rounded-2xl border border-[var(--noda-border)] bg-[var(--noda-sidebar)] space-y-2">
          <div className="font-semibold text-sm flex items-center gap-2">
            <Terminal className="w-4 h-4 text-[#10a37f]" />
            MCP Servers (OpenClaw Native)
          </div>
          <p className="text-xs text-[var(--noda-muted)]">
            Connect stdio or Streamable HTTP MCP servers directly through OpenClaw&apos;s native MCP runtime—every tool call automatically passes through Noda&apos;s Host Security Guard.
          </p>
        </div>
      </div>
    </div>
  );
};
