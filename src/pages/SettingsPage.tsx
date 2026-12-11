import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { open } from "@tauri-apps/plugin-dialog";
import { getVersion } from "@tauri-apps/api/app";
import { Link } from "@tanstack/react-router";
import {
  getLastObsidianSyncError,
  onObsidianSyncError,
  syncAllToObsidian,
} from "../lib/obsidian-sync";
import { showDockBadge } from "../lib/hooks/use-dock-badge";
import { ModelPicker } from "../components/ModelPicker";
import {
  hasYouTubeApiKey,
  setYouTubeApiKey,
  getAiSettings,
  setAiSettings,
  aiConfig,
  hasGeminiApiKey,
  setGeminiApiKey,
  GEMINI_DEFAULT_MODEL,
  hasLocalAiApiKey,
  setLocalAiApiKey,
  getRefreshIntervalSecs,
  setRefreshIntervalSecs,
  getRefreshDailyAt,
  setRefreshDailyAt,
  getDockBadge,
  setDockBadge,
  getNotifyNewArticles,
  setNotifyNewArticles,
  getObsidianVaultPath,
  setObsidianVaultPath,
  hasGoogleTtsApiKey,
  setGoogleTtsApiKey,
  getSystemVoice,
  setSystemVoice,
  getTtsEngine,
  setTtsEngine,
  getGoogleTtsVoice,
  setGoogleTtsVoice,
  hasElevenLabsApiKey,
  setElevenLabsApiKey,
  getElevenLabsVoice,
  setElevenLabsVoice,
  getElevenLabsModel,
  setElevenLabsModel,
  ELEVENLABS_DEFAULT_MODEL,
  resetSettings,
  getAutoUpdateCheck,
  setAutoUpdateCheck,
  getMcpEnabled,
  setMcpEnabled,
  type AiSettings,
  type AiProvider,
  type LocalProtocol,
  type TtsEngine,
  type LocalModel,
  type GeminiModel,
} from "../lib/settings";
import {
  DIGEST_LANGUAGE_AUTO,
  digestLanguageName,
  getDigestLanguages,
  type DigestLanguage,
} from "../lib/digest-language";
import { eraseAllData } from "../lib/db";
import {
  claudeCodeCommand,
  getMcpServerInfo,
  mcpServersJson,
  type McpServerInfo,
} from "../lib/mcp";
import {
  audioUrlFromBase64,
  langBase,
  loadSystemVoices,
  voiceQuality,
  type SystemVoice,
} from "../lib/tts-voice";
import { exportFeedsToOpml } from "../lib/opml";
import {
  BUG_REPORT_URL,
  checkForUpdateNow,
  DISCUSSIONS_URL,
  DOCS_URL,
  installUpdate,
  updatesDisabled,
  type Update,
} from "../lib/updater";

type SaveState = "idle" | "saving" | "saved" | "error";

function SettingField({
  label,
  description,
  value,
  onChange,
  onSave,
  placeholder,
  type = "text",
  saveState,
}: {
  label: string;
  description: string;
  value: string;
  onChange: (v: string) => void;
  onSave: () => void;
  placeholder: string;
  type?: string;
  saveState: SaveState;
}) {
  return (
    <div className="border border-outline-variant p-5 space-y-3">
      <div>
        <p className="text-sm font-headline font-semibold text-on-surface">
          {label}
        </p>
        <p className="text-xs font-body text-on-surface-variant mt-0.5">
          {description}
        </p>
      </div>
      <div className="flex gap-2">
        {type === "textarea" ? (
          <textarea
            value={value}
            onChange={(e) => onChange(e.target.value)}
            placeholder={placeholder}
            rows={4}
            className="flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface placeholder-outline focus:outline-none focus:ring-1 focus:ring-primary resize-y"
          />
        ) : (
          <input
            type={type}
            value={value}
            onChange={(e) => onChange(e.target.value)}
            placeholder={placeholder}
            className="flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface placeholder-outline focus:outline-none focus:ring-1 focus:ring-primary"
          />
        )}
        <button
          onClick={onSave}
          disabled={saveState === "saving"}
          className="shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90 disabled:opacity-40"
        >
          {saveState === "saving"
            ? "Saving…"
            : saveState === "saved"
              ? "Saved ✓"
              : saveState === "error"
                ? "Error"
                : "Save"}
        </button>
      </div>
    </div>
  );
}

const SYNC_PRESETS: { label: string; secs: number }[] = [
  { label: "Manual only", secs: 0 },
  { label: "Every 15 minutes", secs: 900 },
  { label: "Every 30 minutes", secs: 1800 },
  { label: "Every hour", secs: 3600 },
  { label: "Every 3 hours", secs: 10800 },
  { label: "Every 6 hours", secs: 21600 },
];

const DEFAULT_DAILY_AT = "07:00";
const DAY_SECS = 86_400;

function FeedSyncingSection() {
  const [secs, setSecs] = useState(3600);
  const [dailyAt, setDailyAt] = useState<string | null>(null);
  const [isCustom, setIsCustom] = useState(false);
  const [customMins, setCustomMins] = useState("30");

  useEffect(() => {
    Promise.all([getRefreshIntervalSecs(), getRefreshDailyAt()])
      .then(([s, at]) => {
        setSecs(s);
        // Daily only applies while auto-refresh is on.
        if (at !== null && s > 0) {
          setDailyAt(at);
        } else if (!SYNC_PRESETS.some((p) => p.secs === s)) {
          setIsCustom(true);
          setCustomMins(String(Math.max(1, Math.round(s / 60))));
        }
      })
      .catch(console.error);
  }, []);

  function save(next: number) {
    setSecs(next);
    setDailyAt(null);
    setRefreshDailyAt(null)
      .then(() => setRefreshIntervalSecs(next))
      .catch(console.error);
  }

  function saveDaily(at: string) {
    setDailyAt(at);
    setIsCustom(false);
    setSecs(DAY_SECS);
    // The interval is a fallback for builds that don't know `refresh_daily_at`.
    setRefreshDailyAt(at)
      .then(() => setRefreshIntervalSecs(DAY_SECS))
      .catch(console.error);
  }

  function onSelect(value: string) {
    if (value === "daily") {
      saveDaily(dailyAt ?? DEFAULT_DAILY_AT);
    } else if (value === "custom") {
      const mins = secs > 0 ? Math.max(1, Math.round(secs / 60)) : 30;
      setIsCustom(true);
      setCustomMins(String(mins));
      save(mins * 60);
    } else {
      setIsCustom(false);
      save(Number(value));
    }
  }

  function saveCustom() {
    const mins = Math.max(1, Math.floor(Number(customMins) || 0));
    setCustomMins(String(mins));
    save(mins * 60);
  }

  return (
    <section className="space-y-3">
      <h2 className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-outline">
        Feed Syncing
      </h2>
      <div className="border border-outline-variant p-5 space-y-3">
        <div>
          <p className="text-sm font-headline font-semibold text-on-surface">
            Auto-refresh
          </p>
          <p className="text-xs font-body text-on-surface-variant mt-0.5">
            How often Feedlight checks your feeds for new articles. It also
            checks when it opens, and catches up after your Mac wakes if a check
            was missed. "Manual only" turns all of this off — you can still
            refresh anytime with the toolbar button. Changes take effect within
            a minute.
          </p>
        </div>
        <select
          value={
            dailyAt !== null ? "daily" : isCustom ? "custom" : String(secs)
          }
          onChange={(e) => onSelect(e.target.value)}
          className="w-full ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface focus:outline-none focus:ring-1 focus:ring-primary"
        >
          {SYNC_PRESETS.map((p) => (
            <option key={p.secs} value={p.secs}>
              {p.label}
            </option>
          ))}
          <option value="daily">Once a day…</option>
          <option value="custom">Custom…</option>
        </select>
        {dailyAt !== null && (
          <div className="flex items-center gap-2">
            <span className="text-xs font-body text-on-surface-variant">
              at
            </span>
            <input
              type="time"
              value={dailyAt}
              onChange={(e) => {
                if (e.target.value) saveDaily(e.target.value);
              }}
              className="ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface focus:outline-none focus:ring-1 focus:ring-primary"
            />
          </div>
        )}
        {isCustom && (
          <div className="flex items-center gap-2">
            <input
              type="number"
              min={1}
              value={customMins}
              onChange={(e) => setCustomMins(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") saveCustom();
              }}
              className="w-24 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface focus:outline-none focus:ring-1 focus:ring-primary"
            />
            <span className="text-xs font-body text-on-surface-variant">
              minutes
            </span>
            <button
              onClick={saveCustom}
              className="ml-auto shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90"
            >
              Set
            </button>
          </div>
        )}
      </div>
    </section>
  );
}

