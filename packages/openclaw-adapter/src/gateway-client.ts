/**
 * Typed OpenClaw Gateway WebSocket RPC Client.
 *
 * Connects over localhost loopback (`ws://127.0.0.1:18789`) using OpenClaw's operator
 * handshake and exposes typed helpers for chats, Dots (multi-agent SOUL.md / AGENTS.md),
 * parallel sub-agents, cron automations, skills, and immediate run cancellation (kill-switch).
 */

export interface GatewayRpcFrame {
  type: "req" | "res" | "event";
  id?: string;
  method?: string;
  event?: string;
  params?: Record<string, unknown>;
  ok?: boolean;
  payload?: unknown;
  error?: { code: string; message: string };
}

export interface GatewayClientOptions {
  url: string;
  token?: string;
  clientName?: string;
  clientVersion?: string;
}

export interface OpenClawAgentConfig {
  id: string;
  name: string;
  workspaceDir: string;
  model: string;
  soulMd: string;
  agentsMd: string;
}

export interface OpenClawCronJob {
  id: string;
  name: string;
  cron: string;
  timezone: string;
  agentId: string;
  prompt: string;
  enabled: boolean;
}

export class OpenClawGatewayClient {
  private readonly options: Required<GatewayClientOptions>;
  private nextSeq = 1;
  private connected = false;
  private readonly sentFrames: GatewayRpcFrame[] = [];

  constructor(options: GatewayClientOptions) {
    this.options = {
      url: options.url,
      token: options.token ?? "",
      clientName: options.clientName ?? "noda-desktop",
      clientVersion: options.clientVersion ?? "0.1.0",
    };
  }

  /** Build the OpenClaw Gateway connect handshake frame declaring operator role & scopes. */
  buildConnectHandshake(): GatewayRpcFrame {
    return {
      type: "req",
      id: this.nextId(),
      method: "connect",
      params: {
        role: "operator",
        scopes: [
          "operator.read",
          "operator.write",
          "operator.approvals",
          "operator.agents",
          "operator.cron",
        ],
        client: {
          name: this.options.clientName,
          version: this.options.clientVersion,
          platform: "windows",
        },
        auth: this.options.token ? { token: this.options.token } : undefined,
      },
    };
  }

  /** Build an RPC frame to send a chat prompt to a specific Dot/agent with optional dry-run mode. */
  buildSendChatRequest(params: {
    sessionKey: string;
    agentId: string;
    message: string;
    model?: string;
    dryRun?: boolean;
    memoryContext?: string;
  }): GatewayRpcFrame {
    const frame: GatewayRpcFrame = {
      type: "req",
      id: this.nextId(),
      method: "chat.send",
      params: {
        sessionKey: params.sessionKey,
        agentId: params.agentId,
        message: params.message,
        model: params.model,
        metadata: {
          nodaDryRun: Boolean(params.dryRun),
          nodaMemoryInjected: Boolean(params.memoryContext),
        },
        systemContext: params.memoryContext,
      },
    };
    this.sentFrames.push(frame);
    return frame;
  }

  /** Build an RPC frame to spawn a parallel sub-agent under OpenClaw's multi-agent router. */
  buildSpawnSubAgentRequest(params: {
    parentSessionKey: string;
    agentId: string;
    task: string;
    isolatedWorktree?: boolean;
  }): GatewayRpcFrame {
    const frame: GatewayRpcFrame = {
      type: "req",
      id: this.nextId(),
      method: "subagents.spawn",
      params: {
        parentSessionKey: params.parentSessionKey,
        agentId: params.agentId,
        task: params.task,
        worktree: params.isolatedWorktree ?? true,
      },
    };
    this.sentFrames.push(frame);
    return frame;
  }

  /** Immediate Kill-Switch abort frame cancelling active agent runs & tool loops. */
  buildAbortRunRequest(sessionKey: string, reason = "User triggered Noda Mini-HUD Kill-Switch"): GatewayRpcFrame {
    const frame: GatewayRpcFrame = {
      type: "req",
      id: this.nextId(),
      method: "chat.abort",
      params: { sessionKey, reason },
    };
    this.sentFrames.push(frame);
    return frame;
  }

  /** Pause / resume frame for Escape hotkey control (pauses without aborting). */
  buildPauseToggleRequest(sessionKey: string, paused: boolean): GatewayRpcFrame {
    const frame: GatewayRpcFrame = {
      type: "req",
      id: this.nextId(),
      method: paused ? "session.pause" : "session.resume",
      params: { sessionKey },
    };
    this.sentFrames.push(frame);
    return frame;
  }

  /** Upsert a scheduled automation into OpenClaw's native cron scheduler with explicit local timezone. */
  buildCronUpsertRequest(job: OpenClawCronJob): GatewayRpcFrame {
    const frame: GatewayRpcFrame = {
      type: "req",
      id: this.nextId(),
      method: "cron.upsert",
      params: { ...job },
    };
    this.sentFrames.push(frame);
    return frame;
  }

  /** Generate OpenClaw native Ollama provider config (strictly NO `/v1` suffix so tool calling works). */
  static buildOllamaProviderConfig(baseUrl = "http://127.0.0.1:11434", primaryModel = "qwen3.5:9b") {
    const cleanUrl = baseUrl.replace(/\/+$/, "").replace(/\/v1$/i, "");
    return {
      models: {
        default: `ollama/${primaryModel}`,
        providers: {
          ollama: {
            baseUrl: cleanUrl,
            api: "ollama-native",
          },
        },
      },
      skills: {
        // Noda ships with zero pre-installed bloat skills
        bundled: [],
        allowEmptyBase: true,
      },
      compaction: {
        enabled: true,
        reserveTokens: 1536,
      },
      loopDetection: {
        enabled: true,
      },
    };
  }

  isConnected(): boolean {
    return this.connected;
  }

  markConnected(state: boolean): void {
    this.connected = state;
  }

  getRecordedFrames(): readonly GatewayRpcFrame[] {
    return this.sentFrames;
  }

  private nextId(): string {
    return `noda_rpc_${this.nextSeq++}`;
  }
}
