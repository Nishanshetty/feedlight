import { Store } from "@tauri-apps/plugin-store";
import { invoke } from "@tauri-apps/api/core";
import { DIGEST_LANGUAGE_AUTO } from "./digest-language";

const STORE_PATH = "settings.json";
let _store: Store | null = null;

async function getStore(): Promise<Store> {
  if (!_store) {
    _store = await Store.load(STORE_PATH);
  }
  return _store;
}

/**
 * Whether a key is saved, without reading it. Reading a keychain secret can
 * make macOS ask for the user's password (every time, in a dev build); this
 * check never does, and the secret never reaches the interface. The key itself
 * is read in Rust when a request needs it.
 */
async function hasCredential(key: string): Promise<boolean> {
  return invoke<boolean>("has_credential", { key });
}

export function hasYouTubeApiKey(): Promise<boolean> {
  return hasCredential("youtube_api_key");
}

export async function getYouTubeApiKey(): Promise<string> {
  return (
    (await invoke<string | null>("get_credential", {
      key: "youtube_api_key",
    })) ?? ""
  );
}

export async function setYouTubeApiKey(key: string): Promise<void> {
  await invoke("set_credential", { key: "youtube_api_key", value: key });
}

// ── Read-aloud (TTS) ──────────────────────────────────────────────────────────

/** Google Cloud TTS API key — stored in the OS keychain, not the plaintext store. */
export function hasGoogleTtsApiKey(): Promise<boolean> {
  return hasCredential("gcp_tts_api_key");
}

export async function setGoogleTtsApiKey(key: string): Promise<void> {
  await invoke("set_credential", { key: "gcp_tts_api_key", value: key });
}

/** Which voice engine read-aloud uses. "system" = free built-in Web Speech. */
export type TtsEngine = "system" | "google" | "elevenlabs";

export async function getTtsEngine(): Promise<TtsEngine> {
  const store = await getStore();
  const v = await store.get<string>("tts_engine");
  return v === "google" || v === "elevenlabs" ? v : "system";
}

export async function setTtsEngine(engine: TtsEngine): Promise<void> {
  const store = await getStore();
  await store.set("tts_engine", engine);
  await store.save();
}

/**
 * The macOS voice the free engine prefers (a `voiceURI`), or "" for automatic:
 * the best installed voice for each article's language.
 */
export async function getSystemVoice(): Promise<string> {
  const store = await getStore();
  return (await store.get<string>("tts_system_voice")) ?? "";
}

export async function setSystemVoice(voiceUri: string): Promise<void> {
  const store = await getStore();
  await store.set("tts_system_voice", voiceUri);
  await store.save();
}

export type GoogleTtsVoice = { name: string; lang: string };

export async function getGoogleTtsVoice(): Promise<GoogleTtsVoice | null> {
  const store = await getStore();
  const name = await store.get<string>("tts_voice");
  const lang = await store.get<string>("tts_voice_lang");
  return name && lang ? { name, lang } : null;
}

export async function setGoogleTtsVoice(voice: GoogleTtsVoice): Promise<void> {
  const store = await getStore();
  await store.set("tts_voice", voice.name);
  await store.set("tts_voice_lang", voice.lang);
  await store.save();
}

// ── ElevenLabs ────────────────────────────────────────────────────────────────

/** ElevenLabs API key — stored in the OS keychain, not the plaintext store. */
export function hasElevenLabsApiKey(): Promise<boolean> {
  return hasCredential("elevenlabs_api_key");
}

export async function setElevenLabsApiKey(key: string): Promise<void> {
  await invoke("set_credential", { key: "elevenlabs_api_key", value: key });
}

export type ElevenLabsVoice = { id: string; name: string };

export async function getElevenLabsVoice(): Promise<ElevenLabsVoice | null> {
  const store = await getStore();
  const id = await store.get<string>("elevenlabs_voice_id");
  const name = await store.get<string>("elevenlabs_voice_name");
  return id ? { id, name: name ?? id } : null;
}

export async function setElevenLabsVoice(
  voice: ElevenLabsVoice,
): Promise<void> {
  const store = await getStore();
  await store.set("elevenlabs_voice_id", voice.id);
  await store.set("elevenlabs_voice_name", voice.name);
  await store.save();
}