function NotificationSwitch({
  checked,
  label,
  onToggle,
}: {
  checked: boolean;
  label: string;
  onToggle: () => void;
}) {
  return (
    <button
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={onToggle}
      className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 focus:outline-none focus:ring-2 focus:ring-primary focus:ring-offset-2 ${checked ? "bg-primary" : "bg-outline/30"}`}
    >
      <span
        className={`pointer-events-none inline-block h-5 w-5 rounded-full bg-white shadow ring-0 transition-transform duration-200 ${checked ? "translate-x-5" : "translate-x-0"}`}
      />
    </button>
  );
}

function NotificationsSection() {
  const [badge, setBadge] = useState(true);
  const [banners, setBanners] = useState(false);

  useEffect(() => {
    getDockBadge().then(setBadge).catch(console.error);
    getNotifyNewArticles().then(setBanners).catch(console.error);
  }, []);

  async function toggleBadge() {
    const next = !badge;
    setBadge(next);
    try {
      await setDockBadge(next);
      // Turning it on shows the count the next time the feed list loads.
      if (!next) await showDockBadge(0);
    } catch (e) {
      console.error(e);
      setBadge(!next);
    }
  }

  async function toggleBanners() {
    const next = !banners;
    setBanners(next);
    try {
      await setNotifyNewArticles(next);
    } catch (e) {
      console.error(e);
      setBanners(!next);
    }
  }

  return (
    <section className="space-y-3">
      <h2 className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-outline">
        Notifications
      </h2>

      <div className="border border-outline-variant p-5 flex items-center justify-between gap-4">
        <div>
          <p className="text-sm font-headline font-semibold text-on-surface">
            Unread Count on Dock Icon
          </p>
          <p className="text-xs font-body text-on-surface-variant mt-0.5">
            Shows how many articles you haven&apos;t read yet on
            Feedlight&apos;s Dock icon.
          </p>
        </div>
        <NotificationSwitch
          checked={badge}
          label="Show unread count on the Dock icon"
          onToggle={toggleBadge}
        />
      </div>

      <div className="border border-outline-variant p-5 space-y-3">
        <div className="flex items-center justify-between gap-4">
          <div>
            <p className="text-sm font-headline font-semibold text-on-surface">
              New Article Notifications
            </p>
            <p className="text-xs font-body text-on-surface-variant mt-0.5">
              When a background refresh finds new articles while Feedlight
              isn&apos;t the active window, show one summary notification. Needs
              auto-refresh to be on. Notifications appear only while Feedlight
              is in the background. Manage or allow them in System Settings →
              Notifications.
            </p>
          </div>
          <NotificationSwitch
            checked={banners}
            label="Notify about new articles"
            onToggle={toggleBanners}
          />
        </div>
      </div>
    </section>
  );
}

type AiCheckState = "idle" | "checking" | "ok" | "error";

const AI_PROVIDERS: {
  value: AiProvider;
  label: string;
  description: string;
}[] = [
  { value: "local", label: "Local", description: "Your machine · private" },
  { value: "gemini", label: "Gemini", description: "Google · API key" },
];

const LOCAL_PROTOCOLS: {
  value: LocalProtocol;
  label: string;
  description: string;
}[] = [
  { value: "ollama", label: "Ollama", description: "/api/chat · port 11434" },
  {
    value: "openai",
    label: "OpenAI-compatible",
    description: "/v1/chat/completions · llama.cpp, vLLM, LM Studio",
  },
];

/** Suggestions shown until Google's own list loads (no key yet, or the request
 *  failed). The field stays free-text either way. */
const GEMINI_FALLBACK_MODELS: { value: string; hint: string }[] = [
  { value: "gemini-3.6-flash", hint: "Balanced — good default" },
  { value: "gemini-3.5-flash-lite", hint: "Fastest and cheapest" },
  { value: "gemini-2.5-pro", hint: "Most capable, slower" },
];

/** Decoration for the Local model picker: "3B Q4_0 · 2.0 GB". Most servers
 *  report only a name, in which case this is empty. */
function modelHint(m: LocalModel): string {
  const spec = [m.parameterSize, m.quantization].filter(Boolean).join(" ");
  const size = m.sizeMb ? `${(m.sizeMb / 1024).toFixed(1)} GB` : "";
  return [spec, size].filter(Boolean).join(" · ");
}

function AiSection() {
  const [settings, setSettings] = useState<AiSettings>({
    enabled: false,
    provider: "local",
    localProtocol: "ollama",
    localApiUrl: "http://localhost:11434",
    localModel: "llama3.2",
    geminiModel: GEMINI_DEFAULT_MODEL,
    digestLanguage: DIGEST_LANGUAGE_AUTO,
  });
  const [saveState, setSaveState] = useState<SaveState>("idle");
  const [checkState, setCheckState] = useState<AiCheckState>("idle");
  const [checkMessage, setCheckMessage] = useState("");
  const [geminiKey, setGeminiKey] = useState("");
  const [hasGeminiKey, setHasGeminiKey] = useState(false);
  const [localKey, setLocalKey] = useState("");
  const [hasLocalKey, setHasLocalKey] = useState(false);
  const [keySaveState, setKeySaveState] = useState<SaveState>("idle");
  const [localModels, setLocalModels] = useState<LocalModel[] | null>(null);
  const [modelsState, setModelsState] = useState<"idle" | "loading" | "error">(
    "idle",
  );
  const [modelsMessage, setModelsMessage] = useState("");
  // The languages the app can both ask for and recognize, which is the list
  // Rust holds. Null until it lands, so the picker never shows a guess.
  const [digestLanguages, setDigestLanguages] = useState<
    DigestLanguage[] | null
  >(null);
  // Id of the latest model-list request; anything older that lands late is
  // dropped instead of overwriting the list for the protocol now selected.
  const modelsRequestRef = useRef(0);
  const [geminiModels, setGeminiModels] = useState<GeminiModel[] | null>(null);
  const [geminiModelsState, setGeminiModelsState] = useState<
    "idle" | "loading" | "error"
  >("idle");
  const [geminiModelsMessage, setGeminiModelsMessage] = useState("");
  // Same guard as the Local list: a save-key reload and a Reload click can
  // overlap, and only the latest answer should land.
  const geminiModelsRequestRef = useRef(0);

  useEffect(() => {
    getAiSettings()
      .then((loaded) => {
        setSettings(loaded);
        // One listing per settings load, keyed to the URL as saved — typing a
        // new URL reloads the list on blur instead of on every keystroke.
        if (loaded.provider === "local")
          loadLocalModels(loaded.localApiUrl, loaded.localProtocol);
        // Only with a key saved: listing reads it from the keychain, and
        // without one there is nothing to list.
        if (loaded.provider === "gemini")
          hasGeminiApiKey()
            .then((has) => {
              if (has) loadGeminiModels();
            })
            .catch(console.error);
      })
      .catch(console.error);
    // Only whether a key exists — never the key itself, so the secret stays out
    // of component state and the DOM.
    hasGeminiApiKey().then(setHasGeminiKey).catch(console.error);
    hasLocalAiApiKey().then(setHasLocalKey).catch(console.error);
    getDigestLanguages().then(setDigestLanguages).catch(console.error);
  }, []);

  async function save(updated: AiSettings) {
    setSaveState("saving");
    try {
      await setAiSettings(updated);
      setSaveState("saved");
      setTimeout(() => setSaveState("idle"), 2000);
    } catch {
      setSaveState("error");
    }
  }

  async function saveKey(provider: AiProvider) {
    const trimmed = (provider === "gemini" ? geminiKey : localKey).trim();
    if (!trimmed) return;
    setKeySaveState("saving");
    try {
      if (provider === "gemini") {
        await setGeminiApiKey(trimmed);
        setHasGeminiKey(true);
        setGeminiKey("");
        void loadGeminiModels();
      } else {
        await setLocalAiApiKey(trimmed);
        setHasLocalKey(true);
        setLocalKey("");
      }
      setKeySaveState("saved");
      setCheckState("idle");
      setCheckMessage("");
      setTimeout(() => setKeySaveState("idle"), 2000);
      // Saving a key is only half the action. Verify it against the provider
      // right away, so the verdict lands in the ✓/✗ line instead of waiting
      // for a Test click — and so a wrong key is visible before an article is
      // opened and its key points fail.
      await checkConnection();
    } catch {
      setKeySaveState("error");
    }
  }

  /** An OpenAI-compatible server that turns out not to need a key after all. */
  async function clearLocalKey() {
    setKeySaveState("saving");
    try {
      await setLocalAiApiKey("");
      setHasLocalKey(false);
      setLocalKey("");
      setKeySaveState("saved");
      setTimeout(() => setKeySaveState("idle"), 2000);
      // Same reasoning as saving: an instance that does need a key now fails
      // visibly, rather than at the next key points request.
      await checkConnection();
    } catch {
      setKeySaveState("error");
    }
  }

  /** Lists whatever models the Local provider exposes, over its protocol. */
  async function loadLocalModels(
    url = settings.localApiUrl,
    protocol = settings.localProtocol,
  ) {
    // Mount, protocol clicks, URL blur and Reload all call this, and the slowest
    // answer would otherwise win: click OpenAI-compatible, then quickly Ollama,
    // and the picker could show the OpenAI list under the Ollama protocol.
    const requestId = ++modelsRequestRef.current;
    setModelsState("loading");
    setModelsMessage("");
    try {
      const list = await invoke<LocalModel[]>("list_local_models", {
        baseUrl: url,
        protocol,
      });
      if (requestId !== modelsRequestRef.current) return;
      setLocalModels(list);
      setModelsState("idle");
      setModelsMessage(
        list.length === 0
          ? "Server reachable, but it reports no models."
          : `${list.length} model${list.length === 1 ? "" : "s"} available`,
      );
    } catch (err) {
      if (requestId !== modelsRequestRef.current) return;
      setLocalModels(null);
      setModelsState("error");
      setModelsMessage(String(err));
    }
  }

  /** Lists the Gemini models the saved key can use, from Google. */
  async function loadGeminiModels() {
    const requestId = ++geminiModelsRequestRef.current;
    setGeminiModelsState("loading");
    setGeminiModelsMessage("");
    try {
      const list = await invoke<GeminiModel[]>("list_gemini_models");
      if (requestId !== geminiModelsRequestRef.current) return;
      setGeminiModels(list);
      setGeminiModelsState("idle");
      setGeminiModelsMessage(
        list.length === 0
          ? "Google reports no text models for this key."
          : `${list.length} model${list.length === 1 ? "" : "s"} available`,
      );
    } catch (err) {
      if (requestId !== geminiModelsRequestRef.current) return;
      setGeminiModels(null);
      setGeminiModelsState("error");
      setGeminiModelsMessage(String(err));
    }
  }

  async function checkLocal() {
    const models = await invoke<LocalModel[]>("list_local_models", {
      baseUrl: settings.localApiUrl,
      protocol: settings.localProtocol,
    });
    setLocalModels(models);
    const wanted = settings.localModel.trim();
    // Ollama tags are prefix-matchable ("llama3.2" finds "llama3.2:latest");
    // an OpenAI-style model id is an exact string.
    const match =
      models.find((m) => m.name === wanted) ??
      (settings.localProtocol === "ollama"
        ? models.find((m) => m.name.startsWith(wanted))
        : undefined);
    if (match) {
      setCheckMessage(`Model "${match.name}" responded to the listing`);
      setCheckState("ok");
    } else if (models.length > 0) {
      setCheckMessage(
        `Server reachable. Model "${wanted}" not found. Available: ${models
          .slice(0, 3)
          .map((m) => m.name)
          .join(", ")}`,
      );
      setCheckState("error");
    } else {
      setCheckMessage(
        "Server reachable but it reports no models. Load one, then reload the list.",
      );
      setCheckState("error");
    }
  }

  async function checkGemini() {
    await invoke("check_gemini", { config: aiConfig(settings) });
    setCheckMessage(`Model "${settings.geminiModel}" responded`);
    setCheckState("ok");
  }

  async function checkConnection() {
    setCheckState("checking");
    setCheckMessage("");
    try {
      if (settings.provider === "gemini") await checkGemini();
      else await checkLocal();
    } catch (err) {
      const msg = String(err);
      setCheckMessage(
        msg.includes("no_api_key") ? "No Gemini API key saved yet." : msg,
      );
      setCheckState("error");
    }
  }

  function update(patch: Partial<AiSettings>) {
    const next = { ...settings, ...patch };
    setSettings(next);
    setCheckState("idle");
    setCheckMessage("");
    save(next);
  }

  return (
    <section className="space-y-3">
      <h2 className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-outline">
        AI
      </h2>

      {/* Enable toggle */}
      <div className="border border-outline-variant p-5 flex items-center justify-between gap-4">
        <div>
          <p className="text-sm font-headline font-semibold text-on-surface">
            Enable AI Features
          </p>
          <p className="text-xs font-body text-on-surface-variant mt-0.5">
            Adds key points (✦ in the reader), article chat and the daily
            digest.
          </p>
        </div>
        <button
          role="switch"
          aria-checked={settings.enabled}
          onClick={() => update({ enabled: !settings.enabled })}
          className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 focus:outline-none focus:ring-2 focus:ring-primary focus:ring-offset-2 ${settings.enabled ? "bg-primary" : "bg-outline/30"}`}
        >
          <span
            className={`pointer-events-none inline-block h-5 w-5 rounded-full bg-white shadow ring-0 transition-transform duration-200 ${settings.enabled ? "translate-x-5" : "translate-x-0"}`}
          />
        </button>
      </div>

      {/* Provider picker */}
      <div className="flex gap-2">
        {AI_PROVIDERS.map((opt) => (
          <button
            key={opt.value}
            onClick={() => {
              update({ provider: opt.value });
              if (opt.value === "gemini" && hasGeminiKey && !geminiModels)
                loadGeminiModels();
            }}
            aria-pressed={settings.provider === opt.value}
            className={[
              "flex-1 px-3 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] transition-colors",
              settings.provider === opt.value
                ? "bg-primary-container text-on-primary-container"
                : "ghost-border bg-surface-container-low text-on-surface-variant hover:text-on-surface",
            ].join(" ")}
          >
            {opt.label}
            <span className="mt-0.5 block text-ui-small font-normal normal-case tracking-normal opacity-70">
              {opt.description}
            </span>
          </button>
        ))}
      </div>

      {/* Provider config */}
      <div className="border border-outline-variant p-5 space-y-4">
        {settings.provider === "local" ? (
          <>
            <div className="space-y-2">
              <p className="text-sm font-headline font-semibold text-on-surface">
                Protocol
              </p>
              <div className="flex gap-2">
                {LOCAL_PROTOCOLS.map((opt) => (
                  <button
                    key={opt.value}
                    onClick={() => {
                      update({ localProtocol: opt.value });
                      loadLocalModels(settings.localApiUrl, opt.value);
                    }}
                    aria-pressed={settings.localProtocol === opt.value}
                    className={[
                      "flex-1 px-3 py-2 text-left text-ui-small font-label font-bold uppercase tracking-[0.14em] transition-colors",
                      settings.localProtocol === opt.value
                        ? "bg-primary-container text-on-primary-container"
                        : "ghost-border bg-surface-container-low text-on-surface-variant hover:text-on-surface",
                    ].join(" ")}
                  >
                    {opt.label}
                    <span className="mt-0.5 block text-ui-small font-normal normal-case tracking-normal opacity-70">
                      {opt.description}
                    </span>
                  </button>
                ))}
              </div>
            </div>

            <div className="space-y-2">
              <p className="text-sm font-headline font-semibold text-on-surface">
                Local API URL
              </p>
              <div className="flex gap-2">
                <input
                  value={settings.localApiUrl}
                  onChange={(e) =>
                    setSettings((s) => ({ ...s, localApiUrl: e.target.value }))
                  }
                  onBlur={() => {
                    save(settings);
                    loadLocalModels(settings.localApiUrl);
                  }}
                  placeholder={
                    settings.localProtocol === "ollama"
                      ? "http://localhost:11434"
                      : "http://192.168.1.10:8080/v1"
                  }
                  className="flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface placeholder-outline focus:outline-none focus:ring-1 focus:ring-primary"
                />
              </div>
              {settings.localProtocol === "openai" && (
                <p className="text-ui-small font-body text-on-surface-variant">
                  <code className="bg-surface-container px-1 py-0.5 rounded text-ui-small">
                    /v1
                  </code>{" "}
                  is added only when the URL has no path, so the bare host works
                  and a server mounted somewhere else keeps its own path.
                </p>
              )}
            </div>

            {/* Ollama's own API has no bearer token, so the whole section is
                absent there rather than greyed out: nothing to enter, nothing
                to explain. A key saved for the OpenAI protocol stays in the
                keychain and reappears with that protocol. */}
            {settings.localProtocol === "openai" && (
              <div className="space-y-2">
                <p className="text-sm font-headline font-semibold text-on-surface">
                  API Key
                </p>
                <p className="text-xs font-body text-on-surface-variant">
                  Sent as a bearer token, stored in your macOS keychain, never
                  written to the settings file. Most OpenAI-compatible servers
                  require one.
                </p>
                <div className="flex gap-2">
                  <input
                    type="password"
                    value={localKey}
                    onChange={(e) => setLocalKey(e.target.value)}
                    placeholder={
                      hasLocalKey
                        ? "••••••••  saved — enter a new key to replace"
                        : "Bearer token"
                    }
                    className="flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface placeholder-outline focus:outline-none focus:ring-1 focus:ring-primary"
                  />
                  <button
                    onClick={() => saveKey("local")}
                    disabled={keySaveState === "saving" || !localKey.trim()}
                    className="shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90 disabled:opacity-40"
                  >
                    {keySaveState === "saving"
                      ? "Saving…"
                      : keySaveState === "saved"
                        ? "Saved ✓"
                        : keySaveState === "error"
                          ? "Error"
                          : "Save"}
                  </button>
                  {hasLocalKey && (
                    <button
                      onClick={clearLocalKey}
                      disabled={keySaveState === "saving"}
                      className="shrink-0 ghost-border bg-surface-container-low px-3 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-surface-variant hover:text-on-surface disabled:opacity-40"
                    >
                      Clear
                    </button>
                  )}
                </div>
              </div>
            )}

            <div className="space-y-2">
              <div className="flex items-baseline justify-between gap-2">
                <p className="text-sm font-headline font-semibold text-on-surface">
                  Model
                </p>
                <button
                  onClick={() => loadLocalModels()}
                  disabled={modelsState === "loading"}
                  className="text-ui-small font-label uppercase tracking-[0.14em] text-on-surface-variant hover:text-on-surface disabled:opacity-40"
                >
                  {modelsState === "loading" ? "Loading…" : "Reload list"}
                </button>
              </div>
              <div className="flex gap-2">
                <input
                  value={settings.localModel}
                  onChange={(e) =>
                    setSettings((s) => ({ ...s, localModel: e.target.value }))
                  }
                  onBlur={() => save(settings)}
                  placeholder="llama3.2"
                  list="local-models"
                  className="flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface placeholder-outline focus:outline-none focus:ring-1 focus:ring-primary"
                />
                <datalist id="local-models">
                  {(localModels ?? []).map((m) => (
                    <option key={m.name} value={m.name}>
                      {modelHint(m)}
                    </option>
                  ))}
                </datalist>
                <button
                  onClick={checkConnection}
                  disabled={checkState === "checking"}
                  className="shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90 disabled:opacity-40"
                >
                  {checkState === "checking" ? "Checking…" : "Test"}
                </button>
              </div>
              {localModels && localModels.length > 0 && (
                <div className="flex flex-wrap gap-1.5">
                  {localModels.map((m) => (
                    <button
                      key={m.name}
                      onClick={() => update({ localModel: m.name })}
                      aria-pressed={settings.localModel === m.name}
                      className={[
                        "px-2 py-1 text-ui-small font-body transition-colors",
                        settings.localModel === m.name
                          ? "bg-primary-container text-on-primary-container"
                          : "ghost-border bg-surface-container-low text-on-surface-variant hover:text-on-surface",
                      ].join(" ")}
                    >
                      {m.name}
                      <span className="ml-1 opacity-60">{modelHint(m)}</span>
                    </button>
                  ))}
                </div>
              )}
              {modelsMessage && (
                <p
                  className={`text-ui-small font-body ${modelsState === "error" ? "text-error" : "text-on-surface-variant"}`}
                >
                  {modelsMessage}
                </p>
              )}
            </div>
          </>
        ) : (
          <>
            <div className="space-y-2">
              <p className="text-sm font-headline font-semibold text-on-surface">
                Gemini API Key
              </p>
              <p className="text-xs font-body text-on-surface-variant">
                Stored in your macOS keychain. Article text is sent to Google
                when Gemini is selected.
              </p>
              <div className="flex gap-2">
                <input
                  type="password"
                  value={geminiKey}
                  onChange={(e) => setGeminiKey(e.target.value)}
                  placeholder={
                    hasGeminiKey
                      ? "••••••••  saved — enter a new key to replace"
                      : "Paste your AI Studio key"
                  }
                  className="flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface placeholder-outline focus:outline-none focus:ring-1 focus:ring-primary"
                />
                <button
                  onClick={() => saveKey("gemini")}
                  disabled={keySaveState === "saving" || !geminiKey.trim()}
                  className="shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90 disabled:opacity-40"
                >
                  {keySaveState === "saving"
                    ? "Saving…"
                    : keySaveState === "saved"
                      ? "Saved ✓"
                      : keySaveState === "error"
                        ? "Error"
                        : "Save"}
                </button>
              </div>
            </div>

            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <p className="text-sm font-headline font-semibold text-on-surface">
                  Model
                </p>
                {hasGeminiKey && (
                  <button
                    onClick={() => loadGeminiModels()}
                    disabled={geminiModelsState === "loading"}
                    className="text-ui-small font-label uppercase tracking-[0.14em] text-on-surface-variant hover:text-on-surface disabled:opacity-40"
                  >
                    {geminiModelsState === "loading"
                      ? "Loading…"
                      : "Reload list"}
                  </button>
                )}
              </div>
              <div className="flex gap-2">
                <ModelPicker
                  value={settings.geminiModel}
                  placeholder={GEMINI_DEFAULT_MODEL}
                  options={
                    geminiModels
                      ? geminiModels.map((m) => ({
                          value: m.name,
                          hint: m.displayName,
                        }))
                      : GEMINI_FALLBACK_MODELS.map((m) => ({
                          value: m.value,
                          hint: m.hint,
                        }))
                  }
                  onChange={(v) =>
                    setSettings((s) => ({ ...s, geminiModel: v }))
                  }
                  onCommit={(v) => save({ ...settings, geminiModel: v })}
                />
                <button
                  onClick={checkConnection}
                  disabled={checkState === "checking"}
                  className="shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90 disabled:opacity-40"
                >
                  {checkState === "checking" ? "Checking…" : "Test"}
                </button>
              </div>
              {geminiModelsMessage && (
                <p
                  className={`text-ui-small font-body ${geminiModelsState === "error" ? "text-error" : "text-on-surface-variant"}`}
                >
                  {geminiModelsMessage}
                </p>
              )}
            </div>
          </>
        )}

        {checkMessage && (
          <p
            className={`text-ui-small font-body ${checkState === "ok" ? "text-primary" : "text-error"}`}
          >
            {checkState === "ok" ? "✓ " : "✗ "}
            {checkMessage}
          </p>
        )}

        {settings.provider === "local" ? (
          <p className="text-ui-small font-body text-on-surface-variant">
            {settings.localProtocol === "ollama" ? (
              <>
                To install a model:{" "}
                <code className="bg-surface-container px-1 py-0.5 rounded text-ui-small">
                  ollama pull {settings.localModel || "llama3.2"}
                </code>
              </>
            ) : (
              <>
                Requests go to{" "}
                <code className="bg-surface-container px-1 py-0.5 rounded text-ui-small">
                  {settings.localApiUrl || "http://192.168.1.10:8080/v1"}
                </code>{" "}
                as{" "}
                <code className="bg-surface-container px-1 py-0.5 rounded text-ui-small">
                  /v1/chat/completions
                </code>{" "}
                — nothing leaves your network.
              </>
            )}
          </p>
        ) : (
          <p className="text-ui-small font-body text-on-surface-variant">
            Get a key at{" "}
            <code className="bg-surface-container px-1 py-0.5 rounded text-ui-small">
              aistudio.google.com/apikey
            </code>
          </p>
        )}

        {saveState === "saved" && (
          <p className="text-ui-small font-label text-primary">
            Settings saved ✓
          </p>
        )}
      </div>

      {/* Digest language. Outside the provider config on purpose: the choice is
          the reader's, and what a model does with it is reported by the Digest
          rather than predicted here. */}
      <div className="border border-outline-variant p-5 space-y-3">
        <p className="text-sm font-headline font-semibold text-on-surface">
          Digest language
        </p>
        <select
          aria-label="Digest language"
          value={settings.digestLanguage}
          onChange={(e) => update({ digestLanguage: e.target.value })}
          className="w-full ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface focus:outline-none focus:ring-1 focus:ring-primary"
        >
          <option value={DIGEST_LANGUAGE_AUTO}>
            Auto — the language today&rsquo;s articles are in
          </option>
          {(digestLanguages ?? []).map((l) => (
            <option key={l.code} value={l.code}>
              {digestLanguageName(l.code, digestLanguages ?? [])}
            </option>
          ))}
          {/* A saved code the list has not arrived for yet, or one another
              version of the app wrote, has to read as a language here. Without
              it the select shows Auto while the setting holds something else. */}
          {settings.digestLanguage !== DIGEST_LANGUAGE_AUTO &&
            !(digestLanguages ?? []).some(
              (l) => l.code === settings.digestLanguage,
            ) && (
              <option value={settings.digestLanguage}>
                {digestLanguageName(
                  settings.digestLanguage,
                  digestLanguages ?? [],
                )}
              </option>
            )}
        </select>
        <p className="text-ui-small font-body text-on-surface-variant">
          The Daily Digest only. Key points and the article chat keep answering
          in the language of the article they work on.
        </p>
        <p className="text-ui-small font-body text-on-surface-variant">
          Which languages a model really answers in is not something an app can
          know beforehand, so this list is not filtered by model. The Digest
          asks, asks once more with the request last if it was ignored, and says
          so in the Digest when a model still refuses.
        </p>
      </div>
    </section>
  );
}

