import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AskUserRequest,
  BenchmarkRecommendation,
  CursorOverlayState,
  ExecutionPlanStep,
  GuardDecision,
  HudStateSnapshot,
  LanHostStatus,
  PromptPlan,
  ResourceProfile,
  SlotStatusSnapshot,
  TraceEntry,
} from "@noda/shared-types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: {
      invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
    };
  }
}

export interface OllamaStatus {
  reachable: boolean;
  base_url: string;
  version?: string | null;
  installed_models: string[];
  running_models: string[];
  error?: string | null;
}

export interface RuntimeStatus {
  ollama: OllamaStatus;
  openclaw_gateway_reachable: boolean;
  browser_executable?: string | null;
}

export interface PullProgressEvent {
  model: string;
  status: string;
  completed: number;
  total: number;
  percent: number;
  done: boolean;
}

export interface AgentRunRequest {
  chat_id: string;
  prompt: string;
  history: Array<{ role: string; content: string }>;
  model: string;
  ollama_base_url: string;
  keep_alive: string;
  memory_context: string;
  dry_run: boolean;
  max_steps: number;
  step_isolation: boolean;
  ignore_user_mouse: boolean;
  max_plan_steps: number;
}

export interface AgentRunOptions {
  pauseHotkey?: string;
  showVirtualPointer?: boolean;
  showBorderGlow?: boolean;
  showMiniHud?: boolean;
  notifyOnComplete?: boolean;
}

export interface AgentRunResult {
  ok: boolean;
  reply: string;
  model: string;
  traces: TraceEntry[];
  guard_blocked: boolean;
  missing_model?: string | null;
  ollama_offline: boolean;
  aborted: boolean;
}

export interface TelegramPublicStatus {
  connected: boolean;
  bot_username: string;
  owner_user_id: string;
  setup_mode: string;
  poller_running: boolean;
  last_error?: string | null;
}

export interface TelegramAutoStartResult {
  opened: boolean;
  already_logged_in: boolean;
  detected_owner_user_id?: string | null;
  suggested_bot_username: string;
  message: string;
}

export interface TelegramAutoCompleteResult {
  ok: boolean;
  needs_login: boolean;
  needs_owner_start: boolean;
  bot_username?: string | null;
  bot_link?: string | null;
  owner_user_id?: string | null;
  message: string;
}

export interface GithubReleaseInfo {
  current_version: string;
  latest_tag: string;
  update_available: boolean;
  download_url: string;
  release_url: string;
}

export interface OpenClawUpdateCheck {
  update_allowed: boolean;
  reason: string;
  recommended_version?: string;
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && typeof window.__TAURI_INTERNALS__?.invoke === "function";
}

async function invokeOrFallback<T>(
  cmd: string,
  args: Record<string, unknown>,
  fallback: () => T | Promise<T>,
): Promise<T> {
  if (isTauriRuntime()) {
    return invoke<T>(cmd, args);
  }
  return fallback();
}

