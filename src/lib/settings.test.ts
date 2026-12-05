import { beforeEach, describe, expect, it, vi } from "vitest";

// settings.ts talks to Tauri in three places: the keychain commands, the
// settings store, and nothing else. Both are replaced here so the tests can
// watch what is read and written instead of hitting a real keychain.
const keychain = new Map<string, string>();

const invoke = vi.fn(
  async (cmd: string, args: { key: string; value?: string }) => {
    if (cmd === "get_credential") return keychain.get(args.key) ?? null;
    if (cmd === "has_credential") return keychain.has(args.key);
    if (cmd === "set_credential") {
      if (!args.value) keychain.delete(args.key);
      else keychain.set(args.key, args.value);
      return undefined;
    }
    throw new Error(`unexpected command: ${cmd}`);
  },
);

const storeMap = new Map<string, unknown>();
const store = {
  get: vi.fn(async (key: string) => storeMap.get(key) ?? null),
  set: vi.fn(
    async (key: string, value: unknown) => void storeMap.set(key, value),
  ),
  delete: vi.fn(async (key: string) => void storeMap.delete(key)),
  save: vi.fn(async () => undefined),
  clear: vi.fn(async () => storeMap.clear()),
};

vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-store", () => ({
  Store: { load: async () => store },
}));

const settings = await import("./settings");

beforeEach(() => {
  keychain.clear();
  storeMap.clear();
  invoke.mockClear();
  store.get.mockClear();
  store.set.mockClear();
  store.delete.mockClear();
});

function credentialWrites() {
  return invoke.mock.calls
    .filter(([cmd]) => cmd === "set_credential")
    .map(([, args]) => args);
}

describe("aiConfig", () => {
  const base = {
    enabled: true,
    provider: "local" as const,
    localProtocol: "ollama" as const,
    localApiUrl: "http://localhost:11434",
    localModel: "llama3.2",
    geminiModel: "gemini-3.6-flash",
    digestLanguage: "auto",
  };

  it("sends the protocol to the local provider so it picks a transport", () => {
    expect(settings.aiConfig({ ...base, localProtocol: "openai" })).toEqual({
      provider: "local",
      model: "llama3.2",
      baseUrl: "http://localhost:11434",
      protocol: "openai",
    });
  });

  it("sends the protocol for Gemini too, because Rust deserializes one shape", () => {
    const config = settings.aiConfig({ ...base, provider: "gemini" });
    expect(config.provider).toBe("gemini");
    expect(config.baseUrl).toBeUndefined();
    expect(config.protocol).toBe("ollama");
  });
});

describe("saved-key checks", () => {
  function secretReads() {
    return invoke.mock.calls.filter(([cmd]) => cmd === "get_credential");
  }

  it("never read the secret, so opening Settings can't ask for a password", async () => {
    keychain.set("gemini_api_key", "secret");
    keychain.set("gcp_tts_api_key", "secret");

    await expect(settings.hasGeminiApiKey()).resolves.toBe(true);
    await expect(settings.hasGoogleTtsApiKey()).resolves.toBe(true);
    await expect(settings.hasElevenLabsApiKey()).resolves.toBe(false);
    await expect(settings.hasYouTubeApiKey()).resolves.toBe(false);

    expect(secretReads()).toEqual([]);
  });

  it("count a local key saved under the old name, without moving it", async () => {
    keychain.set("ollama_api_key", "legacy-token");

    await expect(settings.hasLocalAiApiKey()).resolves.toBe(true);

    // The Rust side moves it on first use; checking writes nothing.
    expect(credentialWrites()).toEqual([]);
    expect(secretReads()).toEqual([]);
  });

  it("count a local key under the current name", async () => {
    keychain.set("local_ai_api_key", "current-token");
    await expect(settings.hasLocalAiApiKey()).resolves.toBe(true);
  });

  it("report no local key when neither name exists", async () => {
    await expect(settings.hasLocalAiApiKey()).resolves.toBe(false);
  });
});

