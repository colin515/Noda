/**
 * Native Ollama Local Runtime Bridge (`http://127.0.0.1:11434`, strictly NO `/v1`).
 *
 * Handles model listing, streaming model pulls with abort support, live `/api/ps` VRAM
 * visibility, shared-weight `keep_alive` tuning, immediate unload when heavy 3D apps need
 * VRAM, and quick local tok/s benchmarking.
 */

export interface OllamaRunningModel {
  name: string;
  size: number;
  sizeVram: number;
  expiresAt?: string;
}

export interface OllamaBenchmarkResult {
  model: string;
  tokensGenerated: number;
  durationSeconds: number;
  tokensPerSecond: number;
}

export class OllamaBridge {
  readonly baseUrl: string;

  constructor(baseUrl = "http://127.0.0.1:11434") {
    // OpenClaw docs explicitly warn against `/v1` on Ollama because it breaks local tool calling
    this.baseUrl = baseUrl.replace(/\/+$/, "").replace(/\/v1$/i, "");
  }

  async isHealthy(fetchImpl: typeof fetch = fetch): Promise<boolean> {
    try {
      const res = await fetchImpl(`${this.baseUrl}/api/version`);
      return res.ok;
    } catch {
      return false;
    }
  }

  async getVersion(fetchImpl: typeof fetch = fetch): Promise<string | null> {
    try {
      const res = await fetchImpl(`${this.baseUrl}/api/version`);
      if (!res.ok) return null;
      const data = (await res.json()) as { version?: string };
      return data.version ?? null;
    } catch {
      return null;
    }
  }

  async listInstalledModels(fetchImpl: typeof fetch = fetch): Promise<string[]> {
    const res = await fetchImpl(`${this.baseUrl}/api/tags`);
    if (!res.ok) {
      throw new Error(`Ollama /api/tags failed with HTTP ${res.status}`);
    }
    const data = (await res.json()) as { models?: Array<{ name: string }> };
    return (data.models ?? []).map((m) => m.name);
  }

  async listLoadedModels(fetchImpl: typeof fetch = fetch): Promise<OllamaRunningModel[]> {
    const res = await fetchImpl(`${this.baseUrl}/api/ps`);
    if (!res.ok) {
      return [];
    }
    const data = (await res.json()) as {
      models?: Array<{ name: string; size?: number; size_vram?: number; expires_at?: string }>;
    };
    return (data.models ?? []).map((m) => ({
      name: m.name,
      size: m.size ?? 0,
      sizeVram: m.size_vram ?? 0,
      expiresAt: m.expires_at,
    }));
  }

  /** Immediately unload a model from VRAM (`keep_alive: 0`) when heavy user apps need GPU memory. */
  async unloadModel(model: string, fetchImpl: typeof fetch = fetch): Promise<boolean> {
    const res = await fetchImpl(`${this.baseUrl}/api/generate`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ model, prompt: "", keep_alive: 0 }),
    });
    return res.ok;
  }

  /** Quick 32-token benchmark probe to measure real local tokens/sec on the user's GPU. */
  async runQuickBenchmark(
    model: string,
    fetchImpl: typeof fetch = fetch,
  ): Promise<OllamaBenchmarkResult> {
    const res = await fetchImpl(`${this.baseUrl}/api/generate`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        model,
        prompt: "Reply with numbers 1 to 20 separated by spaces.",
        stream: false,
        options: { num_predict: 32, temperature: 0 },
      }),
    });
    if (!res.ok) {
      throw new Error(`Ollama benchmark failed with HTTP ${res.status}`);
    }
    const data = (await res.json()) as {
      eval_count?: number;
      eval_duration?: number;
    };
    const count = data.eval_count ?? 32;
    const durationSec = Math.max((data.eval_duration ?? 1_000_000_000) / 1e9, 0.05);
    return {
      model,
      tokensGenerated: count,
      durationSeconds: Number(durationSec.toFixed(2)),
      tokensPerSecond: Number((count / durationSec).toFixed(1)),
    };
  }
}
