/**
 * Telegram Connector Bridge (layered cleanly atop OpenClaw's grammY Telegram channel).
 *
 * Enforces:
 * 1. Strict unbypassable Owner User ID allowlist (zero unauthorized access).
 * 2. Anti-Spam Live-View: sends ONE screenshot message and updates it in-place via
 *    `editMessageMedia` ONLY when pixel-diff exceeds threshold.
 * 3. Ephemeral Vault secret ingestion: immediately calls `deleteMessage` on credential / 2FA
 *    messages the instant they are read into RAM.
 * 4. 50 MB Bot API file transfer validation.
 */

export const TELEGRAM_BOT_MAX_FILE_BYTES = 50 * 1024 * 1024; // 50 MB Bot API standard limit

export interface TelegramApiTransport {
  sendPhoto(chatId: string, pngBytes: Uint8Array, caption: string): Promise<{ messageId: number }>;
  editMessageMedia(
    chatId: string,
    messageId: number,
    pngBytes: Uint8Array,
    caption: string,
  ): Promise<void>;
  deleteMessage(chatId: string, messageId: number): Promise<void>;
  sendDocument(chatId: string, filename: string, bytes: Uint8Array, caption?: string): Promise<void>;
}

export interface IncomingTelegramMessage {
  chatId: string;
  fromUserId: string;
  messageId: number;
  text?: string;
  isExpectedVaultSecret?: boolean;
}

export class NodaTelegramBridge {
  private readonly ownerUserId: string;
  private readonly diffThreshold: number;
  private readonly transport: TelegramApiTransport;
  private readonly activeLiveViewMessageByChat = new Map<string, number>();

  constructor(opts: {
    ownerUserId: string;
    diffThreshold?: number;
    transport: TelegramApiTransport;
  }) {
    if (!/^\d{4,20}$/.test(opts.ownerUserId.trim())) {
      throw new Error("Telegram Owner User ID must be a valid numeric Telegram ID.");
    }
    this.ownerUserId = opts.ownerUserId.trim();
    this.diffThreshold = opts.diffThreshold ?? 0.015;
    this.transport = opts.transport;
  }

  /** Unbypassable Owner Lock: only the configured owner Telegram User ID can interact with Noda. */
  isAuthorizedSender(fromUserId: string): boolean {
    return fromUserId.trim() === this.ownerUserId;
  }

  /**
   * Handle an incoming message. Rejects non-owners immediately. If the message carries an
   * ephemeral login password or 2FA code, immediately calls `deleteMessage` on Telegram.
   */
  async handleIncomingMessage(
    msg: IncomingTelegramMessage,
    onVaultSecret?: (secretText: string) => Promise<void>,
  ): Promise<{ accepted: boolean; deletedAfterVaultIngest: boolean; reason?: string }> {
    if (!this.isAuthorizedSender(msg.fromUserId)) {
      return {
        accepted: false,
        deletedAfterVaultIngest: false,
        reason: "Rejected by Noda Telegram Owner Allowlist.",
      };
    }

    if (msg.isExpectedVaultSecret && msg.text) {
      try {
        await onVaultSecret?.(msg.text);
      } finally {
        // Always delete the user's credential/2FA message from Telegram chat history immediately
        await this.transport.deleteMessage(msg.chatId, msg.messageId);
      }
      return { accepted: true, deletedAfterVaultIngest: true };
    }

    return { accepted: true, deletedAfterVaultIngest: false };
  }

  /**
   * Anti-Spam Live-View publisher:
   * - First frame sends ONE photo message and caches its `messageId`.
   * - Subsequent frames only call `editMessageMedia` in-place when `pixelDiffRatio >= threshold`.
   */
  async pushLiveViewFrame(params: {
    chatId: string;
    pngBytes: Uint8Array;
    pixelDiffRatio: number;
    caption: string;
  }): Promise<{ sent: boolean; mode: "initial_photo" | "edited_in_place" | "skipped_no_change" }> {
    const existingMsgId = this.activeLiveViewMessageByChat.get(params.chatId);

    if (existingMsgId === undefined) {
      const { messageId } = await this.transport.sendPhoto(
        params.chatId,
        params.pngBytes,
        params.caption,
      );
      this.activeLiveViewMessageByChat.set(params.chatId, messageId);
      return { sent: true, mode: "initial_photo" };
    }

    if (params.pixelDiffRatio < this.diffThreshold) {
      return { sent: false, mode: "skipped_no_change" };
    }

    await this.transport.editMessageMedia(
      params.chatId,
      existingMsgId,
      params.pngBytes,
      params.caption,
    );
    return { sent: true, mode: "edited_in_place" };
  }

  resetLiveViewSession(chatId: string): void {
    this.activeLiveViewMessageByChat.delete(chatId);
  }

  /** Send a file from the PC to Telegram enforcing the 50 MB Bot API size limit. */
  async sendFileToOwner(params: {
    chatId: string;
    filename: string;
    bytes: Uint8Array;
    caption?: string;
  }): Promise<void> {
    if (params.bytes.byteLength > TELEGRAM_BOT_MAX_FILE_BYTES) {
      throw new Error(
        `File '${params.filename}' (${(params.bytes.byteLength / (1024 * 1024)).toFixed(1)} MB) exceeds Telegram's 50 MB Bot API limit.`,
      );
    }
    await this.transport.sendDocument(params.chatId, params.filename, params.bytes, params.caption);
  }
}