export const ELEVENLABS_DEFAULT_MODEL = "eleven_turbo_v2_5";

export async function getElevenLabsModel(): Promise<string> {
  const store = await getStore();
  return (
    (await store.get<string>("elevenlabs_model")) ?? ELEVENLABS_DEFAULT_MODEL
  );
}

export async function setElevenLabsModel(model: string): Promise<void> {
  const store = await getStore();
  await store.set("elevenlabs_model", model);
  await store.save();
}

/**
 * Background auto-refresh interval, in seconds. `0` means manual only
 * (auto-refresh disabled). Defaults to 3600 (1 hour). Read by the Rust crawler,
 * which also refreshes at launch unless set to manual only.
 */
export async function getRefreshIntervalSecs(): Promise<number> {
  const store = await getStore();
  const v = await store.get<number>("refresh_interval_secs");
  return typeof v === "number" && v >= 0 ? v : 3600;
}

export async function setRefreshIntervalSecs(secs: number): Promise<void> {
  const store = await getStore();
  await store.set("refresh_interval_secs", secs);
  await store.save();
}

const DAILY_TIME = /^([01]\d|2[0-3]):[0-5]\d$/;

/**
 * Local time ("HH:MM") for refreshing once a day, or `null` when refreshing on
 * an interval. When set, the Rust crawler refreshes once after this time each
 * day (and on launch) instead of every `refresh_interval_secs`.
 */
export async function getRefreshDailyAt(): Promise<string | null> {
  const store = await getStore();
  const v = await store.get<string>("refresh_daily_at");
  return typeof v === "string" && DAILY_TIME.test(v) ? v : null;
}

export async function setRefreshDailyAt(at: string | null): Promise<void> {
  if (at !== null && !DAILY_TIME.test(at)) {
    throw new Error(`Expected a time like "07:00", got "${at}"`);
  }
  const store = await getStore();
  if (at === null) await store.delete("refresh_daily_at");
  else await store.set("refresh_daily_at", at);
  await store.save();
}

/**
 * Whether the app checks GitHub for a new version on launch (at most once a
 * day). On by default; the only request the app makes on its own besides
 * fetching feeds. See src/lib/updater.ts.
 */
export async function getAutoUpdateCheck(): Promise<boolean> {
  const store = await getStore();
  const v = await store.get<boolean>("auto_update_check");
  return typeof v === "boolean" ? v : true;
}

export async function setAutoUpdateCheck(enabled: boolean): Promise<void> {
  const store = await getStore();
  await store.set("auto_update_check", enabled);
  await store.save();
}

/**
 * Whether AI assistants (Claude Desktop, Claude Code, …) may read the library
 * through the bundled feedlight-mcp server. Off by default; turning it on asks
 * for consent first. Read by feedlight-mcp itself on every request, so keep
 * the key in sync with src-tauri/crates/feedlight-mcp/src/paths.rs.
 */
export async function getMcpEnabled(): Promise<boolean> {
  const store = await getStore();
  return (await store.get<boolean>("mcp_enabled")) === true;
}

export async function setMcpEnabled(enabled: boolean): Promise<void> {
  const store = await getStore();
  await store.set("mcp_enabled", enabled);
  await store.save();
}

/** Whether the Dock icon shows the unread count. On by default. */
export async function getDockBadge(): Promise<boolean> {
  const store = await getStore();
  const v = await store.get<boolean>("dock_badge");
  return typeof v === "boolean" ? v : true;
}

export async function setDockBadge(enabled: boolean): Promise<void> {
  const store = await getStore();
  await store.set("dock_badge", enabled);
  await store.save();
}

/**
 * Whether a background refresh that finds new articles shows a macOS banner
 * while Feedlight isn't focused. Off by default. Read by Rust (notify.rs).
 */
export async function getNotifyNewArticles(): Promise<boolean> {
  const store = await getStore();
  const v = await store.get<boolean>("notify_new_articles");
  return typeof v === "boolean" ? v : false;
}

export async function setNotifyNewArticles(enabled: boolean): Promise<void> {
  const store = await getStore();
  await store.set("notify_new_articles", enabled);
  await store.save();
}