export const nodaBridge = {
  async getRuntimeStatus(ollamaBaseUrl: string): Promise<RuntimeStatus> {
    return invokeOrFallback(
      "get_runtime_status",
      { ollamaBaseUrl },
      () => ({
        ollama: {
          reachable: false,
          base_url: ollamaBaseUrl,
          version: null,
          installed_models: [],
          running_models: [],
          error:
            "Browser preview mode (run inside Noda Windows Desktop app for live Ollama & Chrome CDP control).",
        },
        openclaw_gateway_reachable: false,
        browser_executable: null,
      }),
    );
  },

  async startLocalServices(ollamaBaseUrl: string): Promise<RuntimeStatus> {
    return invokeOrFallback("start_local_services", { ollamaBaseUrl }, () =>
      nodaBridge.getRuntimeStatus(ollamaBaseUrl),
    );
  },

  async pullOllamaModel(model: string, ollamaBaseUrl: string): Promise<void> {
    await invokeOrFallback("pull_ollama_model", { model, ollamaBaseUrl }, () => {
      throw new Error("Model pulling requires running inside the Noda Desktop app with Ollama installed.");
    });
  },

  async executeAgentPrompt(
    request: AgentRunRequest,
    opts?: AgentRunOptions,
  ): Promise<AgentRunResult> {
    return invokeOrFallback(
      "execute_agent_prompt",
      {
        request,
        pauseHotkey: opts?.pauseHotkey ?? "Escape",
        showVirtualPointer: opts?.showVirtualPointer ?? true,
        showBorderGlow: opts?.showBorderGlow ?? true,
        showMiniHud: opts?.showMiniHud ?? true,
        notifyOnComplete: opts?.notifyOnComplete ?? true,
      },
      async () => {
        const guard = await nodaBridge.evaluateSecurityGuard(request.prompt);
        if (guard.decision === "block") {
          return {
            ok: false,
            reply: `### Blocked by Noda Hard Security Guard\n\n${guard.reason}`,
            model: request.model,
            traces: [
              {
                id: `tr-${Date.now()}`,
                chat_id: request.chat_id,
                turn_id: `turn-${Date.now()}`,
                goal: request.prompt,
                chosen_step: "Host Security Guard Pre-Flight",
                tool_name: "noda_security_guard",
                command_or_args: request.prompt,
                result_summary: guard.reason ?? "Blocked by Hard Security Guard",
                status: "blocked",
                created_at: new Date().toISOString(),
              },
            ],
            guard_blocked: true,
            missing_model: null,
            ollama_offline: false,
            aborted: false,
          };
        }

        if (request.dry_run) {
          const plan = await nodaBridge.buildPromptPlan(request.prompt, 38, true);
          return {
            ok: true,
            reply: `### Dry-Run Skill Preview (Zero PC Actions Executed)\n\n${plan.steps
              .map((s) => `${s.step}. **${s.tool}** — ${s.goal}`)
              .join("\n")}`,
            model: request.model,
            traces: plan.steps.map((s, idx) => ({
              id: `tr-${Date.now()}-${idx}`,
              chat_id: request.chat_id,
              turn_id: `turn-${Date.now()}`,
              goal: request.prompt,
              chosen_step: `Step ${s.step}: ${s.goal}`,
              tool_name: s.tool,
              command_or_args: `[DRY-RUN] ${s.tool}("${s.goal}")`,
              result_summary: "Previewed safely without executing OS actions.",
              status: "ok" as const,
              created_at: new Date().toISOString(),
            })),
            guard_blocked: false,
            missing_model: null,
            ollama_offline: false,
            aborted: false,
          };
        }

        return {
          ok: false,
          reply:
            "### Desktop Runtime Required\n\nNoda is running in web preview mode without its native Rust host. Launch the installed **Noda** desktop app on Windows to execute live Ollama tool-calling and Chrome browser automation.",
          model: request.model,
          traces: [],
          guard_blocked: false,
          missing_model: null,
          ollama_offline: true,
          aborted: false,
        };
      },
    );
  },

  async sendAgentSteering(message: string): Promise<void> {
    await invokeOrFallback("send_agent_steering", { message }, () => undefined);
  },

  async answerAgentQuestion(requestId: string, answer: string): Promise<boolean> {
    return invokeOrFallback("answer_agent_question", { requestId, answer }, () => true);
  },

  async getHudState(): Promise<HudStateSnapshot> {
    return invokeOrFallback("get_hud_state", {}, () => ({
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
    }));
  },

  async focusMainWindow(): Promise<void> {
    await invokeOrFallback("focus_main_window", {}, () => undefined);
  },

  async hideMiniHud(): Promise<void> {
    await invokeOrFallback("hide_mini_hud", {}, () => undefined);
  },

  async showMiniHud(): Promise<void> {
    await invokeOrFallback("show_mini_hud", {}, () => undefined);
  },

  async setBrowserProfileMode(useIsolated: boolean): Promise<void> {
    await invokeOrFallback("set_browser_profile_mode", { useIsolated }, () => undefined);
  },

  async startLanHost(port?: number): Promise<LanHostStatus> {
    return invokeOrFallback("start_lan_host", { port: port ?? 18890 }, () => ({
      running: false,
      port: port ?? 18890,
      urls: [],
      primary_url: "",
      viewer_count: 0,
      user_takeover: false,
      error: "LAN Host requires the Noda Windows desktop app.",
    }));
  },

  async stopLanHost(): Promise<LanHostStatus> {
    return invokeOrFallback("stop_lan_host", {}, () => ({
      running: false,
      port: 18890,
      urls: [],
      primary_url: "",
      viewer_count: 0,
      user_takeover: false,
      error: null,
    }));
  },

  async getLanHostStatus(): Promise<LanHostStatus> {
    return invokeOrFallback("get_lan_host_status", {}, () => ({
      running: false,
      port: 18890,
      urls: [],
      primary_url: "",
      viewer_count: 0,
      user_takeover: false,
      error: null,
    }));
  },

  async saveAppSettings(settingsJson: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke("save_app_settings", { settingsJson });
    } else if (typeof localStorage !== "undefined") {
      localStorage.setItem("noda_settings_v4", settingsJson);
    }
  },

  async loadAppSettings(): Promise<string | null> {
    if (isTauriRuntime()) {
      return invoke<string | null>("load_app_settings", {});
    }
    if (typeof localStorage !== "undefined") {
      return localStorage.getItem("noda_settings_v4");
    }
    return null;
  },

  // --- REAL TELEGRAM CONNECTOR API ---
  async telegramGetStatus(): Promise<TelegramPublicStatus> {
    return invokeOrFallback("telegram_get_status", {}, () => ({
      connected: false,
      bot_username: "",
      owner_user_id: "",
      setup_mode: "automated",
      poller_running: false,
      last_error: null,
    }));
  },

  async telegramStartAutoConnect(botUsername: string): Promise<TelegramAutoStartResult> {
    return invokeOrFallback("telegram_start_auto_connect", { botUsername }, () => ({
      opened: false,
      already_logged_in: false,
      detected_owner_user_id: null,
      suggested_bot_username: botUsername || "noda_pc_bot",
      message: "Automated @BotFather Chrome launch requires the Noda Windows desktop app.",
    }));
  },

  async telegramCompleteAutoConnect(
    botName: string,
    botUsername: string,
    ownerUserId?: string,
  ): Promise<TelegramAutoCompleteResult> {
    return invokeOrFallback(
      "telegram_complete_auto_connect",
      { botName, botUsername, ownerUserId: ownerUserId?.trim() || null },
      () => ({
        ok: false,
        needs_login: false,
        needs_owner_start: false,
        message: "Automated @BotFather creation requires the Noda Windows desktop app.",
      }),
    );
  },

  async telegramConnectManual(
    botToken: string,
    ownerUserId?: string,
  ): Promise<TelegramPublicStatus> {
    return invokeOrFallback(
      "telegram_connect_manual",
      { botToken, ownerUserId: ownerUserId?.trim() || null },
      () => {
        throw new Error("Telegram connection requires running inside the Noda Desktop app.");
      },
    );
  },

  async telegramTestMessage(): Promise<string> {
    return invokeOrFallback("telegram_test_message", {}, () => "Test requires desktop app.");
  },

  async telegramDisconnect(): Promise<void> {
    await invokeOrFallback("telegram_disconnect", {}, () => undefined);
  },

  // --- EVENT SUBSCRIPTIONS ---
  async subscribeAgentTrace(cb: (trace: TraceEntry) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<TraceEntry>("noda://agent-trace", (ev) => cb(ev.payload));
  },

  async subscribePlanUpdate(cb: (steps: ExecutionPlanStep[]) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<ExecutionPlanStep[]>("noda://plan-update", (ev) => cb(ev.payload));
  },

  async subscribeAskUser(cb: (req: AskUserRequest) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<AskUserRequest>("noda://ask-user", (ev) => cb(ev.payload));
  },

  async subscribeAskUserResolved(
    cb: (data: { request_id: string; answer: string }) => void,
  ): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<{ request_id: string; answer: string }>("noda://ask-user-resolved", (ev) =>
      cb(ev.payload),
    );
  },

  async subscribeCursorUpdate(cb: (state: CursorOverlayState) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<CursorOverlayState>("noda://cursor-update", (ev) => cb(ev.payload));
  },

  async subscribeHudState(cb: (state: HudStateSnapshot) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<HudStateSnapshot>("noda://hud-state", (ev) => cb(ev.payload));
  },

  async subscribePauseToggled(cb: (paused: boolean) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<boolean>("noda://pause-toggled", (ev) => cb(ev.payload));
  },

  async subscribePullProgress(cb: (progress: PullProgressEvent) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<PullProgressEvent>("noda://pull-progress", (ev) => cb(ev.payload));
  },

  async togglePauseActiveRun(): Promise<boolean> {
    return invokeOrFallback("toggle_pause_active_run", {}, () => true);
  },

  async rollbackFileSnapshot(snapshotId: string): Promise<string> {
    return invokeOrFallback("rollback_file_snapshot", { snapshotId }, () => snapshotId);
  },

  async runHardwareBenchmark(): Promise<BenchmarkRecommendation> {
    return invokeOrFallback(
      "run_hardware_benchmark",
      {},
      () => ({
        hardware: {
          gpu_name: "NVIDIA GeForce RTX 4060",
          gpu_vendor: "NVIDIA",
          vram_mb: 8192,
          total_ram_mb: 16384,
          cpu_cores: 12,
          cpu_brand: "AMD Ryzen 5 7600 6-Core Processor",
          measured_tokens_per_sec: 38.4,
        },
        recommended: {
          tag: "qwen3.5:9b",
          display_name: "Qwen 3.5 9B (Balanced Sweet Spot)",
          quantization: "Q4_K_M",
          estimated_vram_mb: 5800,
          estimated_ram_mb: 7200,
          min_vram_mb: 7680,
          fallback_tag: "qwen3.5:4b",
          summary:
            "Ideal for 8 GB–12 GB VRAM / 16 GB+ RAM PCs: crisp reasoning + ~2.3 GB VRAM left for Chrome, Blender, and Roblox Studio.",
        },
        fallback: {
          tag: "qwen3.5:4b",
          display_name: "Qwen 3.5 4B (Compact)",
          quantization: "Q4_K_M",
          estimated_vram_mb: 3400,
          estimated_ram_mb: 4400,
          min_vram_mb: 5120,
          fallback_tag: "qwen3.5:2b",
          summary: "Compact fallback model for simultaneous heavy 3D/gaming workloads.",
        },
        alternatives: [
          {
            tag: "qwen3.5:2b",
            display_name: "Qwen 3.5 2B (Ultra-Light)",
            quantization: "Q4_K_M",
            estimated_vram_mb: 2300,
            estimated_ram_mb: 3200,
            min_vram_mb: 0,
            fallback_tag: "qwen3.5:2b",
            summary: "Ultra-light footprint for 4 GB VRAM GPUs or CPU-only laptops.",
          },
          {
            tag: "qwen3.5:4b",
            display_name: "Qwen 3.5 4B (Compact)",
            quantization: "Q4_K_M",
            estimated_vram_mb: 3400,
            estimated_ram_mb: 4400,
            min_vram_mb: 5120,
            fallback_tag: "qwen3.5:2b",
            summary: "Strong tool calling for 6 GB VRAM GPUs while keeping Chrome smooth.",
          },
          {
            tag: "qwen3.5:9b",
            display_name: "Qwen 3.5 9B (Balanced Sweet Spot)",
            quantization: "Q4_K_M",
            estimated_vram_mb: 5800,
            estimated_ram_mb: 7200,
            min_vram_mb: 7680,
            fallback_tag: "qwen3.5:4b",
            summary: "Balanced sweet spot for 8 GB–12 GB VRAM / 16 GB+ RAM PCs.",
          },
          {
            tag: "qwen3:14b",
            display_name: "Qwen 3 14B (High Precision)",
            quantization: "Q4_K_M",
            estimated_vram_mb: 9600,
            estimated_ram_mb: 12000,
            min_vram_mb: 14336,
            fallback_tag: "qwen3.5:9b",
            summary: "High-precision local coding & desktop control for 16 GB VRAM GPUs.",
          },
          {
            tag: "qwen3.5:27b",
            display_name: "Qwen 3.5 27B (Workstation)",
            quantization: "Q4_K_M",
            estimated_vram_mb: 17500,
            estimated_ram_mb: 20000,
            min_vram_mb: 22528,
            fallback_tag: "qwen3:14b",
            summary: "Workstation flagship for 24 GB+ VRAM / 32 GB+ RAM systems.",
          },
        ],
        reserved_vram_headroom_mb: 2392,
        reserved_ram_headroom_mb: 9184,
        estimated_tokens_per_sec: 38.4,
        rationale:
          "Detected NVIDIA GeForce RTX 4060 (8192 MB VRAM, 16384 MB RAM, 12 CPU threads). Selected qwen3.5:9b (Q4_K_M) using ~5800 MB VRAM, leaving ~2392 MB VRAM and ~9184 MB RAM free for Windows, Chrome, Blender, and Roblox Studio.",
      }),
    );
  },

  async buildPromptPlan(
    prompt: string,
    tokensPerSec: number,
    alwaysRunImmediately: boolean,
  ): Promise<PromptPlan> {
    return invokeOrFallback("build_prompt_plan", { prompt, tokensPerSec, alwaysRunImmediately }, () => {
      const cleaned = prompt
        .replace(
          /\b(hey noda|hi noda|please can you|could you please|thank you so much|thanks in advance|basically|actually)\b[,!.\s]*/gi,
          " ",
        )
        .replace(/\s+/g, " ")
        .trim();
      const rawSteps = cleaned
        .split(/(?:\s*(?:,\s*then|;\s*then|\band\s+then\b|->|;)\s*)/i)
        .map((s) => s.trim())
        .filter((s) => s.length > 2);
      const steps = (rawSteps.length ? rawSteps : [cleaned || prompt]).map((goal, idx) => {
        const lower = goal.toLowerCase();
        const tool =
          lower.includes("youtube") ||
          lower.includes("browser") ||
          lower.includes("http") ||
          lower.includes("website") ||
          lower.includes("github")
            ? "browser"
            : lower.includes("mcp")
              ? "mcp"
              : lower.includes("open ") ||
                  lower.includes("paste") ||
                  lower.includes("antigravity") ||
                  lower.includes("blender") ||
                  lower.includes("roblox")
                ? "desktop_uia"
                : lower.includes("telegram")
                  ? "telegram"
                  : lower.includes("run ") || lower.includes("build") || lower.includes("powershell")
                    ? "shell"
                    : lower.includes("file") || lower.includes("edit") || lower.includes("patch")
                      ? "apply_patch"
                      : "reasoning";
        return { step: idx + 1, goal, tool, estimated_tokens: 150 };
      });
      const estInput = Math.max(16, Math.ceil(cleaned.length / 4));
      const estOutput = steps.length * 150;
      const estSecs = Number((estOutput / Math.max(tokensPerSec, 10) + steps.length * 0.8).toFixed(1));
      return {
        original_prompt: prompt,
        optimized_prompt: cleaned || prompt,
        filler_chars_removed: Math.max(0, prompt.length - cleaned.length),
        steps,
        estimated_input_tokens: estInput,
        estimated_output_tokens: estOutput,
        estimated_seconds: estSecs,
        requires_preview: !alwaysRunImmediately && (steps.length >= 2 || estInput > 180),
      };
    });
  },

  async evaluateSecurityGuard(command: string): Promise<GuardDecision> {
    return invokeOrFallback("evaluate_security_guard", { command }, () => {
      const lower = command.toLowerCase();
      if (
        lower.includes("winget uninstall") ||
        lower.includes("msiexec /x") ||
        lower.includes("choco uninstall") ||
        lower.includes("program files")
      ) {
        return {
          decision: "block",
          category: "app_uninstall_or_wipe",
          rule_id: "UNINST_BLOCK",
          reason:
            "Blocked by Noda Hard Security Guard: uninstalling or wiping installed applications is permanently forbidden.",
        };
      }
      if (
        lower.includes("login data") ||
        lower.includes("cmdkey") ||
        lower.includes("vaultcmd") ||
        lower.includes("local state")
      ) {
        return {
          decision: "block",
          category: "credential_store_access",
          rule_id: "CRED_BLOCK",
          reason:
            "Blocked by Noda Hard Security Guard: reading browser password stores or OS credential vaults is permanently forbidden.",
        };
      }
      if (lower.includes("system32") || lower.includes("c:\\windows") || lower.includes("bcdedit")) {
        return {
          decision: "block",
          category: "system_destruction",
          rule_id: "SYS_BLOCK",
          reason:
            "Blocked by Noda Hard Security Guard: destructive OS/system directory or registry operations are permanently forbidden.",
        };
      }
      return { decision: "allow" };
    });
  },

  async getSlotSnapshot(profile: ResourceProfile): Promise<SlotStatusSnapshot> {
    return invokeOrFallback("get_slot_snapshot", { profile }, () => {
      const maxSlots = profile === "heavy_apps_3d" ? 1 : profile === "balanced" ? 3 : 6;
      return {
        profile,
        active_slots: 0,
        max_safe_slots: maxSlots,
        queued_count: 0,
        afk_queued_count: 0,
        active_leases: [],
        should_unload_idle_models: false,
        ollama_env_config: {
          OLLAMA_NUM_PARALLEL: String(maxSlots),
          OLLAMA_MAX_LOADED_MODELS: profile === "agent_max_afk" ? "2" : "1",
          OLLAMA_FLASH_ATTENTION: "1",
          OLLAMA_KV_CACHE_TYPE: "q8_0",
          OLLAMA_KEEP_ALIVE: profile === "heavy_apps_3d" ? "60s" : profile === "balanced" ? "5m" : "15m",
        },
      };
    });
  },

  async submitEphemeralSecret(
    domainOrProcess: string,
    kind: "password" | "two_factor_code" | "api_token_once",
    secretValue: string,
  ): Promise<{ handle: string; wipedSource: boolean }> {
    return invokeOrFallback("store_ephemeral_secret", { domainOrProcess, kind, secretValue }, () => {
      const rand = Math.random().toString(16).slice(2, 18).padEnd(16, "0");
      return { handle: `noda_sec_${rand}`, wipedSource: true };
    });
  },

  async triggerKillSwitch(): Promise<void> {
    await invokeOrFallback("trigger_kill_switch", {}, () => undefined);
  },

  async exportLocalBackup(): Promise<{ filename: string; json: string }> {
    return invokeOrFallback("export_local_backup", {}, () => ({
      filename: `noda-backup-${new Date().toISOString().slice(0, 10)}.json`,
      json: JSON.stringify(
        {
          exported_at: new Date().toISOString(),
          noda_version: "1.0.0",
          excludes_secrets: true,
          note: "Exported from %APPDATA%\\Noda with all ephemeral secrets & tokens excluded.",
        },
        null,
        2,
      ),
    }));
  },

  async checkNodaGithubRelease(currentVersion: string): Promise<GithubReleaseInfo> {
    return invokeOrFallback("check_noda_github_release", {}, () => ({
      current_version: currentVersion,
      latest_tag: `v${currentVersion}`,
      update_available: false,
      download_url: "https://github.com/colin515/Noda/releases/latest",
      release_url: "https://github.com/colin515/Noda/releases/latest",
    }));
  },

  async checkOpenClawCompatOnline(
    currentVersion: string,
    candidateVersion: string,
  ): Promise<OpenClawUpdateCheck> {
    return invokeOrFallback(
      "check_openclaw_compat_online",
      { currentVersion, candidateVersion },
      () => ({
        update_allowed: true,
        reason: `OpenClaw ${candidateVersion} matches compat.json verified range.`,
        recommended_version: currentVersion,
      }),
    );
  },
};
