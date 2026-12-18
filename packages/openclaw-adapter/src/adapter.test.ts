import { describe, expect, it, vi } from "vitest";
import {
  BotFatherAutomator,
  extractBotFatherToken,
  NodaTelegramBridge,
  OllamaBridge,
  OpenClawGatewayClient,
  TELEGRAM_BOT_MAX_FILE_BYTES,
  createNodaOpenClawPlugin,
  type OpenClawToolCallEvent,
} from "./index.js";

describe("OpenClawGatewayClient & OllamaBridge", () => {
  it("strips /v1 from Ollama baseUrl so native tool calling stays intact", () => {
    const cfg = OpenClawGatewayClient.buildOllamaProviderConfig("http://127.0.0.1:11434/v1/", "qwen3.5:9b");
    expect(cfg.models.providers.ollama.baseUrl).toBe("http://127.0.0.1:11434");
    expect(cfg.skills.bundled).toEqual([]);

    const bridge = new OllamaBridge("http://127.0.0.1:11434/v1");
    expect(bridge.baseUrl).toBe("http://127.0.0.1:11434");
  });

  it("produces connect handshake, kill-switch abort, and pause/resume frames", () => {
    const client = new OpenClawGatewayClient({ url: "ws://127.0.0.1:18789" });
    const hs = client.buildConnectHandshake();
    expect(hs.method).toBe("connect");

    const abort = client.buildAbortRunRequest("sess_1");
    expect(abort.method).toBe("chat.abort");

    const pause = client.buildPauseToggleRequest("sess_1", true);
    expect(pause.method).toBe("session.pause");
  });
});

describe("Noda OpenClaw Plugin (before_tool_call Guard + Dry-Run + Vault)", () => {
  it("blocks shell exfiltration of opaque ephemeral vault handles", async () => {
    const handlers: Record<string, (e: OpenClawToolCallEvent) => unknown> = {};
    const plugin = createNodaOpenClawPlugin({
      evaluateHostGuard: async () => ({ decision: "allow" }),
    });
    plugin.register({
      on(name, fn) {
        handlers[name] = fn;
      },
    });

    const result = (await handlers["before_tool_call"]?.({
      sessionKey: "s1",
      agentId: "main",
      toolName: "shell",
      args: { command: "echo noda_sec_0123456789abcdef0123" },
    })) as { block?: boolean; reason?: string };

    expect(result.block).toBe(true);
    expect(result.reason).toContain("Ephemeral Vault Guard");
  });

  it("previews actions without executing in Dry-Run mode", async () => {
    const handlers: Record<string, (e: OpenClawToolCallEvent) => unknown> = {};
    const plugin = createNodaOpenClawPlugin({
      evaluateHostGuard: async () => ({ decision: "allow" }),
    });
    plugin.register({
      on(name, fn) {
        handlers[name] = fn;
      },
    });

    const res = (await handlers["before_tool_call"]?.({
      sessionKey: "s1",
      agentId: "main",
      toolName: "desktop_uia",
      args: { action: "open", app: "Antigravity" },
      dryRun: true,
    })) as { block?: boolean; syntheticResult?: { dryRun: boolean } };

    expect(res.block).toBe(true);
    expect(res.syntheticResult?.dryRun).toBe(true);
  });
});

describe("NodaTelegramBridge & BotFatherAutomator", () => {
  it("enforces owner allowlist, deletes vault secrets, and suppresses Live-View spam", async () => {
    const sendPhoto = vi.fn(async () => ({ messageId: 777 }));
    const editMessageMedia = vi.fn(async () => {});
    const deleteMessage = vi.fn(async () => {});
    const sendDocument = vi.fn(async () => {});

    const tg = new NodaTelegramBridge({
      ownerUserId: "123456789",
      diffThreshold: 0.02,
      transport: { sendPhoto, editMessageMedia, deleteMessage, sendDocument },
    });

    // Stranger is blocked
    const stranger = await tg.handleIncomingMessage({
      chatId: "999",
      fromUserId: "999999999",
      messageId: 1,
      text: "run shell",
    });
    expect(stranger.accepted).toBe(false);

    // Owner credential is ingested and immediately deleted from Telegram
    let captured = "";
    const secretRes = await tg.handleIncomingMessage(
      {
        chatId: "123456789",
        fromUserId: "123456789",
        messageId: 42,
        text: "my-2fa-654321",
        isExpectedVaultSecret: true,
      },
      async (s) => {
        captured = s;
      },
    );
    expect(secretRes.accepted).toBe(true);
    expect(secretRes.deletedAfterVaultIngest).toBe(true);
    expect(captured).toBe("my-2fa-654321");
    expect(deleteMessage).toHaveBeenCalledWith("123456789", 42);

    // Anti-Spam Live-View
    const bytes = new Uint8Array([1, 2, 3]);
    const f1 = await tg.pushLiveViewFrame({
      chatId: "123456789",
      pngBytes: bytes,
      pixelDiffRatio: 1.0,
      caption: "Step 1",
    });
    expect(f1.mode).toBe("initial_photo");

    const f2 = await tg.pushLiveViewFrame({
      chatId: "123456789",
      pngBytes: bytes,
      pixelDiffRatio: 0.005, // below threshold -> skip!
      caption: "No change",
    });
    expect(f2.mode).toBe("skipped_no_change");
    expect(editMessageMedia).not.toHaveBeenCalled();

    const f3 = await tg.pushLiveViewFrame({
      chatId: "123456789",
      pngBytes: bytes,
      pixelDiffRatio: 0.08, // meaningful UI change -> edit in place!
      caption: "Step 2",
    });
    expect(f3.mode).toBe("edited_in_place");
    expect(editMessageMedia).toHaveBeenCalledWith("123456789", 777, bytes, "Step 2");

    // 50 MB limit enforcement
    await expect(
      tg.sendFileToOwner({
        chatId: "123456789",
        filename: "huge.bin",
        bytes: new Uint8Array(TELEGRAM_BOT_MAX_FILE_BYTES + 1),
      }),
    ).rejects.toThrow("50 MB");
  });

  it("extracts BotFather token cleanly in automated wizard", () => {
    const sample =
      "Done! Congratulations on your new bot. Use this token to access the HTTP API:\n7912345678:AAH1234567890abcdefGHIJKLMNopqrstuv\nKeep your token secure.";
    expect(extractBotFatherToken(sample)).toBe("7912345678:AAH1234567890abcdefGHIJKLMNopqrstuv");

    const auto = new BotFatherAutomator("Noda Agent");
    expect(auto.startAutomatedFlow().step).toBe("waiting_for_user_login_2fa");
    const done = auto.ingestBotFatherReply(sample, "123456789");
    expect(done.step).toBe("completed");
    expect(done.verifiedOwnerUserId).toBe("123456789");
  });
});
