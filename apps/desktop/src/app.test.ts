import { beforeEach, describe, expect, it } from "vitest";
import { useNodaStore } from "./stores/nodaStore";

describe("Noda Desktop Store Core Flows", () => {
  beforeEach(() => {
    // Reset to clean state between tests
    useNodaStore.setState({
      skills: [],
      queuedRuns: [],
      pendingPlan: null,
      slotBlockAlert: null,
      vaultPrompt: null,
      settings: {
        ...useNodaStore.getState().settings,
        safeModeActive: false,
        alwaysRunImmediately: false,
        resourceProfile: "balanced",
      },
      activeRun: {
        status: "idle",
        chatId: null,
        currentGoal: "",
        currentStepLabel: "",
        liveTraces: [],
        activeSlots: 0,
        maxSafeSlots: 3,
        virtualCursorActive: false,
        miniHudOpen: false,
        miniChatMessages: [],
      },
    });
  });

  it("ships with an empty skill base (zero pre-installed bloat) and supports Dry-Run preview", async () => {
    const store = useNodaStore.getState();
    expect(store.skills).toHaveLength(0);

    store.createSkill({
      name: "Antigravity Boot",
      description: "Open Antigravity and verify MCP",
      instructions: "Open Antigravity, then paste prompt, and then verify MCP connection",
      steps: [],
    });

    const created = useNodaStore.getState().skills[0]!;
    await useNodaStore.getState().dryRunSkill(created);

    const chat = useNodaStore.getState().chats[0]!;
    const lastMsg = chat.messages[chat.messages.length - 1]!;
    expect(lastMsg.isDryRun).toBe(true);
    expect(lastMsg.content).toContain("Dry-Run Skill Preview");
  });

  it("blocks uninstall commands via Hard Security Guard", async () => {
    await useNodaStore.getState().submitPrompt("winget uninstall Microsoft.Edge", {
      skipPreview: true,
    });
    const chat = useNodaStore.getState().chats[0]!;
    const lastMsg = chat.messages[chat.messages.length - 1]!;
    expect(lastMsg.guardBlocked).toBe(true);
    expect(lastMsg.content).toContain("Hard Security Guard");
  });

  it("shows Prompt Preview for multi-step prompts and respects AFK queue", async () => {
    await useNodaStore
      .getState()
      .submitPrompt("Open Blender, then render frame 1, and then send file to Telegram");
    expect(useNodaStore.getState().pendingPlan?.plan.steps.length).toBe(3);

    useNodaStore.getState().cancelPendingPlan();
    await useNodaStore.getState().submitPrompt("Overnight code indexing", { runWhenAfk: true });
    expect(useNodaStore.getState().queuedRuns).toHaveLength(1);
    expect(useNodaStore.getState().queuedRuns[0]?.mode).toBe("afk");
  });

  it("enforces Smart Slot Guard block when slots are saturated and supports fallback model", async () => {
    useNodaStore.setState((s) => ({
      activeRun: { ...s.activeRun, activeSlots: 3, maxSafeSlots: 3 },
    }));
    await useNodaStore.getState().submitPrompt("Analyze logs");
    expect(useNodaStore.getState().slotBlockAlert).not.toBeNull();

    await useNodaStore.getState().resolveSlotBlock("queue");
    expect(useNodaStore.getState().queuedRuns).toHaveLength(1);
  });

  it("handles Ephemeral Vault prompt and Safe Mode recovery cleanly", async () => {
    useNodaStore.getState().requestDemoVaultPrompt();
    expect(useNodaStore.getState().vaultPrompt?.domainOrProcess).toBe("github.com");

    await useNodaStore.getState().submitVaultSecret("temp-pass-123");
    expect(useNodaStore.getState().vaultPrompt).toBeNull();

    useNodaStore.getState().triggerSafeModeDemo();
    expect(useNodaStore.getState().settings.safeModeActive).toBe(true);
    useNodaStore.getState().restoreLastKnownGood();
    expect(useNodaStore.getState().settings.safeModeActive).toBe(false);
  });
});
