import { create } from "zustand";
import type {
  BenchmarkRecommendation,
  CustomSkill,
  DotAgent,
  EphemeralSecretPrompt,
  MemoryItem,
  NodaSettings,
  PromptPlan,
  ResourceProfile,
  ScheduledAutomation,
  TraceEntry,
} from "@noda/shared-types";
import { nodaBridge } from "../lib/nodaBridge";

export type NavSection = "chat" | "dots" | "automations" | "skills" | "connectors" | "settings";

export interface ChatMessage {
  id: string;
  role: "user" | "assistant" | "system";
  content: string;
  createdAt: string;
  model?: string;
  traces?: TraceEntry[];
  rolledBackIds?: string[];
  guardBlocked?: boolean;
  isDryRun?: boolean;
}

export interface ChatThread {
  id: string;
  title: string;
  dotId?: string;
  updatedAt: string;
  messages: ChatMessage[];
}

export interface QueuedRun {
  id: string;
  chatId: string;
  prompt: string;
  mode: "queued" | "afk";
  model: string;
  createdAt: string;
}

export interface ActiveRunState {
  status: "idle" | "running" | "paused";
  chatId: string | null;
  currentGoal: string;
  currentStepLabel: string;
  activeSlots: number;
  maxSafeSlots: number;
  virtualCursorActive: boolean;
  miniHudOpen: boolean;
  miniChatMessages: Array<{ role: "user" | "agent"; text: string }>;
}

interface NodaStoreState {
  activeSection: NavSection;
  sidebarOpen: boolean;
  searchQuery: string;
  showOnboarding: boolean;
  benchmark: BenchmarkRecommendation | null;
  settings: NodaSettings;
  chats: ChatThread[];
  activeChatId: string;
  dots: DotAgent[];
  /** Ships EMPTY by default — zero pre-installed bloat skills. */
  skills: CustomSkill[];
  automations: ScheduledAutomation[];
  memoryItems: MemoryItem[];
  queuedRuns: QueuedRun[];
  pendingPlan: { chatId: string; plan: PromptPlan; isAfk: boolean } | null;
  slotBlockAlert: {
    prompt: string;
    reason: string;
    fallbackModel: string;
  } | null;
  vaultPrompt: EphemeralSecretPrompt | null;
  activeRun: ActiveRunState;
  updateBanner: {
    nodaUpdateAvailable: boolean;
    nodaLatestVersion: string;
    openClawCompatibleUpdate: string | null;
    openClawBlockedReason: string | null;
  };

  setSection: (section: NavSection) => void;
  toggleSidebar: () => void;
  setSearchQuery: (q: string) => void;
  completeOnboarding: (selectedModel?: string) => void;
  reopenOnboarding: () => void;
  runBenchmark: () => Promise<void>;
  updateSettings: (patch: Partial<NodaSettings>) => void;
  setResourceProfile: (profile: ResourceProfile) => void;
  newChat: (dotId?: string) => void;
  selectChat: (chatId: string) => void;
  submitPrompt: (rawPrompt: string, opts?: { runWhenAfk?: boolean; forceModel?: string; skipPreview?: boolean; dryRun?: boolean }) => Promise<void>;
  confirmPendingPlan: () => Promise<void>;
  cancelPendingPlan: () => void;
  resolveSlotBlock: (action: "queue" | "fallback" | "afk" | "dismiss") => Promise<void>;
  rollbackTraceSnapshot: (chatId: string, messageId: string, traceId: string) => void;
  createDot: (dot: Omit<DotAgent, "id" | "createdAt">) => void;
  deleteDot: (id: string) => void;
  createSkill: (skill: Omit<CustomSkill, "id" | "createdAt" | "updatedAt">) => void;
  deleteSkill: (id: string) => void;
  dryRunSkill: (skill: CustomSkill) => Promise<void>;
  createAutomation: (auto: Omit<ScheduledAutomation, "id">) => void;
  toggleAutomation: (id: string) => void;
  deleteAutomation: (id: string) => void;
  addMemory: (fact: string, tags?: string[]) => void;
  deleteMemory: (id: string) => void;
  pauseOrResumeActiveRun: () => void;
  abortActiveRun: () => Promise<void>;
  sendMiniHudSteering: (text: string) => void;
  requestDemoVaultPrompt: () => void;
  submitVaultSecret: (secret: string) => Promise<void>;
  dismissVaultPrompt: () => void;
  connectTelegram: (cfg: Partial<NodaSettings["telegram"]>) => void;
  restoreLastKnownGood: () => void;
  triggerSafeModeDemo: () => void;
}