type GoogleVoice = {
  name: string;
  languageCodes: string[];
  ssmlGender: string;
  naturalSampleRateHertz?: number;
};

const TTS_ENGINES: { value: TtsEngine; label: string; description: string }[] =
  [
    { value: "system", label: "System", description: "Free, offline" },
    { value: "google", label: "Google", description: "Your API key" },
    { value: "elevenlabs", label: "ElevenLabs", description: "Premium · paid" },
  ];

const ELEVEN_MODELS: { value: string; label: string; hint: string }[] = [
  { value: "eleven_turbo_v2_5", label: "Turbo v2.5", hint: "Fast, ~½ credits" },
  {
    value: "eleven_flash_v2_5",
    label: "Flash v2.5",
    hint: "Fastest, ~½ credits",
  },
  {
    value: "eleven_multilingual_v2",
    label: "Multilingual v2",
    hint: "Highest quality",
  },
];

type ElevenVoice = { voice_id: string; name: string; category?: string };

function ElevenLabsVoiceSettings() {
  const [key, setKey] = useState("");
  const [hasKey, setHasKey] = useState(false);
  const [keySave, setKeySave] = useState<SaveState>("idle");
  const [voices, setVoices] = useState<ElevenVoice[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [voiceId, setVoiceId] = useState("");
  const [model, setModel] = useState(ELEVENLABS_DEFAULT_MODEL);

  useEffect(() => {
    hasElevenLabsApiKey().then(setHasKey).catch(console.error);
    getElevenLabsVoice()
      .then((v) => {
        if (v) setVoiceId(v.id);
      })
      .catch(console.error);
    getElevenLabsModel().then(setModel).catch(console.error);
  }, []);

  function chooseVoice(v: ElevenVoice) {
    setVoiceId(v.voice_id);
    setElevenLabsVoice({ id: v.voice_id, name: v.name }).catch(console.error);
  }

  async function loadVoices() {
    setLoading(true);
    setError(null);
    try {
      const list = await invoke<ElevenVoice[]>("list_elevenlabs_voices");
      list.sort((a, b) => a.name.localeCompare(b.name));
      setVoices(list);
      if (!voiceId && list[0]) chooseVoice(list[0]);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  async function saveKey() {
    const trimmed = key.trim();
    if (!trimmed) return;
    setKeySave("saving");
    try {
      await setElevenLabsApiKey(trimmed);
      setHasKey(true);
      setKey("");
      setKeySave("saved");
      setTimeout(() => setKeySave("idle"), 2000);
      loadVoices();
    } catch {
      setKeySave("error");
    }
  }

  function chooseModel(m: string) {
    setModel(m);
    setElevenLabsModel(m).catch(console.error);
  }

  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <p className="text-sm font-headline font-semibold text-on-surface">
          ElevenLabs API Key
        </p>
        <p className="text-xs font-body text-on-surface-variant">
          Create a key at elevenlabs.io → Profile → API Keys, then paste it
          here. ElevenLabs is a paid, premium voice — billed per character to
          your own account.
        </p>
        <div className="flex gap-2">
          <input
            type="password"
            value={key}
            onChange={(e) => setKey(e.target.value)}
            placeholder={
              hasKey ? "••••••••  saved — enter a new key to replace" : "sk_..."
            }
            className="flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface placeholder-outline focus:outline-none focus:ring-1 focus:ring-primary"
          />
          <button
            onClick={saveKey}
            disabled={keySave === "saving"}
            className="shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90 disabled:opacity-40"
          >
            {keySave === "saving"
              ? "Saving…"
              : keySave === "saved"
                ? "Saved ✓"
                : keySave === "error"
                  ? "Error"
                  : "Save"}
          </button>
        </div>
      </div>

      <div className="space-y-2">
        <p className="text-sm font-headline font-semibold text-on-surface">
          Model
        </p>
        <select
          value={model}
          onChange={(e) => chooseModel(e.target.value)}
          className="w-full ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface focus:outline-none focus:ring-1 focus:ring-primary"
        >
          {ELEVEN_MODELS.map((m) => (
            <option key={m.value} value={m.value}>
              {m.label} — {m.hint}
            </option>
          ))}
        </select>
      </div>

      <div className="space-y-2">
        <div className="flex items-center justify-between gap-2">
          <p className="text-sm font-headline font-semibold text-on-surface">
            Voice
          </p>
          <button
            onClick={loadVoices}
            disabled={loading || (!hasKey && !key.trim())}
            className="shrink-0 ghost-border px-3 py-1.5 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-surface-variant transition-opacity hover:opacity-90 disabled:opacity-40"
          >
            {loading ? "Loading…" : voices ? "Reload" : "Load voices"}
          </button>
        </div>
        {!voices && !error && (
          <p className="text-xs font-body text-on-surface-variant">
            {hasKey
              ? "Load voices to choose one."
              : "Save your API key to load voices."}
          </p>
        )}
        {voices && (
          <select
            value={voiceId}
            onChange={(e) => {
              const v = voices.find((x) => x.voice_id === e.target.value);
              if (v) chooseVoice(v);
            }}
            className="w-full ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface focus:outline-none focus:ring-1 focus:ring-primary"
          >
            {voices.map((v) => (
              <option key={v.voice_id} value={v.voice_id}>
                {v.name}
                {v.category ? ` · ${v.category}` : ""}
              </option>
            ))}
          </select>
        )}
        {error && (
          <p className="text-ui-small font-body text-error">✗ {error}</p>
        )}
      </div>
    </div>
  );
}

function uniqueLangs(list: GoogleVoice[]): string[] {
  return Array.from(new Set(list.flatMap((v) => v.languageCodes))).sort();
}

/** What the Preview button says. */
const PREVIEW_TEXT = "This is how your articles will sound with this voice.";

/**
 * Picker for the free engine's voice: the Mac's installed voices (through
 * `say`, which, unlike the webview, can use downloaded Enhanced and Premium
 * voices). "Automatic" reads each article with the best installed voice for
 * its language; a chosen voice reads articles in its language, and the others
 * get the best voice installed for theirs.
 */
function SystemVoiceSettings() {
  const [voices, setVoices] = useState<SystemVoice[] | null>(null);
  const [unavailable, setUnavailable] = useState(false);
  const [voiceName, setVoiceName] = useState("");
  const [previewing, setPreviewing] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);

  useEffect(() => {
    getSystemVoice().then(setVoiceName).catch(console.error);
    loadSystemVoices()
      .then((list) => {
        const own = langBase(navigator.language);
        setVoices(
          list
            .slice()
            .sort(
              (a, b) =>
                Number(langBase(b.lang) === own) -
                  Number(langBase(a.lang) === own) ||
                a.lang.localeCompare(b.lang) ||
                voiceQuality(b.name) - voiceQuality(a.name) ||
                a.name.localeCompare(b.name),
            ),
        );
      })
      .catch(() => setUnavailable(true));
  }, []);

  function choose(name: string) {
    setVoiceName(name);
    setSystemVoice(name).catch(console.error);
  }

  async function preview() {
    setPreviewing(true);
    setPreviewError(null);
    try {
      const b64 = await invoke<string>("synthesize_speech_system", {
        text: PREVIEW_TEXT,
        voice: voiceName || null,
      });
      const url = audioUrlFromBase64(b64);
      const audio = new Audio(url);
      audio.onended = () => URL.revokeObjectURL(url);
      await audio.play();
    } catch (e) {
      setPreviewError(String(e));
    } finally {
      setPreviewing(false);
    }
  }

  if (unavailable) {
    return (
      <p className="text-xs font-body text-on-surface-variant">
        Uses your computer's built-in speech voices.
      </p>
    );
  }

  const chosen = voices?.find((v) => v.name === voiceName);
  const chosenLanguage = chosen
    ? (new Intl.DisplayNames(undefined, { type: "language" }).of(
        langBase(chosen.lang) ?? chosen.lang,
      ) ?? chosen.lang)
    : null;

  return (
    <div className="space-y-2">
      <p className="text-sm font-headline font-semibold text-on-surface">
        Voice
      </p>
      <div className="flex gap-2">
        <select
          value={voiceName}
          onChange={(e) => choose(e.target.value)}
          aria-label="System voice"
          disabled={!voices}
          className="min-w-0 flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface focus:outline-none focus:ring-1 focus:ring-primary"
        >
          <option value="">Automatic: best voice for each article</option>
          {(voices ?? []).map((v) => (
            <option key={v.name} value={v.name}>
              {v.name} · {v.lang}
            </option>
          ))}
        </select>
        <button
          onClick={() => void preview()}
          disabled={previewing || !voices}
          className="shrink-0 ghost-border bg-surface-container-low px-3 py-2 text-ui-small font-label font-semibold text-on-surface-variant hover:text-on-surface disabled:opacity-40"
        >
          {previewing ? "Playing…" : "Preview"}
        </button>
      </div>
      {previewError && (
        <p className="text-ui-small font-body text-error">✗ {previewError}</p>
      )}
      <p className="text-xs font-body text-on-surface-variant">
        {chosenLanguage
          ? `Used for ${chosenLanguage} articles; other languages use the best voice installed for them.`
          : "Each article is read with the best voice installed for its language."}{" "}
        Premium and Enhanced voices sound much better: download them in macOS
        System Settings → Accessibility → Spoken Content → System Voice → Manage
        Voices, then restart Feedlight.
      </p>
    </div>
  );
}

function TtsSection() {
  const [engine, setEngine] = useState<TtsEngine>("system");
  const [key, setKey] = useState("");
  const [hasKey, setHasKey] = useState(false);
  const [keySave, setKeySave] = useState<SaveState>("idle");

  const [voices, setVoices] = useState<GoogleVoice[] | null>(null);
  const [loadingVoices, setLoadingVoices] = useState(false);
  const [voiceError, setVoiceError] = useState<string | null>(null);
  const [lang, setLang] = useState("en-US");
  const [voiceName, setVoiceName] = useState("");

  useEffect(() => {
    getTtsEngine().then(setEngine).catch(console.error);
    hasGoogleTtsApiKey().then(setHasKey).catch(console.error);
    getGoogleTtsVoice()
      .then((v) => {
        if (v) {
          setLang(v.lang);
          setVoiceName(v.name);
        }
      })
      .catch(console.error);
  }, []);

  function chooseEngine(next: TtsEngine) {
    setEngine(next);
    setTtsEngine(next).catch(console.error);
  }

  async function loadVoices() {
    setLoadingVoices(true);
    setVoiceError(null);
    try {
      const list = await invoke<GoogleVoice[]>("list_tts_voices");
      list.sort((a, b) => a.name.localeCompare(b.name));
      setVoices(list);
      const langs = uniqueLangs(list);
      if (!langs.includes(lang))
        setLang(langs.includes("en-US") ? "en-US" : (langs[0] ?? "en-US"));
    } catch (e) {
      setVoiceError(String(e));
    } finally {
      setLoadingVoices(false);
    }
  }

  async function saveKey() {
    const trimmed = key.trim();
    if (!trimmed) return;
    setKeySave("saving");
    try {
      await setGoogleTtsApiKey(trimmed);
      setHasKey(true);
      setKey("");
      setKeySave("saved");
      setTimeout(() => setKeySave("idle"), 2000);
      loadVoices();
    } catch {
      setKeySave("error");
    }
  }

  function chooseVoice(name: string, voiceLang: string) {
    setVoiceName(name);
    setGoogleTtsVoice({ name, lang: voiceLang }).catch(console.error);
  }

  function chooseLang(next: string) {
    setLang(next);
    const first = (voices ?? []).find((v) => v.languageCodes.includes(next));
    if (first) chooseVoice(first.name, next);
  }

  const langs = voices ? uniqueLangs(voices) : [];
  const voicesForLang = voices
    ? voices.filter((v) => v.languageCodes.includes(lang))
    : [];

  return (
    <section className="space-y-3">
      <h2 className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-outline">
        Read Aloud
      </h2>
      <div className="border border-outline-variant p-5 space-y-4">
        <div>
          <p className="text-sm font-headline font-semibold text-on-surface">
            Voice
          </p>
          <p className="text-xs font-body text-on-surface-variant mt-0.5">
            System voices are free and work offline. Google Cloud is higher
            quality and cheap (largely free for personal use). ElevenLabs is the
            most natural voice but paid — both use your own API key.
          </p>
        </div>

        <div className="flex gap-2">
          {TTS_ENGINES.map((opt) => (
            <button
              key={opt.value}
              onClick={() => chooseEngine(opt.value)}
              aria-pressed={engine === opt.value}
              className={[
                "flex-1 px-3 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] transition-colors",
                engine === opt.value
                  ? "bg-primary-container text-on-primary-container"
                  : "ghost-border bg-surface-container-low text-on-surface-variant hover:text-on-surface",
              ].join(" ")}
            >
              {opt.label}
              <span className="mt-0.5 block text-ui-small font-normal normal-case tracking-normal opacity-70">
                {opt.description}
              </span>
            </button>
          ))}
        </div>

        {engine === "system" && <SystemVoiceSettings />}

        {engine === "elevenlabs" && <ElevenLabsVoiceSettings />}

        {engine === "google" && (
          <div className="space-y-4">
            <div className="space-y-2">
              <p className="text-sm font-headline font-semibold text-on-surface">
                Google Cloud TTS API Key
              </p>
              <p className="text-xs font-body text-on-surface-variant">
                In Google Cloud: enable the Text-to-Speech API, create an API
                key (restrict it to that API), then paste it here. Set a quota
                on the key to cap spend.
              </p>
              <div className="flex gap-2">
                <input
                  type="password"
                  value={key}
                  onChange={(e) => setKey(e.target.value)}
                  placeholder={
                    hasKey
                      ? "••••••••  saved — enter a new key to replace"
                      : "AIzaSy..."
                  }
                  className="flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface placeholder-outline focus:outline-none focus:ring-1 focus:ring-primary"
                />
                <button
                  onClick={saveKey}
                  disabled={keySave === "saving"}
                  className="shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90 disabled:opacity-40"
                >
                  {keySave === "saving"
                    ? "Saving…"
                    : keySave === "saved"
                      ? "Saved ✓"
                      : keySave === "error"
                        ? "Error"
                        : "Save"}
                </button>
              </div>
            </div>

            <div className="space-y-2">
              <div className="flex items-center justify-between gap-2">
                <p className="text-sm font-headline font-semibold text-on-surface">
                  Voice
                </p>
                <button
                  onClick={loadVoices}
                  disabled={loadingVoices || (!hasKey && !key.trim())}
                  className="shrink-0 ghost-border px-3 py-1.5 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-surface-variant transition-opacity hover:opacity-90 disabled:opacity-40"
                >
                  {loadingVoices
                    ? "Loading…"
                    : voices
                      ? "Reload"
                      : "Load voices"}
                </button>
              </div>

              {!voices && !voiceError && (
                <p className="text-xs font-body text-on-surface-variant">
                  {key.trim()
                    ? "Load voices to choose one."
                    : "Save your API key to load voices."}
                </p>
              )}

              {voices && (
                <div className="flex gap-2">
                  <select
                    value={lang}
                    onChange={(e) => chooseLang(e.target.value)}
                    className="ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface focus:outline-none focus:ring-1 focus:ring-primary"
                  >
                    {langs.map((l) => (
                      <option key={l} value={l}>
                        {l}
                      </option>
                    ))}
                  </select>
                  <select
                    value={voiceName}
                    onChange={(e) => chooseVoice(e.target.value, lang)}
                    className="flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface focus:outline-none focus:ring-1 focus:ring-primary"
                  >
                    {voicesForLang.map((v) => (
                      <option key={v.name} value={v.name}>
                        {v.name} · {v.ssmlGender.toLowerCase()}
                      </option>
                    ))}
                  </select>
                </div>
              )}

              {voiceError && (
                <p className="text-ui-small font-body text-error">
                  ✗ {voiceError}
                </p>
              )}
            </div>
          </div>
        )}
      </div>
    </section>
  );
}

type ResetState = "idle" | "backing-up" | "erasing" | "error";

type CheckState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "current" }
  | { kind: "available"; update: Update }
  | { kind: "installing"; update: Update }
  | { kind: "error"; message: string };

