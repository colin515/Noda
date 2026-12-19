import { create } from "zustand";
import type {
  AskUserRequest,
  BenchmarkRecommendation,
  CursorOverlayState,
  CustomSkill,
  DotAgent,
  EphemeralSecretPrompt,
  ExecutionPlanStep,
  MemoryItem,
  NodaSettings,
  PromptPlan,
  ResourceProfile,
  ScheduledAutomation,
  TraceEntry,
} from "@noda/shared-types";
import {
  nodaBridge,
  type PullProgressEvent,
  type RuntimeStatus,
} from "../lib/nodaBridge";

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
  missingModel?: string | null;
  ollamaOffline?: boolean;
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
  status: "idle" | "running" | "paused" | "waiting_user";
  chatId: string | null;
  currentGoal: string;
  currentStepLabel: string;
  planSteps: ExecutionPlanStep[];
  pendingQuestion: AskUserRequest | null;
  liveTraces: TraceEntry[];
  activeSlots: number;
  maxSafeSlots: number;
  virtualCursorActive: boolean;
  cursorState: CursorOverlayState;
  miniHudOpen: boolean;
  miniChatMessages: Array<{ role: "user" | "agent"; text: string }>;
  completionToast: string | null;
}

interface NodaStoreState {
  activeSection: NavSection;
  sidebarOpen: boolean;
  searchQuery: string;
  showOnboarding: boolean;
  benchmark: BenchmarkRecommendation | null;
  runtimeStatus: RuntimeStatus | null;
  pullProgress: PullProgressEvent | null;
  pullError: string | null;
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
  hydratePersistedSettings: () => Promise<void>;
  refreshRuntimeStatus: () => Promise<void>;
  startLocalServices: () => Promise<void>;
  pullModel: (model: string) => Promise<void>;
  pushLiveTrace: (trace: TraceEntry) => void;
  setPlanSteps: (steps: ExecutionPlanStep[]) => void;
  setPendingQuestion: (req: AskUserRequest | null) => void;
  setCursorState: (state: CursorOverlayState) => void;
  setPausedFromHost: (paused: boolean) => void;
  dismissCompletionToast: () => void;
  answerAgentQuestion: (requestId: string, answer: string) => Promise<void>;
  setPullProgress: (progress: PullProgressEvent | null) => void;
  runBenchmark: () => Promise<void>;
  updateSettings: (patch: Partial<NodaSettings>) => void;
  setResourceProfile: (profile: ResourceProfile) => void;
  newChat: (dotId?: string) => void;
  selectChat: (chatId: string) => void;
  submitPrompt: (
    rawPrompt: string,
    opts?: { runWhenAfk?: boolean; forceModel?: string; skipPreview?: boolean; dryRun?: boolean },
  ) => Promise<void>;
  confirmPendingPlan: () => Promise<void>;
  cancelPendingPlan: () => void;
  resolveSlotBlock: (action: "queue" | "fallback" | "afk" | "dismiss") => Promise<void>;
  rollbackTraceSnapshot: (chatId: string, messageId: string, traceId: string) => Promise<void>;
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
  pauseOrResumeActiveRun: () => Promise<void>;
  abortActiveRun: () => Promise<void>;
  hideMiniHud: () => void;
  showMiniHud: () => void;
  sendMiniHudSteering: (text: string) => void;
  requestDemoVaultPrompt: () => void;
  submitVaultSecret: (secret: string) => Promise<void>;
  dismissVaultPrompt: () => void;
  connectTelegram: (cfg: Partial<NodaSettings["telegram"]>) => void;
  restoreLastKnownGood: () => void;
  triggerSafeModeDemo: () => void;
}

const DEFAULT_CHAT_ID = "chat-welcome";

const DEFAULT_CURSOR_STATE: CursorOverlayState = {
  visible: false,
  controlling: false,
  status: "idle",
  x: 480,
  y: 280,
  clicking: false,
  action_label: "Noda Agent",
  ignore_user_mouse: true,
  pause_hotkey: "Escape",
};

function persistSettingsSafe(s: NodaSettings) {
  try {
    const safeCopy = {
      ...s,
      telegram: {
        connected: s.telegram.connected,
        botUsername: s.telegram.botUsername,
        ownerUserId: s.telegram.ownerUserId,
        liveViewEnabled: s.telegram.liveViewEnabled,
        liveViewDiffThreshold: s.telegram.liveViewDiffThreshold,
        setupMode: s.telegram.setupMode,
      },
    };
    void nodaBridge.saveAppSettings(JSON.stringify(safeCopy, null, 2));
  } catch {
    // non-fatal
  }
}