/** When the last automatic update check ran, in ms since the epoch; 0 if never. */
export async function getLastUpdateCheck(): Promise<number> {
  const store = await getStore();
  const v = await store.get<number>("update_last_checked");
  return typeof v === "number" && v > 0 ? v : 0;
}

export async function setLastUpdateCheck(ms: number): Promise<void> {
  const store = await getStore();
  await store.set("update_last_checked", ms);
  await store.save();
}

export async function getObsidianVaultPath(): Promise<string> {
  const store = await getStore();
  return (await store.get<string>("obsidian_vault_path")) ?? "";
}

export async function setObsidianVaultPath(path: string): Promise<void> {
  const store = await getStore();
  await store.set("obsidian_vault_path", path);
  await store.save();
}

// ── AI ────────────────────────────────────────────────────────────────────────

/**
 * Which backend answers AI requests. Mirrors `AiProvider` in Rust. It was
 * "ollama" while the Local provider could only mean Ollama; "local" is the
 * name that covers both protocols.
 */
export type AiProvider = "local" | "gemini";

/**
 * Which wire protocol the Local provider speaks. Mirrors `LocalProtocol` in
 * Rust. "ollama" is the default so configs written before this existed are
 * read unchanged; "openai" covers llama.cpp's server, vLLM, LM Studio,
 * OpenRouter and Ollama's own `/v1` shim.
 */
export type LocalProtocol = "ollama" | "openai";

/**
 * Both providers are configured independently and persist side by side, so
 * switching back and forth doesn't lose the other one's setup.
 */
export type AiSettings = {
  enabled: boolean;
  provider: AiProvider;
  localProtocol: LocalProtocol;
  localApiUrl: string;
  localModel: string;
  geminiModel: string;
  /**
   * Language the Digest answers in: `DIGEST_LANGUAGE_AUTO`, or a code from
   * `getDigestLanguages()`. Kept in Settings rather than chosen per Digest,
   * because a reader who reads one language gets to decide it once.
   */
  digestLanguage: string;
};

export const GEMINI_DEFAULT_MODEL = "gemini-3.6-flash";

const AI_DEFAULTS: AiSettings = {
  enabled: false,
  provider: "local",
  localProtocol: "ollama",
  localApiUrl: "http://localhost:11434",
  localModel: "llama3.2",
  geminiModel: GEMINI_DEFAULT_MODEL,
  digestLanguage: DIGEST_LANGUAGE_AUTO,
};

/**
 * The subset of settings an AI command needs — what the Rust `AiConfig`
 * deserializes. Gemini's key is read from the keychain in Rust, so it is
 * deliberately absent here.
 */
export type AiConfig = {
  provider: AiProvider;
  model: string;
  baseUrl?: string;
  protocol: LocalProtocol;
};

/** One Gemini model the saved key can use, mirroring `GeminiModel` in Rust. */
export type GeminiModel = {
  name: string;
  displayName?: string;
};

/**
 * One model the Local provider offers, mirroring `LocalModel` in Rust. Only
 * `name` is guaranteed: Ollama reports size and quantisation, an
 * OpenAI-compatible server usually reports nothing but the id.
 */
export type LocalModel = {
  name: string;
  sizeMb?: number;
  parameterSize?: string;
  quantization?: string;
  modifiedAt?: string;
  contextLength?: number;
};

export function aiConfig(settings: AiSettings): AiConfig {
  return settings.provider === "gemini"
    ? {
        provider: "gemini",
        model: settings.geminiModel,
        protocol: settings.localProtocol,
      }
    : {
        provider: "local",
        model: settings.localModel,
        baseUrl: settings.localApiUrl,
        protocol: settings.localProtocol,
      };
}

/**
 * Store keys renamed as the Local provider outgrew Ollama, each with the name
 * it had before. A read falls back to the old name, a save writes the new one
 * and drops the old, so an existing install keeps its configuration on upgrade.
 */
const AI_ENABLED_KEY = "ai_enabled";
const AI_ENABLED_KEY_LEGACY = "ollama_enabled";
const LOCAL_MODEL_KEY = "local_model";
const LOCAL_MODEL_KEY_LEGACY = "ollama_model";
const LOCAL_API_URL_KEY = "local_api_url";
const LOCAL_API_URL_KEY_LEGACY = "ollama_url";