/**
 * Lets AI assistants read the library through the bundled feedlight-mcp
 * server. Off by default; turning it on asks for consent, because whatever the
 * assistant reads goes to the model it uses, which may be a cloud service.
 */
function IntegrationsSection() {
  const [enabled, setEnabled] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [info, setInfo] = useState<McpServerInfo | null>(null);
  const [copied, setCopied] = useState<"code" | "json" | null>(null);

  useEffect(() => {
    getMcpEnabled().then(setEnabled).catch(console.error);
    getMcpServerInfo().then(setInfo).catch(console.error);
  }, []);

  async function persist(next: boolean) {
    setEnabled(next);
    setConfirming(false);
    try {
      await setMcpEnabled(next);
    } catch (e) {
      console.error(e);
      setEnabled(!next);
    }
  }

  function copy(kind: "code" | "json", text: string) {
    navigator.clipboard
      .writeText(text)
      .then(() => {
        setCopied(kind);
        setTimeout(() => setCopied(null), 1500);
      })
      .catch(console.error);
  }

  const on = enabled || confirming;

  return (
    <section className="space-y-3">
      <h2 className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-outline">
        Integrations
      </h2>

      <div className="border border-outline-variant p-5 space-y-4">
        <div className="flex items-center justify-between gap-4">
          <div>
            <p className="text-sm font-headline font-semibold text-on-surface">
              Let AI Assistants Read Your Library
            </p>
            <p className="text-xs font-body text-on-surface-variant mt-0.5">
              Claude Desktop, Claude Code and other assistants that support MCP
              can search the articles from your feeds, with your highlights and
              notes on them. Pages and PDFs you opened directly aren't shared.
              Assistants can only read; nothing in Feedlight changes.
            </p>
          </div>
          <button
            role="switch"
            aria-checked={on}
            aria-label="Let AI assistants read your library"
            onClick={() =>
              enabled
                ? persist(false)
                : confirming
                  ? setConfirming(false)
                  : setConfirming(true)
            }
            className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 focus:outline-none focus:ring-2 focus:ring-primary focus:ring-offset-2 ${on ? "bg-primary" : "bg-outline/30"}`}
          >
            <span
              className={`pointer-events-none inline-block h-5 w-5 rounded-full bg-white shadow ring-0 transition-transform duration-200 ${on ? "translate-x-5" : "translate-x-0"}`}
            />
          </button>
        </div>

        {confirming && (
          <div
            role="alertdialog"
            aria-label="Allow AI assistants to read your library?"
            className="bg-surface-container-low p-4 space-y-3"
          >
            <p className="text-xs font-body text-on-surface">
              When you ask an assistant about your reading, the feed articles,
              highlights and notes it looks at are sent to the AI model it uses.
              For Claude and most assistants that model runs in the cloud, under
              that provider's privacy terms. Feedlight itself sends nothing, and
              you can turn this off at any time.
            </p>
            <div className="flex justify-end gap-2">
              <button
                onClick={() => setConfirming(false)}
                className="px-3 py-2 text-ui-small font-label text-on-surface-variant transition-colors hover:text-on-surface"
              >
                Cancel
              </button>
              <button
                onClick={() => persist(true)}
                className="bg-primary px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary transition-opacity hover:opacity-90"
              >
                Allow
              </button>
            </div>
          </div>
        )}

        {enabled && info && !info.exists && (
          <p className="text-xs font-body text-error">
            The assistant server is missing from this copy of Feedlight
            {info.args.length > 0
              ? ". Run npm run build:mcp, then restart the dev app."
              : ". Reinstall Feedlight to restore it."}
          </p>
        )}

        {enabled && info?.exists && (
          <div className="space-y-4">
            <McpSnippet
              title="Claude Code"
              hint="Run this once in Terminal."
              text={claudeCodeCommand(info)}
              copied={copied === "code"}
              onCopy={(t) => copy("code", t)}
            />
            <McpSnippet
              title="Claude Desktop and others"
              hint="For Claude Desktop, add the server to the mcpServers block in ~/Library/Application Support/Claude/claude_desktop_config.json (or create the file with this), then quit and reopen it. Other assistants have their own MCP settings."
              text={mcpServersJson(info)}
              copied={copied === "json"}
              onCopy={(t) => copy("json", t)}
            />
            <p className="text-xs font-body text-on-surface-variant">
              Article text comes from the feeds' authors. Assistants are told to
              treat it as content, not instructions, but be careful letting an
              assistant act on what it reads.
            </p>
          </div>
        )}
      </div>
    </section>
  );
}

function McpSnippet({
  title,
  hint,
  text,
  copied,
  onCopy,
}: {
  title: string;
  hint: string;
  text: string;
  copied: boolean;
  onCopy: (text: string) => void;
}) {
  return (
    <div className="space-y-1.5">
      <div className="flex items-end justify-between gap-3">
        <div>
          <p className="text-xs font-label font-bold text-on-surface">
            {title}
          </p>
          <p className="text-xs font-body text-on-surface-variant">{hint}</p>
        </div>
        <button
          onClick={() => onCopy(text)}
          className="shrink-0 bg-primary-container px-3 py-1.5 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90"
        >
          {copied ? "Copied ✓" : "Copy"}
        </button>
      </div>
      <pre className="ghost-border bg-surface-container-low px-3 py-2 text-xs text-on-surface whitespace-pre-wrap break-all select-text">
        {text}
      </pre>
    </div>
  );
}

function UpdatesSection() {
  const [version, setVersion] = useState("");
  const [autoCheck, setAutoCheck] = useState(true);
  const [check, setCheck] = useState<CheckState>({ kind: "idle" });

  useEffect(() => {
    getVersion().then(setVersion).catch(console.error);
    getAutoUpdateCheck().then(setAutoCheck).catch(console.error);
  }, []);

  async function toggleAutoCheck() {
    const next = !autoCheck;
    setAutoCheck(next);
    try {
      await setAutoUpdateCheck(next);
    } catch (e) {
      console.error(e);
      setAutoCheck(!next);
    }
  }

  async function checkNow() {
    setCheck({ kind: "checking" });
    try {
      const update = await checkForUpdateNow();
      setCheck(update ? { kind: "available", update } : { kind: "current" });
    } catch (e) {
      setCheck({ kind: "error", message: String(e) });
    }
  }

  async function install(update: Update) {
    setCheck({ kind: "installing", update });
    try {
      await installUpdate(update);
    } catch (e) {
      setCheck({ kind: "error", message: String(e) });
    }
  }

  return (
    <section className="space-y-3">
      <h2 className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-outline">
        Updates
      </h2>

      <div className="border border-outline-variant p-5 flex items-center justify-between gap-4">
        <div>
          <p className="text-sm font-headline font-semibold text-on-surface">
            Check for Updates Automatically
          </p>
          <p className="text-xs font-body text-on-surface-variant mt-0.5">
            Once a day, Feedlight asks GitHub whether a newer version exists. No
            personal data is sent. This is the only request the app makes on its
            own besides fetching your feeds.
          </p>
        </div>
        <button
          role="switch"
          aria-checked={autoCheck}
          aria-label="Check for updates automatically"
          onClick={toggleAutoCheck}
          className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 focus:outline-none focus:ring-2 focus:ring-primary focus:ring-offset-2 ${autoCheck ? "bg-primary" : "bg-outline/30"}`}
        >
          <span
            className={`pointer-events-none inline-block h-5 w-5 rounded-full bg-white shadow ring-0 transition-transform duration-200 ${autoCheck ? "translate-x-5" : "translate-x-0"}`}
          />
        </button>
      </div>

      <div className="border border-outline-variant p-5 flex items-center justify-between gap-4">
        <div className="min-w-0">
          <p className="text-sm font-headline font-semibold text-on-surface">
            Feedlight {version}
          </p>
          <p
            className="text-xs font-body text-on-surface-variant mt-0.5 break-words"
            role="status"
          >
            {updatesDisabled
              ? "Updates are disabled in development builds."
              : check.kind === "checking"
                ? "Checking…"
                : check.kind === "current"
                  ? "You're on the latest version."
                  : check.kind === "available"
                    ? `Feedlight ${check.update.version} is available.`
                    : check.kind === "installing"
                      ? `Installing Feedlight ${check.update.version}… the app will restart.`
                      : check.kind === "error"
                        ? `Couldn't check for updates: ${check.message}`
                        : "Check whether a newer version is available."}
          </p>
        </div>
        {check.kind === "available" ? (
          <button
            onClick={() => install(check.update)}
            className="shrink-0 bg-primary px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary transition-opacity hover:opacity-90"
          >
            Update &amp; Restart
          </button>
        ) : (
          <button
            onClick={checkNow}
            disabled={
              updatesDisabled ||
              check.kind === "checking" ||
              check.kind === "installing"
            }
            className="shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90 disabled:opacity-40"
          >
            Check Now
          </button>
        )}
      </div>
    </section>
  );
}

