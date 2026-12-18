/**
 * Noda OpenClaw Gateway Plugin (`@noda/openclaw-plugin`).
 *
 * Uses OpenClaw's typed plugin hook surface (`api.on("before_tool_call", ...)`) to enforce:
 * 1. Noda's Host Hard Security Guard on every shell, file, registry, browser, and desktop tool call.
 * 2. Dry-Run / Preview mode for testing custom skills without executing real PC actions.
 * 3. Secret-handle enforcement (blocks raw secret exfiltration or logging).
 * 4. Plain-text Live-Trace emission for the desktop UI.
 */

import type { GuardDecision } from "@noda/shared-types";

export interface OpenClawToolCallEvent {
  sessionKey: string;
  agentId: string;
  toolName: string;
  args: Record<string, unknown>;
  dryRun?: boolean;
}

export interface OpenClawBeforeToolResult {
  block?: boolean;
  reason?: string;
  syntheticResult?: unknown;
}

export interface OpenClawPluginApi {
  on(
    hookName: "before_tool_call" | "after_tool_call" | "before_agent_reply",
    handler: (event: OpenClawToolCallEvent) => Promise<OpenClawBeforeToolResult | void> | OpenClawBeforeToolResult | void,
  ): void;
}

export type HostGuardEvaluator = (event: OpenClawToolCallEvent) => Promise<GuardDecision>;

export interface NodaPluginDeps {
  evaluateHostGuard: HostGuardEvaluator;
  onTrace?: (entry: {
    sessionKey: string;
    toolName: string;
    argsSummary: string;
    status: "ok" | "blocked" | "dry_run";
    detail: string;
  }) => void;
}

const VAULT_HANDLE_PATTERN = /\bnoda_sec_[a-f0-9]{16,}\b/i;

export function createNodaOpenClawPlugin(deps: NodaPluginDeps) {
  return {
    id: "noda-host-guard",
    name: "Noda Host Guard & Live-View Plugin",
    description:
      "Enforces Noda's unbypassable Host Security Guard, Dry-Run skill preview, Ephemeral Vault handle protection, and Live-Trace hooks.",
    register(api: OpenClawPluginApi) {
      api.on("before_tool_call", async (event) => {
        const serializedArgs = JSON.stringify(event.args ?? {});

        // 1. Dry-Run / Preview Mode: record planned action and return synthetic preview without executing
        if (event.dryRun) {
          deps.onTrace?.({
            sessionKey: event.sessionKey,
            toolName: event.toolName,
            argsSummary: serializedArgs.slice(0, 240),
            status: "dry_run",
            detail: `[DRY-RUN PREVIEW] Would invoke ${event.toolName} with ${serializedArgs.slice(0, 160)}`,
          });
          return {
            block: true,
            reason: "Dry-Run preview mode active (no PC action executed).",
            syntheticResult: {
              dryRun: true,
              plannedTool: event.toolName,
              plannedArgs: event.args,
            },
          };
        }

        // 2. Block any attempt to pass an opaque ephemeral vault handle to non-vault tools
        //    (e.g., shell echo, file write, curl, memory write)
        const isVaultFillTool = event.toolName === "noda_vault_fill";
        if (!isVaultFillTool && VAULT_HANDLE_PATTERN.test(serializedArgs)) {
          const reason =
            "Blocked by Noda Ephemeral Vault Guard: secret handles may ONLY be passed to `noda_vault_fill` for the bound domain/window.";
          deps.onTrace?.({
            sessionKey: event.sessionKey,
            toolName: event.toolName,
            argsSummary: "[REDACTED_VAULT_HANDLE]",
            status: "blocked",
            detail: reason,
          });
          return { block: true, reason };
        }

        // 3. Query Noda's compiled Rust Host Security Guard
        const decision = await deps.evaluateHostGuard(event);
        if (decision.decision === "block") {
          const reason =
            decision.reason ??
            `Blocked by Noda Hard Security Guard (${decision.rule_id ?? "POLICY_DENY"}).`;
          deps.onTrace?.({
            sessionKey: event.sessionKey,
            toolName: event.toolName,
            argsSummary: serializedArgs.slice(0, 240),
            status: "blocked",
            detail: reason,
          });
          return { block: true, reason };
        }

        deps.onTrace?.({
          sessionKey: event.sessionKey,
          toolName: event.toolName,
          argsSummary: serializedArgs.slice(0, 240),
          status: "ok",
          detail: `Approved by Noda Host Guard`,
        });
        return undefined;
      });
    },
  };
}