describe("setAiSettings", () => {
  it("persists the protocol so a restart keeps the OpenAI transport", async () => {
    await settings.setAiSettings({
      enabled: true,
      provider: "local",
      localProtocol: "openai",
      localApiUrl: "http://192.168.0.109:8080/v1",
      localModel: "qwen3.8-flash",
      geminiModel: "gemini-3.6-flash",
      digestLanguage: "auto",
    });

    await expect(settings.getAiSettings()).resolves.toMatchObject({
      localProtocol: "openai",
      localApiUrl: "http://192.168.0.109:8080/v1",
      localModel: "qwen3.8-flash",
    });
  });

  it("defaults the protocol to ollama for a settings file written before it existed", async () => {
    storeMap.set("ollama_url", "http://localhost:11434");

    await expect(settings.getAiSettings()).resolves.toMatchObject({
      provider: "local",
      localProtocol: "ollama",
    });
  });

  it("defaults the digest language to auto for a settings file written before it existed", async () => {
    await expect(settings.getAiSettings()).resolves.toMatchObject({
      digestLanguage: "auto",
    });
    // Reading alone must not write.
    expect(store.set).not.toHaveBeenCalled();
  });

  it("keeps a chosen digest language across a restart", async () => {
    await settings.setAiSettings({
      ...(await settings.getAiSettings()),
      digestLanguage: "de",
    });

    await expect(settings.getAiSettings()).resolves.toMatchObject({
      digestLanguage: "de",
    });
  });

  it("treats a blank digest language as auto rather than asking for nothing", async () => {
    storeMap.set("digest_language", "   ");

    await expect(settings.getAiSettings()).resolves.toMatchObject({
      digestLanguage: "auto",
    });
  });

  it("reads a provider saved as ollama as the Local provider", async () => {
    storeMap.set("ai_provider", "ollama");

    await expect(settings.getAiSettings()).resolves.toMatchObject({
      provider: "local",
    });

    await settings.setAiSettings(await settings.getAiSettings());
    expect(storeMap.get("ai_provider")).toBe("local");
  });

  it("reads the settings an old file saved under the ollama_ names", async () => {
    storeMap.set("ollama_enabled", true);
    storeMap.set("ollama_model", "llama3.2:latest");
    storeMap.set("ollama_url", "http://192.168.0.109:8080/v1");

    await expect(settings.getAiSettings()).resolves.toMatchObject({
      enabled: true,
      localModel: "llama3.2:latest",
      localApiUrl: "http://192.168.0.109:8080/v1",
    });
    // Reading alone must not write: getAiSettings runs on every page load.
    expect(store.set).not.toHaveBeenCalled();

    await settings.setAiSettings(await settings.getAiSettings());

    expect(storeMap.get("ai_enabled")).toBe(true);
    expect(storeMap.get("local_model")).toBe("llama3.2:latest");
    expect(storeMap.get("local_api_url")).toBe("http://192.168.0.109:8080/v1");
    expect(storeMap.has("ollama_enabled")).toBe(false);
    expect(storeMap.has("ollama_model")).toBe(false);
    expect(storeMap.has("ollama_url")).toBe(false);
  });
});

describe("resetSettings", () => {
  it("clears the local key under both names", async () => {
    keychain.set("local_ai_api_key", "current-token");
    keychain.set("ollama_api_key", "legacy-token");

    await settings.resetSettings();

    expect(keychain.size).toBe(0);
  });
});

describe("refresh schedule", () => {
  it("defaults to refreshing every hour", async () => {
    await expect(settings.getRefreshIntervalSecs()).resolves.toBe(3600);
  });

  it("keeps a chosen interval, including manual only", async () => {
    await settings.setRefreshIntervalSecs(0);
    await expect(settings.getRefreshIntervalSecs()).resolves.toBe(0);
  });

  it("saves and clears the daily time", async () => {
    await expect(settings.getRefreshDailyAt()).resolves.toBeNull();

    await settings.setRefreshDailyAt("07:30");
    await expect(settings.getRefreshDailyAt()).resolves.toBe("07:30");

    await settings.setRefreshDailyAt(null);
    expect(storeMap.has("refresh_daily_at")).toBe(false);
    await expect(settings.getRefreshDailyAt()).resolves.toBeNull();
  });

  it("rejects times the crawler can't read", async () => {
    await expect(settings.setRefreshDailyAt("7:30")).rejects.toThrow();
    await expect(settings.setRefreshDailyAt("24:00")).rejects.toThrow();
    expect(store.set).not.toHaveBeenCalled();
  });

  it("ignores a malformed stored time", async () => {
    storeMap.set("refresh_daily_at", "noon");
    await expect(settings.getRefreshDailyAt()).resolves.toBeNull();
  });
});

describe("AI assistant access", () => {
  it("is off until turned on, and saves under the key feedlight-mcp reads", async () => {
    await expect(settings.getMcpEnabled()).resolves.toBe(false);
    await settings.setMcpEnabled(true);
    expect(storeMap.get("mcp_enabled")).toBe(true);
    expect(store.save).toHaveBeenCalled();
    await expect(settings.getMcpEnabled()).resolves.toBe(true);
  });

  it("treats anything but true as off", async () => {
    storeMap.set("mcp_enabled", "yes");
    await expect(settings.getMcpEnabled()).resolves.toBe(false);
  });
});

describe("notification settings", () => {
  it("shows the Dock badge by default and remembers turning it off", async () => {
    await expect(settings.getDockBadge()).resolves.toBe(true);
    await settings.setDockBadge(false);
    await expect(settings.getDockBadge()).resolves.toBe(false);
  });

  it("keeps new-article banners off until turned on", async () => {
    await expect(settings.getNotifyNewArticles()).resolves.toBe(false);
    await settings.setNotifyNewArticles(true);
    expect(storeMap.get("notify_new_articles")).toBe(true);
    await expect(settings.getNotifyNewArticles()).resolves.toBe(true);
  });
});
