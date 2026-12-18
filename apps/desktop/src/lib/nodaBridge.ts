import type {
  BenchmarkRecommendation,
  GuardDecision,
  PromptPlan,
  ResourceProfile,
  SlotStatusSnapshot,
} from "@noda/shared-types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: {
      invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
    };
  }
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
    return window.__TAURI_INTERNALS__!.invoke<T>(cmd, args);
  }
  return fallback();
}

export const nodaBridge = {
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
          estimated_vram_mb: 3100,
          estimated_ram_mb: 4200,
          min_vram_mb: 5120,
          fallback_tag: "qwen3.5:3b",
          summary: "Compact fallback model for simultaneous heavy 3D/gaming workloads.",
        },
        alternatives: [
          {
            tag: "qwen3.5:3b",
            display_name: "Qwen 3.5 3B (Ultra-Light)",
            quantization: "Q4_K_M",
            estimated_vram_mb: 2300,
            estimated_ram_mb: 3200,
            min_vram_mb: 0,
            fallback_tag: "qwen3.5:3b",
            summary: "Ultra-light footprint for 4 GB VRAM GPUs or CPU-only laptops.",
          },
          {
            tag: "qwen3.5:4b",
            display_name: "Qwen 3.5 4B (Compact)",
            quantization: "Q4_K_M",
            estimated_vram_mb: 3100,
            estimated_ram_mb: 4200,
            min_vram_mb: 5120,
            fallback_tag: "qwen3.5:3b",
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
            tag: "qwen3.5:14b",
            display_name: "Qwen 3.5 14B (High Precision)",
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
            fallback_tag: "qwen3.5:14b",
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
        const tool = lower.includes("mcp")
          ? "mcp"
          : lower.includes("open ") || lower.includes("paste") || lower.includes("antigravity") || lower.includes("blender") || lower.includes("roblox")
            ? "desktop_uia"
            : lower.includes("telegram")
              ? "telegram"
              : lower.includes("browser") || lower.includes("http") || lower.includes("github")
                ? "browser"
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
          noda_version: "0.1.0",
          excludes_secrets: true,
          note: "Exported from %APPDATA%\\Noda with all ephemeral secrets & tokens excluded.",
        },
        null,
        2,
      ),
    }));
  },
};