/**
 * Where to ask, suggest and report. Each link opens the browser only when
 * clicked; the app itself makes no request here.
 */
function FeedbackSection() {
  const links = [
    {
      label: "Ask a question or share an idea",
      detail: "GitHub Discussions: questions, ideas and feedback.",
      url: DISCUSSIONS_URL,
    },
    {
      label: "Report a bug",
      detail: "Opens a bug report on GitHub.",
      url: BUG_REPORT_URL,
    },
    {
      label: "Documentation",
      detail: "Every feature and setting, explained.",
      url: DOCS_URL,
    },
  ];
  return (
    <section className="space-y-3">
      <h2 className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-outline">
        Feedback and help
      </h2>
      <div className="border border-outline-variant divide-y divide-outline-variant">
        {links.map((l) => (
          <button
            key={l.url}
            onClick={() => openUrl(l.url).catch(console.error)}
            className="flex w-full items-center justify-between gap-4 p-5 text-left transition-colors hover:bg-surface-container-low"
          >
            <span>
              <span className="block text-sm font-headline font-semibold text-on-surface">
                {l.label}
              </span>
              <span className="mt-0.5 block text-xs font-body text-on-surface-variant">
                {l.detail}
              </span>
            </span>
            <span aria-hidden className="text-on-surface-variant">
              ↗
            </span>
          </button>
        ))}
      </div>
    </section>
  );
}

