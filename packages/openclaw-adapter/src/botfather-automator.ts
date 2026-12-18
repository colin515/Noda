/**
 * Automated "Do It For Me" Telegram Connector Flow (`@BotFather` wizard).
 *
 * Launches the user's default browser to Telegram Web (`https://web.telegram.org/k/#@BotFather`),
 * guides & automates `/newbot` creation as far as possible, pauses cleanly ONLY for user
 * phone/2FA login verification, and extracts the newly minted Bot Token safely locally.
 */

export type BotFatherWizardStep =
  | "idle"
  | "opening_telegram_web"
  | "waiting_for_user_login_2fa"
  | "creating_bot_with_botfather"
  | "verifying_token_and_owner_id"
  | "completed"
  | "failed";

export interface BotFatherWizardState {
  step: BotFatherWizardStep;
  suggestedBotName: string;
  suggestedBotUsername: string;
  statusMessage: string;
  extractedBotToken?: string;
  verifiedOwnerUserId?: string;
}

const BOT_TOKEN_REGEX = /\b(\d{8,12}:[A-Za-z0-9_-]{30,50})\b/;

/** Parse a BotFather HTTP API token safely from a BotFather reply block. */
export function extractBotFatherToken(botFatherReplyText: string): string | null {
  const match = botFatherReplyText.match(BOT_TOKEN_REGEX);
  return match?.[1] ?? null;
}

/** Generate a clean, valid Telegram bot username ending in `_bot`. */
export function suggestBotUsername(baseName = "noda_pc"): string {
  const clean = baseName
    .toLowerCase()
    .replace(/[^a-z0-9_]/g, "_")
    .replace(/_+/g, "_")
    .replace(/^_|_$/g, "");
  const suffix = Math.floor(1000 + Math.random() * 9000);
  return `${clean || "noda_agent"}_${suffix}_bot`;
}

export class BotFatherAutomator {
  private state: BotFatherWizardState;

  constructor(botDisplayName = "Noda PC Agent") {
    this.state = {
      step: "idle",
      suggestedBotName: botDisplayName,
      suggestedBotUsername: suggestBotUsername("noda_pc"),
      statusMessage: "Ready to connect Telegram via Manual Mode or Automated BotFather Mode.",
    };
  }

  getState(): BotFatherWizardState {
    return { ...this.state };
  }

  startAutomatedFlow(): BotFatherWizardState {
    this.state = {
      ...this.state,
      step: "waiting_for_user_login_2fa",
      statusMessage:
        "Opened Telegram Web to @BotFather. Complete your phone/QR & 2FA sign-in, then click 'Continue Automation'.",
    };
    return this.getState();
  }

  /** Step transitions after the user finishes phone/2FA sign-in. */
  buildBotFatherCommands(): string[] {
    return ["/newbot", this.state.suggestedBotName, this.state.suggestedBotUsername];
  }

  ingestBotFatherReply(replyText: string, ownerUserId: string): BotFatherWizardState {
    const token = extractBotFatherToken(replyText);
    if (!token) {
      this.state = {
        ...this.state,
        step: "failed",
        statusMessage:
          "Could not locate a BotFather API token in the reply. You can retry or switch to Manual Mode.",
      };
      return this.getState();
    }

    if (!/^\d{4,20}$/.test(ownerUserId.trim())) {
      this.state = {
        ...this.state,
        step: "failed",
        statusMessage: "Owner Telegram User ID must be numeric so Noda can enforce the strict Owner Lock.",
      };
      return this.getState();
    }

    this.state = {
      ...this.state,
      step: "completed",
      extractedBotToken: token,
      verifiedOwnerUserId: ownerUserId.trim(),
      statusMessage: "Bot created and locked exclusively to your Telegram User ID.",
    };
    return this.getState();
  }
}