export const useNodaStore = create<NodaStoreState>((set, get) => ({
  activeSection: "chat",
  sidebarOpen: true,
  searchQuery: "",
  showOnboarding: false,
  benchmark: null,
  runtimeStatus: null,
  pullProgress: null,
  pullError: null,
  settings: {
    theme: "dark",
    activeModel: "qwen3.5:9b",
    fallbackModel: "qwen3.5:4b",
    resourceProfile: "balanced",
    alwaysRunImmediately: false,
    pauseHotkey: "Escape",
    pauseHotkeyDisableIn3dApps: true,
    agentVirtualPointerEnabled: true,
    ignoreUserMouseWhileWorking: true,
    screenBorderGlowEnabled: true,
    showMiniHudWhileControlling: true,
    useIsolatedBrowserProfile: false,
    taskCompleteNotificationEnabled: true,
    stepIsolatedLongTasks: true,
    memoryTokenBudget: 600,
    ollamaBaseUrl: "http://127.0.0.1:11434",
    openClawGatewayUrl: "ws://127.0.0.1:18789",
    openClawVersion: "2026.12.15",
    ollamaVersion: "detecting...",
    nodaVersion: "1.0.0",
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
      agentsMd:
        "# AGENTS.md\nPrefer apply_patch and CLI tools over synthetic mouse clicks. Keep rollback snapshots.",
      createdAt: new Date().toISOString(),
    },
  ],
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
    planSteps: [],
    pendingQuestion: null,
    liveTraces: [],
    activeSlots: 0,
    maxSafeSlots: 3,
    virtualCursorActive: false,
    cursorState: DEFAULT_CURSOR_STATE,
    miniHudOpen: false,
    miniChatMessages: [],
    completionToast: null,
  },
  updateBanner: {
    nodaUpdateAvailable: false,
    nodaLatestVersion: "1.0.0",
    openClawCompatibleUpdate: null,
    openClawBlockedReason: null,
  },

  setSection: (section) => set({ activeSection: section }),
  toggleSidebar: () => set((s) => ({ sidebarOpen: !s.sidebarOpen })),
  setSearchQuery: (q) => set({ searchQuery: q }),

  completeOnboarding: (selectedModel) =>
    set((s) => {
      const next = selectedModel
        ? { ...s.settings, activeModel: selectedModel }
        : s.settings;
      persistSettingsSafe(next);
      return { showOnboarding: false, settings: next };
    }),

  reopenOnboarding: () => set({ showOnboarding: true }),

  hydratePersistedSettings: async () => {
    try {
      const raw = await nodaBridge.loadAppSettings();
      if (raw) {
        const parsed = JSON.parse(raw) as Partial<NodaSettings>;
        let syncedUseIsolated = false;
        set((s) => {
          const merged: NodaSettings = {
            ...s.settings,
            ...parsed,
            nodaVersion: "1.0.0",
            useIsolatedBrowserProfile: Boolean(parsed.useIsolatedBrowserProfile ?? false),
            showMiniHudWhileControlling: parsed.showMiniHudWhileControlling ?? true,
            telegram: { ...s.settings.telegram, ...(parsed.telegram ?? {}) },
          };
          syncedUseIsolated = merged.useIsolatedBrowserProfile;
          if (typeof document !== "undefined") {
            document.documentElement.classList.toggle("light", merged.theme === "light");
            document.documentElement.classList.toggle("dark", merged.theme === "dark");
          }
          return { settings: merged };
        });
        void nodaBridge.setBrowserProfileMode(syncedUseIsolated);
      } else {
        void nodaBridge.setBrowserProfileMode(get().settings.useIsolatedBrowserProfile);
      }
    } catch {
      // keep defaults on parse error
    }
    try {
      // Always pull Telegram status from update-safe telegram.secret.json even before settings.json exists.
      const tgStatus = await nodaBridge.telegramGetStatus();
      set((s) => ({
        settings: {
          ...s.settings,
          telegram: {
            ...s.settings.telegram,
            connected: tgStatus.connected,
            botUsername: tgStatus.bot_username,
            ownerUserId: tgStatus.owner_user_id,
          },
        },
      }));
    } catch {
      // ignore if host unavailable
    }
  },

  refreshRuntimeStatus: async () => {
    const baseUrl = get().settings.ollamaBaseUrl;
    const status = await nodaBridge.getRuntimeStatus(baseUrl);
    set((s) => {
      const installed = status.ollama.installed_models;
      let activeModel = s.settings.activeModel;
      if (
        installed.length > 0 &&
        !installed.some((m) => m.toLowerCase() === activeModel.toLowerCase())
      ) {
        const preferred =
          installed.find((m) => m.toLowerCase().startsWith("qwen3.5")) ??
          installed.find((m) => m.toLowerCase().startsWith("qwen3")) ??
          installed[0];
        if (preferred) activeModel = preferred;
      }
      return {
        runtimeStatus: status,
        settings: {
          ...s.settings,
          activeModel,
          ollamaVersion: status.ollama.version ?? (status.ollama.reachable ? "online" : "offline"),
        },
      };
    });
  },

  startLocalServices: async () => {
    const baseUrl = get().settings.ollamaBaseUrl;
    const status = await nodaBridge.startLocalServices(baseUrl);
    set((s) => ({
      runtimeStatus: status,
      settings: {
        ...s.settings,
        ollamaVersion: status.ollama.version ?? (status.ollama.reachable ? "online" : "offline"),
      },
    }));
  },

  pullModel: async (model) => {
    set({
      pullError: null,
      pullProgress: {
        model,
        status: "starting download...",
        completed: 0,
        total: 0,
        percent: 0,
        done: false,
      },
    });
    try {
      await nodaBridge.pullOllamaModel(model, get().settings.ollamaBaseUrl);
      set({ pullProgress: null });
      await get().refreshRuntimeStatus();
      set((s) => ({ settings: { ...s.settings, activeModel: model } }));
    } catch (err) {
      set({
        pullProgress: null,
        pullError: err instanceof Error ? err.message : String(err),
      });
    }
  },

  pushLiveTrace: (trace) =>
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        currentStepLabel: `${trace.chosen_step} (${trace.status})`,
        liveTraces: [...s.activeRun.liveTraces, trace],
        miniChatMessages: [
          ...s.activeRun.miniChatMessages.slice(-12),
          { role: "agent", text: `${trace.tool_name}: ${trace.result_summary.slice(0, 120)}` },
        ],
      },
    })),

  setPlanSteps: (steps) =>
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        planSteps: steps,
      },
    })),

  setPendingQuestion: (req) =>
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        pendingQuestion: req,
        status: req ? "waiting_user" : s.activeRun.status === "waiting_user" ? "running" : s.activeRun.status,
      },
    })),

  setCursorState: (cursorState) =>
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        cursorState,
        virtualCursorActive: cursorState.visible || cursorState.controlling,
      },
    })),

  setPausedFromHost: (paused) =>
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        status: paused ? "paused" : s.activeRun.status === "paused" ? "running" : s.activeRun.status,
      },
    })),

  dismissCompletionToast: () =>
    set((s) => ({ activeRun: { ...s.activeRun, completionToast: null } })),

  answerAgentQuestion: async (requestId, answer) => {
    const clean = answer.trim();
    if (!clean) return;
    await nodaBridge.answerAgentQuestion(requestId, clean);
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        pendingQuestion: null,
        status: "running",
        miniChatMessages: [
          ...s.activeRun.miniChatMessages.slice(-12),
          { role: "user", text: clean },
        ],
      },
    }));
  },

  setPullProgress: (progress) => set({ pullProgress: progress }),

  runBenchmark: async () => {
    const rec = await nodaBridge.runHardwareBenchmark();
    set((s) => ({
      benchmark: rec,
      settings: {
        ...s.settings,
        activeModel: s.runtimeStatus?.ollama.installed_models.length
          ? s.settings.activeModel
          : rec.recommended.tag,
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
      if (patch.useIsolatedBrowserProfile !== undefined) {
        void nodaBridge.setBrowserProfileMode(patch.useIsolatedBrowserProfile);
      }
      if (patch.showMiniHudWhileControlling === false) {
        void nodaBridge.hideMiniHud();
      }
      persistSettingsSafe(next);
      return { settings: next };
    }),

  setResourceProfile: (profile) => {
    const maxSafe = profile === "heavy_apps_3d" ? 1 : profile === "balanced" ? 3 : 6;
    set((s) => {
      const next = { ...s.settings, resourceProfile: profile };
      persistSettingsSafe(next);
      return {
        settings: next,
        activeRun: { ...s.activeRun, maxSafeSlots: maxSafe },
      };
    });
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

    // If a task is currently running or paused, route this prompt as a LIVE REDIRECT instead of dropping it!
    if (
      (state.activeRun.status === "running" || state.activeRun.status === "paused") &&
      !opts?.dryRun
    ) {
      get().sendMiniHudSteering(trimmed);
      return;
    }

    // 1. Safe Mode guard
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

    // 2. "remember this" local memory persistence
    const lower = trimmed.toLowerCase();
    for (const prefix of ["remember this:", "remember that ", "remember: ", "remember this "]) {
      const idx = lower.indexOf(prefix);
      if (idx !== -1) {
        const fact = trimmed.slice(idx + prefix.length).trim();
        if (fact) get().addMemory(fact, ["user"]);
        break;
      }
    }

    // 3. AFK Queue Mode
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

    // 4. Smart VRAM/RAM Slot Guard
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

    // 5. Prompt Efficiency Plan Preview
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

    // 6. Execute REAL Agent Turn via Rust host
    const chatId = state.activeChatId;
    const chosenModel = opts?.forceModel ?? state.settings.activeModel;
    const userMsg: ChatMessage = {
      id: `u-${Date.now()}`,
      role: "user",
      content: opts?.dryRun ? `[Dry-Run Skill Preview] ${trimmed}` : trimmed,
      createdAt: new Date().toISOString(),
    };

    const memoryContext = state.memoryItems.length
      ? `# Local Memory\n${state.memoryItems.map((m) => `- ${m.fact}`).join("\n")}`
      : "";

    const keepAlive =
      state.settings.resourceProfile === "heavy_apps_3d"
        ? "60s"
        : state.settings.resourceProfile === "agent_max_afk"
          ? "15m"
          : "5m";

    const priorMessages = (state.chats.find((c) => c.id === chatId)?.messages ?? [])
      .filter((m) => m.role === "user" || m.role === "assistant")
      .slice(-10)
      .map((m) => ({ role: m.role, content: m.content }));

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
        currentGoal: trimmed,
        currentStepLabel: `Running on ${chosenModel} via Ollama...`,
        planSteps: [],
        pendingQuestion: null,
        liveTraces: [],
        activeSlots: Math.min(s.activeRun.activeSlots + 1, s.activeRun.maxSafeSlots),
        virtualCursorActive: !opts?.dryRun && (s.settings.agentVirtualPointerEnabled || s.settings.screenBorderGlowEnabled),
        cursorState: {
          visible: !opts?.dryRun && s.settings.agentVirtualPointerEnabled,
          controlling: !opts?.dryRun && s.settings.screenBorderGlowEnabled,
          status: "running",
          x: 480,
          y: 280,
          clicking: false,
          action_label: "Noda Controlling PC",
          ignore_user_mouse: s.settings.ignoreUserMouseWhileWorking,
          pause_hotkey: s.settings.pauseHotkey,
        },
        miniHudOpen: !opts?.dryRun && s.settings.showMiniHudWhileControlling,
        miniChatMessages: [{ role: "agent", text: `Starting live execution on ${chosenModel}...` }],
        completionToast: null,
      },
    }));

    try {
      const result = await nodaBridge.executeAgentPrompt(
        {
          chat_id: chatId,
          prompt: trimmed,
          history: priorMessages,
          model: chosenModel,
          ollama_base_url: state.settings.ollamaBaseUrl,
          keep_alive: keepAlive,
          memory_context: memoryContext,
          dry_run: Boolean(opts?.dryRun),
          max_steps: 20,
          step_isolation: state.settings.stepIsolatedLongTasks,
          ignore_user_mouse: state.settings.ignoreUserMouseWhileWorking,
          max_plan_steps: 40,
        },
        {
          pauseHotkey: state.settings.pauseHotkey,
          showVirtualPointer: state.settings.agentVirtualPointerEnabled,
          showBorderGlow: state.settings.screenBorderGlowEnabled,
          showMiniHud: state.settings.showMiniHudWhileControlling,
          notifyOnComplete: state.settings.taskCompleteNotificationEnabled,
        },
      );

      const assistantMsg: ChatMessage = {
        id: `a-${Date.now()}`,
        role: "assistant",
        content: result.reply,
        createdAt: new Date().toISOString(),
        model: result.model,
        traces: result.traces,
        guardBlocked: result.guard_blocked,
        isDryRun: Boolean(opts?.dryRun),
        missingModel: result.missing_model ?? null,
        ollamaOffline: result.ollama_offline,
      };

      const toast =
        result.ok && !result.aborted && !opts?.dryRun
          ? `Task completed: ${trimmed.slice(0, 56)}${trimmed.length > 56 ? "..." : ""}`
          : null;

      set((s) => ({
        chats: s.chats.map((c) =>
          c.id === chatId ? { ...c, messages: [...c.messages, assistantMsg] } : c,
        ),
        activeRun: {
          ...s.activeRun,
          status: "idle",
          activeSlots: Math.max(0, s.activeRun.activeSlots - 1),
          planSteps: [],
          pendingQuestion: null,
          virtualCursorActive: false,
          cursorState: DEFAULT_CURSOR_STATE,
          miniHudOpen: false,
          liveTraces: [],
          completionToast: toast,
        },
      }));
    } catch (err) {
      const assistantMsg: ChatMessage = {
        id: `a-${Date.now()}`,
        role: "assistant",
        content: `### Execution Error\n\n${err instanceof Error ? err.message : String(err)}`,
        createdAt: new Date().toISOString(),
        model: chosenModel,
        traces: get().activeRun.liveTraces,
      };
      set((s) => ({
        chats: s.chats.map((c) =>
          c.id === chatId ? { ...c, messages: [...c.messages, assistantMsg] } : c,
        ),
        activeRun: {
          ...s.activeRun,
          status: "idle",
          activeSlots: Math.max(0, s.activeRun.activeSlots - 1),
          planSteps: [],
          pendingQuestion: null,
          virtualCursorActive: false,
          cursorState: DEFAULT_CURSOR_STATE,
          miniHudOpen: false,
          liveTraces: [],
        },
      }));
    }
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

  rollbackTraceSnapshot: async (chatId, messageId, traceId) => {
    const chat = get().chats.find((c) => c.id === chatId);
    const msg = chat?.messages.find((m) => m.id === messageId);
    const tr = msg?.traces?.find((t) => t.id === traceId);
    if (tr?.snapshot_id) {
      await nodaBridge.rollbackFileSnapshot(tr.snapshot_id);
    }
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

  pauseOrResumeActiveRun: async () => {
    if (get().activeRun.status === "idle") return;
    const isNowPaused = await nodaBridge.togglePauseActiveRun();
    const nextStatus = isNowPaused ? "paused" : "running";
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        status: nextStatus,
        miniChatMessages: [
          ...s.activeRun.miniChatMessages,
          {
            role: "agent",
            text:
              nextStatus === "paused"
                ? `Paused via hotkey (not aborted). Press Resume or ${s.settings.pauseHotkey} to continue.`
                : "Resumed active task.",
          },
        ],
      },
    }));
  },

  abortActiveRun: async () => {
    await nodaBridge.triggerKillSwitch();
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        status: "idle",
        activeSlots: 0,
        planSteps: [],
        pendingQuestion: null,
        virtualCursorActive: false,
        cursorState: DEFAULT_CURSOR_STATE,
        miniHudOpen: false,
        currentStepLabel: "Aborted by Kill-Switch",
      },
      vaultPrompt: null,
    }));
  },

  hideMiniHud: () => {
    void nodaBridge.hideMiniHud();
    set((s) => ({ activeRun: { ...s.activeRun, miniHudOpen: false } }));
  },

  showMiniHud: () => {
    void nodaBridge.showMiniHud();
    set((s) => ({ activeRun: { ...s.activeRun, miniHudOpen: true } }));
  },

  sendMiniHudSteering: (text) => {
    const clean = text.trim();
    if (!clean) return;
    void nodaBridge.sendAgentSteering(clean);
    set((s) => ({
      activeRun: {
        ...s.activeRun,
        status: s.activeRun.status === "paused" ? "running" : s.activeRun.status,
        miniChatMessages: [
          ...s.activeRun.miniChatMessages,
          { role: "user", text: clean },
          { role: "agent", text: `Live redirect sent: "${clean}".` },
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
    set((s) => {
      const next = {
        ...s.settings,
        telegram: { ...s.settings.telegram, ...cfg },
      };
      persistSettingsSafe(next);
      return { settings: next };
    }),

  restoreLastKnownGood: () =>
    set((s) => ({
      settings: { ...s.settings, safeModeActive: false },
    })),

  triggerSafeModeDemo: () =>
    set((s) => ({
      settings: { ...s.settings, safeModeActive: true },
    })),
}));