export async function getAiSettings(): Promise<AiSettings> {
  const store = await getStore();
  // "ollama" was the only non-Gemini value before the provider was renamed, so
  // reading it as Local covers old files without a migration of its own.
  const provider = await store.get<string>("ai_provider");
  return {
    enabled:
      (await store.get<boolean>(AI_ENABLED_KEY)) ??
      (await store.get<boolean>(AI_ENABLED_KEY_LEGACY)) ??
      AI_DEFAULTS.enabled,
    provider: provider === "gemini" ? "gemini" : AI_DEFAULTS.provider,
    localProtocol:
      (await store.get<string>("ai_local_protocol")) === "openai"
        ? "openai"
        : AI_DEFAULTS.localProtocol,
    localApiUrl:
      (await store.get<string>(LOCAL_API_URL_KEY)) ??
      (await store.get<string>(LOCAL_API_URL_KEY_LEGACY)) ??
      AI_DEFAULTS.localApiUrl,
    localModel:
      (await store.get<string>(LOCAL_MODEL_KEY)) ??
      (await store.get<string>(LOCAL_MODEL_KEY_LEGACY)) ??
      AI_DEFAULTS.localModel,
    geminiModel:
      (await store.get<string>("gemini_model")) ?? AI_DEFAULTS.geminiModel,
    digestLanguage:
      (await store.get<string>("digest_language"))?.trim() ||
      AI_DEFAULTS.digestLanguage,
  };
}

export async function setAiSettings(settings: AiSettings): Promise<void> {
  const store = await getStore();
  await store.set(AI_ENABLED_KEY, settings.enabled);
  await store.delete(AI_ENABLED_KEY_LEGACY);
  await store.set("ai_provider", settings.provider);
  await store.set("ai_local_protocol", settings.localProtocol);
  await store.set(LOCAL_API_URL_KEY, settings.localApiUrl);
  await store.delete(LOCAL_API_URL_KEY_LEGACY);
  await store.set(LOCAL_MODEL_KEY, settings.localModel);
  await store.delete(LOCAL_MODEL_KEY_LEGACY);
  await store.set("gemini_model", settings.geminiModel);
  await store.set(
    "digest_language",
    settings.digestLanguage || DIGEST_LANGUAGE_AUTO,
  );
  await store.save();
}

/** Gemini API key — stored in the OS keychain, not the plaintext store. */
export function hasGeminiApiKey(): Promise<boolean> {
  return hasCredential("gemini_api_key");
}

export async function setGeminiApiKey(key: string): Promise<void> {
  await invoke("set_credential", { key: "gemini_api_key", value: key });
}

/**
 * Bearer token for the OpenAI-compatible protocol — keychain, and never sent
 * over IPC with a request. The Ollama protocol has no key: its transport never
 * reads this, and Settings shows no field for it, so a token stored here simply
 * waits unused until the OpenAI protocol is selected again.
 *
 * A key saved under the name used while Local could only mean Ollama counts
 * as saved too: the Rust side moves it to the current name the first time a
 * request reads it, so an existing install does not silently lose it.
 */
const LOCAL_AI_KEY = "local_ai_api_key";
const LOCAL_AI_KEY_LEGACY = "ollama_api_key";

export async function hasLocalAiApiKey(): Promise<boolean> {
  return (
    (await hasCredential(LOCAL_AI_KEY)) ||
    (await hasCredential(LOCAL_AI_KEY_LEGACY))
  );
}

export async function setLocalAiApiKey(key: string): Promise<void> {
  await invoke("set_credential", { key: LOCAL_AI_KEY, value: key });
}

// ── Reset ───────────────────────────────────────────────────────────────────

/**
 * Resets all app settings to their defaults: clears the settings store (
 * TTS, AI, Obsidian path) and removes stored API keys from the OS keychain.
 * Does not touch feeds/articles — see `eraseAllData` in lib/db for those.
 */
export async function resetSettings(): Promise<void> {
  const store = await getStore();
  await store.clear();
  await store.save();
  await setYouTubeApiKey("");
  await setGoogleTtsApiKey("");
  await setGeminiApiKey("");
  await setLocalAiApiKey("");
  await invoke("set_credential", { key: LOCAL_AI_KEY_LEGACY, value: "" });
}