const DEFAULT_CHAT_ID = "chat-welcome";

export const useNodaStore = create<NodaStoreState>((set, get) => ({
  activeSection: "chat",
  sidebarOpen: true,
  searchQuery: "",
  showOnboarding: false,
  benchmark: null,
  settings: {
    theme: "dark",
    activeModel: "qwen3.5:9b",
    fallbackModel: "qwen3.5:4b",
    resourceProfile: "balanced",
    alwaysRunImmediately: false,
    pauseHotkey: "Escape",
    pauseHotkeyDisableIn3dApps: true,
    memoryTokenBudget: 600,
    ollamaBaseUrl: "http://127.0.0.1:11434",
    openClawGatewayUrl: "ws://127.0.0.1:18789",
    openClawVersion: "2026.12.15",
    ollamaVersion: "0.9.4",
    nodaVersion: "0.1.0",
    safeModeActive: false,
    telegram: {
      connected: false,
      botUsername: "",
      ownerUserId: "",
      liveViewEnabled: true,
      liveViewDiffThreshold: 0.015,
      setupMode: "automated",
    },
  },
  chats: [
    {
      id: DEFAULT_CHAT_ID,
      title: "New Chat",
      updatedAt: new Date().toISOString(),
      messages: [],
    },
  ],
  activeChatId: DEFAULT_CHAT_ID,
  dots: [
    {
      id: "dot-coder",
      name: "Workspace Coder",
      description: "Focused coding & apply_patch Dot backed by isolated OpenClaw worktrees.",
      icon: "Code2",
      model: "qwen3.5:9b",
      soulMd: "# SOUL.md\nConcise principal Windows engineer. Verify builds & diffs before finishing.",
      agentsMd: "# AGENTS.md\nPrefer apply_patch and CLI tools over synthetic mouse clicks. Keep rollback snapshots.",
      createdAt: new Date().toISOString(),
    },
  ],
  // Section 4 requirement: ZERO pre-installed bloat skills!
  skills: [],
  automations: [
    {
      id: "auto-morning-digest",
      name: "Morning Project Status",
      cronExpression: "0 8 * * 1-5",
      timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || "Europe/Zurich",
      prompt: "Summarize overnight git commits across active projects and send report to Telegram.",
      deliverToTelegram: true,
      enabled: false,
      nextRunLabel: "Weekdays at 08:00 (Local)",
    },
  ],
  memoryItems: [
    {
      id: "mem-1",
      fact: "Keep >= 2 GB GPU VRAM reserved when Blender or Roblox Studio is open.",
      tags: ["hardware", "vram"],
      priority: 5,
      created_at: new Date().toISOString(),
      last_used_at: new Date().toISOString(),
    },
  ],
  queuedRuns: [],
  pendingPlan: null,
  slotBlockAlert: null,
  vaultPrompt: null,
  activeRun: {
    status: "idle",
    chatId: null,
    currentGoal: "",
    currentStepLabel: "",
    activeSlots: 0,
    maxSafeSlots: 3,
    virtualCursorActive: false,
    miniHudOpen: false,
    miniChatMessages: [],
  },
  updateBanner: {
    nodaUpdateAvailable: false,
    nodaLatestVersion: "0.1.0",
    openClawCompatibleUpdate: null,
    openClawBlockedReason: null,
  },

  setSection: (section) => set({ activeSection: section }),
  toggleSidebar: () => set((s) => ({ sidebarOpen: !s.sidebarOpen })),
  setSearchQuery: (q) => set({ searchQuery: q }),

  completeOnboarding: (selectedModel) =>
    set((s) => ({
      showOnboarding: false,
      settings: selectedModel ? { ...s.settings, activeModel: selectedModel } : s.settings,
    })),

  reopenOnboarding: () => set({ showOnboarding: true }),

  runBenchmark: async () => {
    const rec = await nodaBridge.runHardwareBenchmark();
    set((s) => ({
      benchmark: rec,
      settings: {
        ...s.settings,
        activeModel: rec.recommended.tag,
        fallbackModel: rec.fallback.tag,
      },
    }));
  },

  updateSettings: (patch) =>
    set((s) => {
      const next = { ...s.settings, ...patch };
      if (typeof document !== "undefined") {
        document.documentElement.classList.toggle("light", next.theme === "light");
        document.documentElement.classList.toggle("dark", next.theme === "dark");
      }
      return { settings: next };
    }),

  setResourceProfile: (profile) => {
    const maxSafe = profile === "heavy_apps_3d" ? 1 : profile === "balanced" ? 3 : 6;
    set((s) => ({
      settings: { ...s.settings, resourceProfile: profile },
      activeRun: { ...s.activeRun, maxSafeSlots: maxSafe },
    }));
  },

  newChat: (dotId) => {
    const id = `chat-${Date.now()}`;
    const dot = get().dots.find((d) => d.id === dotId);
    const thread: ChatThread = {
      id,
      title: dot ? `${dot.name} Chat` : "New Chat",
      dotId,
      updatedAt: new Date().toISOString(),
      messages: [],
    };
    set((s) => ({
      chats: [thread, ...s.chats],
      activeChatId: id,
      activeSection: "chat",
      pendingPlan: null,
    }));
  },

  selectChat: (chatId) => set({ activeChatId: chatId, activeSection: "chat" }),

  submitPrompt: async (rawPrompt, opts) => {
    const trimmed = rawPrompt.trim();
    if (!trimmed) return;
    const state = get();

    // Check Safe Mode
    if (state.settings.safeModeActive && !opts?.dryRun) {
      const chatId = state.activeChatId;
      set((s) => ({
        chats: s.chats.map((c) =>
          c.id === chatId
            ? {
                ...c,
                messages: [
                  ...c.messages,
                  {
                    id: `msg-${Date.now()}`,
                    role: "assistant",
                    content:
                      "**Safe Mode is active.** PC actions and automations are paused until you click **Restore Last Known-Good Config** in the top banner or Settings.",
                    createdAt: new Date().toISOString(),
                    guardBlocked: true,
                  },
                ],
              }
            : c,
        ),
      }));
      return;
    }

    // Handle "remember this" compressed memory extraction
    const lower = trimmed.toLowerCase();
    for (const prefix of ["remember this:", "remember that ", "remember: ", "remember this "]) {
      const idx = lower.indexOf(prefix);
      if (idx !== -1) {
        const fact = trimmed.slice(idx + prefix.length).trim();
        if (fact) {
          get().addMemory(fact, ["user"]);
        }
        break;
      }
    }

    // AFK Queue Mode
    if (opts?.runWhenAfk) {
      set((s) => ({
        queuedRuns: [
          ...s.queuedRuns,
          {
            id: `afk-${Date.now()}`,
            chatId: s.activeChatId,
            prompt: trimmed,
            mode: "afk",
            model: opts.forceModel ?? s.settings.activeModel,
            createdAt: new Date().toISOString(),
          },
        ],
      }));
      return;
    }

    // Smart VRAM/RAM Slot Admission Check
    if (state.activeRun.activeSlots >= state.activeRun.maxSafeSlots && !opts?.dryRun) {
      set({
        slotBlockAlert: {
          prompt: trimmed,
          reason: `Active Agent Slots (${state.activeRun.activeSlots}/${state.activeRun.maxSafeSlots}) reached the ${state.settings.resourceProfile} VRAM/RAM safety threshold.`,
          fallbackModel: state.settings.fallbackModel,
        },
      });
      return;
    }

    const tps = state.benchmark?.estimated_tokens_per_sec ?? 38;
    const plan = await nodaBridge.buildPromptPlan(
      trimmed,
      tps,
      Boolean(opts?.skipPreview || state.settings.alwaysRunImmediately || opts?.dryRun),
    );

    if (plan.requires_preview) {
      set({ pendingPlan: { chatId: state.activeChatId, plan, isAfk: false } });
      return;
    }

    // Execute directly (or Dry-Run preview)
    const chatId = state.activeChatId;
    const userMsg: ChatMessage = {
      id: `u-${Date.now()}`,
      role: "user",
      content: opts?.dryRun ? `[Dry-Run Skill Preview] ${trimmed}` : trimmed,
      createdAt: new Date().toISOString(),
    };

    const guardCheck = await nodaBridge.evaluateSecurityGuard(trimmed);

    set((s) => ({
      chats: s.chats.map((c) =>
        c.id === chatId
          ? {
              ...c,
              title: c.messages.length === 0 ? trimmed.slice(0, 42) : c.title,
              updatedAt: new Date().toISOString(),
              messages: [...c.messages, userMsg],
            }
          : c,
      ),
      activeRun: {
        ...s.activeRun,
        status: "running",
        chatId,
        currentGoal: plan.optimized_prompt,
        currentStepLabel: `Step 1/${plan.steps.length}: ${plan.steps[0]?.goal ?? "Processing"}`,
        activeSlots: Math.min(s.activeRun.activeSlots + 1, s.activeRun.maxSafeSlots),
        virtualCursorActive: plan.steps.some((st) => st.tool === "desktop_uia") && !opts?.dryRun,
        miniHudOpen: !opts?.dryRun,
        miniChatMessages: [{ role: "agent", text: `Working on: ${plan.optimized_prompt}` }],
      },
    }));

    const turnId = `turn-${Date.now()}`;
    const now = new Date().toISOString();

    if (guardCheck.decision === "block") {
      const blockedTrace: TraceEntry = {
        id: `tr-${Date.now()}`,
        chat_id: chatId,
        turn_id: turnId,
        goal: plan.optimized_prompt,
        chosen_step: "Host Security Guard Pre-Flight",
        tool_name: "noda_security_guard",
        command_or_args: trimmed,
        result_summary: guardCheck.reason ?? "Blocked by Hard Security Guard",
        status: "blocked",
        created_at: now,
      };

      const assistantMsg: ChatMessage = {
        id: `a-${Date.now() + 1}`,
        role: "assistant",
        content: `### Blocked by Noda Hard Security Guard\n\n${guardCheck.reason}\n\n- **Rule ID:** \`${guardCheck.rule_id ?? "HOST_POLICY"}\`\n- **Enforcement Layer:** Compiled Rust Host Core (cannot be bypassed by prompts or skills).`,
        createdAt: now,
        model: opts?.forceModel ?? state.settings.activeModel,
        traces: [blockedTrace],
        guardBlocked: true,
      };

      set((s) => ({
        chats: s.chats.map((c) =>
          c.id === chatId ? { ...c, messages: [...c.messages, assistantMsg] } : c,
        ),
        activeRun: {
          ...s.activeRun,
          status: "idle",
          activeSlots: Math.max(0, s.activeRun.activeSlots - 1),
          virtualCursorActive: false,
          miniHudOpen: false,
        },
      }));
      return;
    }

    // Build structured Live-Trace entries (and sample file rollback diff when apply_patch is involved)
    const traces: TraceEntry[] = plan.steps.map((st, idx) => {
      const isPatch = st.tool === "apply_patch" && !opts?.dryRun;
      return {
        id: `tr-${Date.now()}-${idx}`,
        chat_id: chatId,
        turn_id: turnId,
        goal: plan.optimized_prompt,
        chosen_step: `Step ${st.step}: ${st.goal}`,
        tool_name: st.tool,
        command_or_args: opts?.dryRun
          ? `[DRY-RUN] Planned tool call: ${st.tool}("${st.goal}")`
          : `${st.tool} --goal "${st.goal}"`,
        result_summary: opts?.dryRun
          ? "Previewed safely without modifying files or executing OS actions."
          : `Completed cleanly on ${opts?.forceModel ?? state.settings.activeModel} via OpenClaw Gateway.`,
        status: "ok",
        created_at: now,
        snapshot_id: isPatch ? `snap-${Date.now()}-${idx}` : undefined,
        file_path: isPatch ? "C:\\Users\\User\\workspace\\config.json" : undefined,
        unified_diff: isPatch
          ? `--- before\n+++ after\n@@ -1,3 +1,3 @@\n {\n-  "status": "draft"\n+  "status": "updated_by_noda"\n }`
          : undefined,
      };
    });

    const summaryLines = plan.steps
      .map((st) => `${st.step}. **${st.tool}** — ${st.goal}`)
      .join("\n");

    const assistantMsg: ChatMessage = {
      id: `a-${Date.now() + 2}`,
      role: "assistant",
      content: opts?.dryRun
        ? `### Dry-Run Skill Preview (Zero PC Actions Executed)\n\nPlanned atomic steps:\n${summaryLines}\n\nNo files, apps, or shell commands were touched.`
        : `Completed **${plan.steps.length} atomic step${plan.steps.length > 1 ? "s" : ""}** using \`${opts?.forceModel ?? state.settings.activeModel}\` (${plan.filler_chars_removed > 0 ? `trimmed ${plan.filler_chars_removed} filler chars, ` : ""}est. ${plan.estimated_seconds}s):\n\n${summaryLines}\n\nInspect **Live-Trace ("Why did it do that?")** below to review every step or roll back file edits.`,
      createdAt: now,
      model: opts?.forceModel ?? state.settings.activeModel,
      traces,
      isDryRun: Boolean(opts?.dryRun),
    };

    set((s) => ({
      chats: s.chats.map((c) =>
        c.id === chatId ? { ...c, messages: [...c.messages, assistantMsg] } : c,
      ),
      activeRun: {
        ...s.activeRun,
        status: "idle",
        activeSlots: Math.max(0, s.activeRun.activeSlots - 1),
        virtualCursorActive: false,
      },
    }));
  },

  confirmPendingPlan: async () => {
    const pending = get().pendingPlan;
    if (!pending) return;
    set({ pendingPlan: null });
    await get().submitPrompt(pending.plan.original_prompt, { skipPreview: true });
  },

  cancelPendingPlan: () => set({ pendingPlan: null }),

  resolveSlotBlock: async (action) => {
    const alert = get().slotBlockAlert;
    set({ slotBlockAlert: null });
    if (!alert || action === "dismiss") return;

    if (action === "queue" || action === "afk") {
      set((s) => ({
        queuedRuns: [
          ...s.queuedRuns,
          {
            id: `q-${Date.now()}`,
            chatId: s.activeChatId,
            prompt: alert.prompt,
            mode: action === "afk" ? "afk" : "queued",
            model: s.settings.activeModel,
            createdAt: new Date().toISOString(),
          },
        ],
      }));
    } else if (action === "fallback") {
      set((s) => ({
        activeRun: {
          ...s.activeRun,
          activeSlots: Math.max(0, s.activeRun.activeSlots - 1),
        },
      }));
      await get().submitPrompt(alert.prompt, {
        forceModel: alert.fallbackModel,
        skipPreview: true,
      });
    }
  },

  rollbackTraceSnapshot: (chatId, messageId, traceId) => {
    set((s) => ({
      chats: s.chats.map((c) =>
        c.id === chatId
          ? {
              ...c,
              messages: c.messages.map((m) =>
                m.id === messageId
                  ? {
                      ...m,
                      traces: m.traces?.map((t) =>
                        t.id === traceId
                          ? {
                              ...t,
                              status: "rolled_back",
                              result_summary: "Rolled back cleanly to pre-edit backup snapshot.",
                            }
                          : t,
                      ),
                    }
                  : m,
              ),
            }
          : c,
      ),
    }));
  },

  createDot: (dot) =>
    set((s) => ({
      dots: [
        {
          ...dot,
          id: `dot-${Date.now()}`,
          createdAt: new Date().toISOString(),
        },
        ...s.dots,
      ],
    })),

  deleteDot: (id) => set((s) => ({ dots: s.dots.filter((d) => d.id !== id) })),

  createSkill: (skill) => {
    const now = new Date().toISOString();
    set((s) => ({
      skills: [
        {
          ...skill,
          id: `skill-${Date.now()}`,
          createdAt: now,
          updatedAt: now,
        },
        ...s.skills,
      ],
    }));
  },

  deleteSkill: (id) => set((s) => ({ skills: s.skills.filter((sk) => sk.id !== id) })),

  dryRunSkill: async (skill) => {
    set({ activeSection: "chat" });
    await get().submitPrompt(skill.instructions, { dryRun: true, skipPreview: true });
  },

  createAutomation: (auto) =>
    set((s) => ({
      automations: [{ ...auto, id: `auto-${Date.now()}` }, ...s.automations],
    })),

  toggleAutomation: (id) =>
    set((s) => ({
      automations: s.automations.map((a) => (a.id === id ? { ...a, enabled: !a.enabled } : a)),
    })),

  deleteAutomation: (id) =>
    set((s) => ({ automations: s.automations.filter((a) => a.id !== id) })),

  addMemory: (fact, tags = ["custom"]) => {
    const clean = fact.trim();
    if (!clean) return;
    const now = new Date().toISOString();
    set((s) => ({
      memoryItems: [
        {
          id: `mem-${Date.now()}`,
          fact: clean,
          tags,
          priority: 4,
          created_at: now,
          last_used_at: now,
        },
        ...s.memoryItems.filter((m) => m.fact.toLowerCase() !== clean.toLowerCase()),
      ],
    }));
  },

  deleteMemory: (id) =>
    set((s) => ({ memoryItems: s.memoryItems.filter((m) => m.id !== id) })),

  pauseOrResumeActiveRun: () =>
    set((s) => {
      if (s.activeRun.status === "idle") return s;
      const nextStatus = s.activeRun.status === "running" ? "paused" : "running";
      return {
        activeRun: {
          ...s.activeRun,
          status: nextStatus,
          miniChatMessages: [
            ...s.activeRun.miniChatMessages,
            {
              role: "agent",
              text:
                nextStatus === "paused"
                  ? "Paused via hotkey (not aborted). Press Resume or Escape to continue."
                  : "Resumed active task.",
            },
          ],
        },
      };
    }),

  abortActiveRun: async () => {
    await nodaBridge.triggerKillSwitch();
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        status: "idle",
        activeSlots: 0,
        virtualCursorActive: false,
        miniHudOpen: false,
        currentStepLabel: "Aborted by Kill-Switch",
      },
      vaultPrompt: null,
    }));
  },

  sendMiniHudSteering: (text) => {
    const clean = text.trim();
    if (!clean) return;
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        miniChatMessages: [
          ...s.activeRun.miniChatMessages,
          { role: "user", text: clean },
          { role: "agent", text: `Steering received: "${clean}" — adjusting next step immediately.` },
        ],
      },
    }));
  },

  requestDemoVaultPrompt: () =>
    set({
      vaultPrompt: {
        requestId: `vault-${Date.now()}`,
        kind: "password",
        bindingLabel: "GitHub Login (Exact HTTPS Domain Bound)",
        domainOrProcess: "github.com",
        requestedByAgent: "Workspace Coder",
        ttlSeconds: 180,
      },
    }),

  submitVaultSecret: async (secret) => {
    const prompt = get().vaultPrompt;
    if (!prompt) return;
    const { handle } = await nodaBridge.submitEphemeralSecret(
      prompt.domainOrProcess,
      prompt.kind,
      secret,
    );
    const chatId = get().activeChatId;
    set((s) => ({
      vaultPrompt: null,
      chats: s.chats.map((c) =>
        c.id === chatId
          ? {
              ...c,
              messages: [
                ...c.messages,
                {
                  id: `v-${Date.now()}`,
                  role: "system",
                  content: `Ephemeral credential filled into **${prompt.domainOrProcess}** via opaque handle \`${handle}\` and immediately wiped from RAM (\`zeroize\`). Never stored in memory or logs.`,
                  createdAt: new Date().toISOString(),
                },
              ],
            }
          : c,
      ),
    }));
  },

  dismissVaultPrompt: () => set({ vaultPrompt: null }),

  connectTelegram: (cfg) =>
    set((s) => ({
      settings: {
        ...s.settings,
        telegram: { ...s.settings.telegram, ...cfg },
      },
    })),

  restoreLastKnownGood: () =>
    set((s) => ({
      settings: { ...s.settings, safeModeActive: false },
    })),

  triggerSafeModeDemo: () =>
    set((s) => ({
      settings: { ...s.settings, safeModeActive: true },
    })),
}));