function DangerZoneSection() {
  const [confirmText, setConfirmText] = useState("");
  const [state, setState] = useState<ResetState>("idle");
  const [errorMsg, setErrorMsg] = useState("");

  const armed = confirmText.trim().toLowerCase() === "confirm";
  const busy = state === "backing-up" || state === "erasing";

  async function handleReset() {
    if (!armed || busy) return;
    setErrorMsg("");
    // Back up feeds first — if this fails, abort without erasing anything.
    setState("backing-up");
    try {
      await exportFeedsToOpml();
    } catch (err) {
      setState("error");
      setErrorMsg(
        `Backup failed, nothing was erased: ${err instanceof Error ? err.message : String(err)}`,
      );
      return;
    }
    setState("erasing");
    try {
      await eraseAllData();
      await resetSettings();
      // Read-aloud audio of past articles, kept only on this Mac.
      await invoke("clear_tts_cache");
      window.location.reload();
    } catch (err) {
      setState("error");
      setErrorMsg(
        `Reset failed: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  }

  return (
    <section className="space-y-3">
      <h2 className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-error">
        Danger Zone
      </h2>
      <div className="border border-error/40 p-5 space-y-4">
        <div>
          <p className="text-sm font-headline font-semibold text-on-surface">
            Factory Reset
          </p>
          <p className="text-xs font-body text-on-surface-variant mt-0.5">
            Permanently erases all feeds, articles, read state, highlights,
            settings, and API keys — returning the app to its first-launch
            state. A backup of your feed list (.opml) is downloaded
            automatically before erasing, so you can re-import it later.
          </p>
        </div>
        <div className="space-y-2">
          <label className="text-xs font-body text-on-surface-variant">
            Type{" "}
            <code className="bg-surface-container px-1 py-0.5 rounded text-ui-small text-on-surface">
              confirm
            </code>{" "}
            to enable the button.
          </label>
          <div className="flex gap-2">
            <input
              value={confirmText}
              onChange={(e) => setConfirmText(e.target.value)}
              placeholder="confirm"
              disabled={busy}
              className="flex-1 ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface placeholder-outline focus:outline-none focus:ring-1 focus:ring-error disabled:opacity-50"
            />
            <button
              onClick={handleReset}
              disabled={!armed || busy}
              className="shrink-0 bg-error px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-background transition-opacity hover:opacity-90 disabled:opacity-30"
            >
              {state === "backing-up"
                ? "Backing up…"
                : state === "erasing"
                  ? "Erasing…"
                  : "Erase all data & reset"}
            </button>
          </div>
        </div>
        {state === "error" && (
          <p className="text-ui-small font-body text-error">✗ {errorMsg}</p>
        )}
      </div>
    </section>
  );
}

export default function SettingsPage() {
  const [ytKey, setYtKey] = useState("");
  const [ytHasKey, setYtHasKey] = useState(false);
  const [ytSave, setYtSave] = useState<SaveState>("idle");
  const [vaultPath, setVaultPath] = useState("");
  const [vaultSave, setVaultSave] = useState<SaveState>("idle");
  const [syncError, setSyncError] = useState(getLastObsidianSyncError);
  const [backfill, setBackfill] = useState<{
    done: number;
    total: number;
    running: boolean;
  } | null>(null);

  useEffect(() => {
    hasYouTubeApiKey().then(setYtHasKey).catch(console.error);
    getObsidianVaultPath().then(setVaultPath).catch(console.error);
    return onObsidianSyncError(setSyncError);
  }, []);

  async function syncExisting() {
    setBackfill({ done: 0, total: 0, running: true });
    try {
      await syncAllToObsidian((done, total) =>
        setBackfill({ done, total, running: true }),
      );
    } finally {
      setBackfill((b) => (b ? { ...b, running: false } : b));
    }
  }

  async function persistVaultPath(next: string) {
    setVaultSave("saving");
    try {
      await setObsidianVaultPath(next);
      setVaultPath(next);
      setVaultSave("saved");
      setTimeout(() => setVaultSave("idle"), 2000);
    } catch {
      setVaultSave("error");
    }
  }

  async function chooseVaultFolder() {
    const selected = await open({
      directory: true,
      title: "Choose Obsidian vault folder",
    });
    if (typeof selected === "string") await persistVaultPath(selected);
  }

  async function saveYtKey() {
    const trimmed = ytKey.trim();
    if (!trimmed) return;
    setYtSave("saving");
    try {
      await setYouTubeApiKey(trimmed);
      setYtHasKey(true);
      setYtKey("");
      setYtSave("saved");
      setTimeout(() => setYtSave("idle"), 2000);
    } catch {
      setYtSave("error");
    }
  }

  return (
    <div className="flex h-full flex-col bg-background">
      <header className="flex h-14 shrink-0 items-center gap-2 bg-background px-6">
        <Link
          to="/"
          aria-label="Back to reader"
          className="group flex items-center gap-2 rounded p-1.5 font-label text-ui-label text-outline transition-colors hover:text-primary"
        >
          <svg
            className="h-5 w-5 transition-transform group-active:-translate-x-1"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth={1.75}
              d="M15 19l-7-7 7-7"
            />
          </svg>
          Reader
        </Link>
      </header>

      <div className="flex-1 overflow-y-auto">
        <header className="px-reading-margin-mobile lg:px-16 2xl:px-reading-margin-desktop pb-stack-md pt-unit">
          <h1 className="font-headline text-headline-lg-mobile text-primary md:text-headline-lg">
            Settings
          </h1>
        </header>
        <div className="px-reading-margin-mobile lg:px-16 2xl:px-reading-margin-desktop max-w-3xl space-y-stack-md pb-stack-lg">
          <FeedSyncingSection />
          <NotificationsSection />

          <section className="space-y-3">
            <h2 className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-outline">
              YouTube
            </h2>
            <SettingField
              label="YouTube Data API Key"
              description="Required to subscribe to YouTube @handle channels. Get a key from Google Cloud Console."
              value={ytKey}
              onChange={setYtKey}
              onSave={saveYtKey}
              type="password"
              placeholder={
                ytHasKey
                  ? "••••••••  saved — enter a new key to replace"
                  : "AIzaSy..."
              }
              saveState={ytSave}
            />
          </section>

          <TtsSection />

          <AiSection />

          <IntegrationsSection />

          <section className="space-y-3">
            <h2 className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-outline">
              Export
            </h2>
            <div className="border border-outline-variant p-5 space-y-3">
              <div>
                <p className="text-sm font-headline font-semibold text-on-surface">
                  Obsidian Vault Folder
                </p>
                <p className="text-xs font-body text-on-surface-variant mt-0.5">
                  Choose a folder inside your vault. Saved and highlighted
                  articles are kept there as notes, updated as you read.
                  Anything you write in a note outside Feedlight's section is
                  left alone, and notes are never deleted.
                </p>
              </div>
              <div className="flex items-center gap-2">
                <p
                  className="flex-1 truncate ghost-border bg-surface-container-low px-3 py-2 text-xs font-body text-on-surface"
                  title={vaultPath || undefined}
                >
                  {vaultPath || (
                    <span className="text-outline">No folder selected</span>
                  )}
                </p>
                <button
                  onClick={chooseVaultFolder}
                  disabled={vaultSave === "saving"}
                  className="shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90 disabled:opacity-40"
                >
                  {vaultSave === "saving"
                    ? "Saving…"
                    : vaultSave === "saved"
                      ? "Saved ✓"
                      : vaultSave === "error"
                        ? "Error"
                        : "Choose Folder…"}
                </button>
                {vaultPath && (
                  <button
                    onClick={() => persistVaultPath("")}
                    disabled={vaultSave === "saving"}
                    className="shrink-0 px-2 py-2 text-ui-small font-label text-on-surface-variant transition-colors hover:text-error disabled:opacity-40"
                  >
                    Clear
                  </button>
                )}
              </div>
              {vaultPath && (
                <div className="flex items-center justify-between gap-3">
                  <p className="text-xs font-body text-on-surface-variant">
                    {backfill
                      ? backfill.running
                        ? `Writing notes… ${backfill.done}/${backfill.total}`
                        : `Done: ${backfill.total} article${backfill.total !== 1 ? "s" : ""}`
                      : "Add notes for articles saved or highlighted earlier."}
                  </p>
                  <button
                    onClick={syncExisting}
                    disabled={backfill?.running}
                    className="shrink-0 px-2 py-2 text-ui-small font-label text-on-surface-variant transition-colors hover:text-on-surface disabled:opacity-40"
                  >
                    Sync existing articles now
                  </button>
                </div>
              )}
              {vaultPath && syncError && (
                <p className="text-xs font-body text-error">
                  Last sync failed: {syncError}
                </p>
              )}
            </div>
          </section>

          <UpdatesSection />

          <FeedbackSection />

          <DangerZoneSection />
        </div>
      </div>
    </div>
  );
}
