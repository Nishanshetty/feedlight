import { useEffect, useRef, useState, useMemo } from "react";
import { createPortal } from "react-dom";
import { Channel, invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Readability } from "@mozilla/readability";
import DOMPurify from "dompurify";
import ReactMarkdown from "react-markdown";
import {
  getAiSettings,
  aiConfig,
  getSystemVoice,
  getTtsEngine,
  hasGoogleTtsApiKey,
  hasElevenLabsApiKey,
  type AiSettings,
  type TtsEngine,
} from "../lib/settings";
import {
  upsertItemState,
  getItemProgress,
  getHighlightsForItem,
  addHighlight,
  updateHighlightNote,
  deleteHighlight,
  getItemContent,
  setItemContent,
  type ArchivedContent,
  getItemTakeaways,
  setItemTakeaways,
  getSavedArticleId,
  saveExternalArticle,
  removeSavedArticleByUrl,
  getItemSaveState,
  getDraftPickFor,
  addPick,
  removePick,
  updatePick,
  getTagsForItem,
  addTagToItem,
  removeTagFromItem,
  listTags,
} from "../lib/db";
import { useReader } from "../lib/reader-context";
import {
  announceIssueChanged,
  announceSaved,
  onIssueChange,
  onSavedChange,
} from "../lib/app-events";
import { isShareable, type IssuePick } from "../lib/newsletter";
import { buildNoteBody, obsidianOpenUrl } from "../lib/obsidian-note";
import {
  findObsidianNote,
  onObsidianNoteWritten,
  queueObsidianSync,
} from "../lib/obsidian-sync";
import { isYouTubeWatch } from "../lib/feed-card";
import { articleParagraphs, tagSpeakableBlocks } from "../lib/tts-text";
import {
  asVoiceLike,
  audioUrlFromBase64,
  loadSystemVoices,
  nextSpeed,
  pickSystemVoice,
} from "../lib/tts-voice";
import { useKeyboardShortcuts } from "../lib/hooks/use-keyboard-shortcuts";
import {
  anchorFromRange,
  findRange,
  wrapRangeWithMarks,
  unwrapHighlights,
  previewText,
  type TextAnchor,
} from "../lib/highlight-anchor";
import type { Highlight, Tag } from "../types/database";

type Props = {
  url: string;
  title: string | null;
  itemId?: string | null; // when set, scroll progress is persisted per item
  content?: ArchivedContent | null; // pre-extracted content (e.g. a PDF) — skip fetching
  /** Docked: an in-flow column beside the list. Otherwise a fixed overlay. */
  docked?: boolean;
  onClose: () => void;
};

type ExtractResult =
  | { state: "loading" }
  | { state: "error"; message: string }
  | {
      state: "ok";
      title: string;
      byline: string | null;
      siteName: string | null;
      content: string;
      /** The article's language, when the page declares one. */
      lang?: string | null;
    };

type SpeechState = "idle" | "playing" | "paused";

type SpeechControls = {
  state: SpeechState;
  speed: number;
  onPlay: () => void;
  onPause: () => void;
  onStop: () => void;
  onCycleSpeed: () => void;
};

type SelectionToolbar = {
  x: number;
  y: number;
  text: string;
  ttsIdx: number | null;
  anchor: TextAnchor | null;
};

type HighlightControls = {
  count: number;
  open: boolean;
  onToggle: () => void;
};

type LinkPreviewData = {
  title: string;
  description: string | null;
  image: string | null;
};

type LinkPreviewCard = LinkPreviewData & {
  x: number;
  y: number;
  domain: string;
};

type ChatMessageEntry = { role: "user" | "assistant"; content: string };

type ChatControls = {
  open: boolean;
  onToggle: () => void;
};

type KeyPointsControls = {
  loading: boolean;
  hasPoints: boolean;
  onGenerate: () => void;
};

type SaveControls = {
  saved: boolean;
  onToggle: () => void;
};

/** "Add to issue": this feed article's place in the newsletter draft. */
type IssueControls = {
  pick: IssuePick | null;
  /** The article's highlights, offered as the pick's quote. */
  quotes: string[];
  onAdd: () => void;
  onRemove: () => void;
  onComment: (comment: string) => void;
  onQuote: (quote: string | null) => void;
};

type ReaderSettings = {
  fontFamily: "sans" | "serif" | "mono";
  fontSize: number;
  columnWidth: "narrow" | "medium" | "wide";
  lineHeight: "compact" | "normal" | "roomy";
  onChangeFontFamily: (f: "sans" | "serif" | "mono") => void;
  onChangeFontSize: (s: number) => void;
  onChangeColumnWidth: (w: "narrow" | "medium" | "wide") => void;
  onChangeLineHeight: (lh: "compact" | "normal" | "roomy") => void;
};

/// Circular-mean hue of an image's colorful pixels, or null if the image is
/// mostly gray/dark/light (in which case the theme's default accent is kept).
function dominantHue(img: HTMLImageElement): number | null {
  const N = 24;
  const canvas = document.createElement("canvas");
  canvas.width = N;
  canvas.height = N;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  let x = 0,
    y = 0,
    count = 0;
  try {
    ctx.drawImage(img, 0, 0, N, N);
    const { data } = ctx.getImageData(0, 0, N, N);
    for (let i = 0; i < data.length; i += 4) {
      const r = data[i] / 255,
        g = data[i + 1] / 255,
        b = data[i + 2] / 255;
      const max = Math.max(r, g, b),
        min = Math.min(r, g, b);
      const l = (max + min) / 2;
      const d = max - min;
      if (d < 0.12 || l < 0.15 || l > 0.85) continue;
      if (d / (1 - Math.abs(2 * l - 1)) < 0.25) continue;
      let h: number;
      if (max === r) h = ((g - b) / d) % 6;
      else if (max === g) h = (b - r) / d + 2;
      else h = (r - g) / d + 4;
      const rad = (h * 60 * Math.PI) / 180;
      x += Math.cos(rad);
      y += Math.sin(rad);
      count++;
    }
  } catch {
    return null;
  }
  if (count < N * N * 0.08) return null;
  let hue = (Math.atan2(y, x) * 180) / Math.PI;
  if (hue < 0) hue += 360;
  return Math.round(hue);
}

function parseLinkPreview(html: string, href: string): LinkPreviewData | null {
  const doc = new DOMParser().parseFromString(html, "text/html");
  const og = (p: string) =>
    doc
      .querySelector(`meta[property="${p}"]`)
      ?.getAttribute("content")
      ?.trim() || null;
  const meta = (n: string) =>
    doc.querySelector(`meta[name="${n}"]`)?.getAttribute("content")?.trim() ||
    null;
  const title =
    og("og:title") || doc.querySelector("title")?.textContent?.trim() || null;
  if (!title) return null;
  let image = og("og:image");
  if (image) {
    try {
      image = new URL(image, href).href;
    } catch {
      image = null;
    }
  }
  return {
    title,
    description: og("og:description") || meta("description"),
    image,
  };
}

// ─── TagBar ───────────────────────────────────────────────────────────────────

function TagBar({ itemId }: { itemId: string }) {
  const [tags, setTags] = useState<Tag[]>([]);
  const [allNames, setAllNames] = useState<string[]>([]);
  const [input, setInput] = useState("");

  useEffect(() => {
    let stale = false;
    getTagsForItem(itemId)
      .then((t) => {
        if (!stale) setTags(t);
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [itemId]);
  useEffect(() => {
    listTags()
      .then((ts) => setAllNames(ts.map((t) => t.name)))
      .catch(() => {});
  }, []);

  async function add() {
    const name = input.trim();
    if (!name) return;
    setInput("");
    if (tags.some((t) => t.name.toLowerCase() === name.toLowerCase())) return;
    const tag = await addTagToItem(itemId, name);
    if (tag) {
      setTags((prev) =>
        prev.some((t) => t.id === tag.id) ? prev : [...prev, tag],
      );
      queueObsidianSync(itemId);
    }
  }

  async function remove(tag: Tag) {
    const prev = tags;
    setTags((p) => p.filter((t) => t.id !== tag.id));
    try {
      await removeTagFromItem(itemId, tag.id);
      queueObsidianSync(itemId);
    } catch {
      setTags(prev);
    } // revert on failure
  }

  return (
    <div className="flex flex-wrap items-center gap-1.5 border-b border-reader-border bg-reader-header-bg px-4 py-2 shrink-0 text-reader-text">
      <svg
        className="h-3.5 w-3.5 shrink-0 text-reader-text-muted"
        fill="none"
        stroke="currentColor"
        viewBox="0 0 24 24"
      >
        <path
          strokeLinecap="round"
          strokeLinejoin="round"
          strokeWidth={1.75}
          d="M7 7h.01M7 3h5a2 2 0 011.414.586l7 7a2 2 0 010 2.828l-5 5a2 2 0 01-2.828 0l-7-7A2 2 0 014 9V4a1 1 0 011-1z"
        />
      </svg>
      {tags.map((t) => (
        <span
          key={t.id}
          className="inline-flex items-center gap-1 rounded-sm bg-reader-hover px-1.5 py-0.5 text-ui-small font-label"
        >
          #{t.name}
          <button
            onClick={() => remove(t)}
            aria-label={`Remove tag ${t.name}`}
            className="text-reader-text-muted transition-colors hover:text-reader-text"
          >
            ×
          </button>
        </span>
      ))}
      <input
        list="feedlight-tag-suggestions"
        value={input}
        onChange={(e) => setInput(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === ",") {
            e.preventDefault();
            add();
          }
        }}
        onBlur={add}
        placeholder="Add tag…"
        className="min-w-[6rem] flex-1 bg-transparent text-ui-small placeholder:text-reader-text-muted focus:outline-none"
      />
      <datalist id="feedlight-tag-suggestions">
        {allNames.map((n) => (
          <option key={n} value={n} />
        ))}
      </datalist>
    </div>
  );
}

// ─── PaneHeader ───────────────────────────────────────────────────────────────

/**
 * Adds the article to the newsletter draft, with a one-line public comment
 * and optionally one highlight as its quote.
 */
function IssueButton({ issue }: { issue: IssueControls }) {
  const [open, setOpen] = useState(false);
  // What's being typed; null shows the saved comment, which can also change
  // in the Newsletter view.
  const [typing, setTyping] = useState<string | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const inIssue = issue.pick !== null;
  const comment = typing ?? issue.pick?.comment ?? "";

  useEffect(() => {
    if (!open) return;
    function onDown(e: MouseEvent) {
      if (ref.current && !ref.current.contains(e.target as Node)) close();
    }
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  });

  function saveComment() {
    if (issue.pick && typing !== null && typing !== issue.pick.comment)
      issue.onComment(typing);
    setTyping(null);
  }

  function close() {
    saveComment();
    setOpen(false);
  }

  function toggle() {
    if (open) return close();
    if (!inIssue) issue.onAdd();
    setOpen(true);
  }

  const label = inIssue ? "In this week's issue" : "Add to this week's issue";
  return (
    <div ref={ref} className="relative shrink-0">
      <button
        onClick={toggle}
        aria-label={label}
        aria-expanded={open}
        title={label}
        className={`flex h-7 w-7 items-center justify-center rounded transition-colors hover:bg-reader-hover ${inIssue ? "text-reader-text" : "text-reader-text-muted hover:text-reader-text"}`}
      >
        <svg
          className="h-3.5 w-3.5"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth={1.75}
          strokeLinecap="round"
          strokeLinejoin="round"
        >
          <path d="M4 5h12a2 2 0 012 2v11a2 2 0 01-2 2H6a2 2 0 01-2-2V5z" />
          <path d="M18 9h1a1 1 0 011 1v8a2 2 0 01-2 2" />
          {inIssue ? (
            <path d="M7.5 12.5l2 2 4-4.5" />
          ) : (
            <path d="M11 9v7M7.5 12.5h7" />
          )}
        </svg>
      </button>

      {open && issue.pick && (
        <div className="absolute right-0 top-9 z-50 w-72 space-y-3 rounded-lg border border-reader-border bg-reader-bg p-3 shadow-lg">
          <p className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-reader-text-muted">
            In this week&rsquo;s issue
          </p>
          <label className="block space-y-1">
            <span className="text-xs font-body text-reader-text">
              Why it&rsquo;s worth reading{" "}
              <span className="text-reader-text-muted">(optional)</span>
            </span>
            <textarea
              autoFocus
              rows={2}
              value={comment}
              onChange={(e) => setTyping(e.target.value)}
              onBlur={saveComment}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  close();
                }
                if (e.key === "Escape") close();
              }}
              placeholder="One line for your readers…"
              className="w-full resize-none rounded border border-reader-border bg-reader-hover px-2 py-1.5 text-xs font-body text-reader-text focus:outline-none focus:ring-1 focus:ring-reader-text-muted"
            />
          </label>
          {issue.quotes.length > 0 && (
            <label className="block space-y-1">
              <span className="text-xs font-body text-reader-text">Quote</span>
              <select
                value={issue.pick.quote ?? ""}
                onChange={(e) => issue.onQuote(e.target.value || null)}
                className="w-full rounded border border-reader-border bg-reader-hover px-2 py-1.5 text-xs font-body text-reader-text"
              >
                <option value="">No quote</option>
                {issue.quotes.map((q) => (
                  <option key={q} value={q}>
                    {q.length > 70 ? `${q.slice(0, 70)}…` : q}
                  </option>
                ))}
              </select>
            </label>
          )}
          <div className="flex items-center justify-between">
            <button
              onClick={() => {
                issue.onRemove();
                setOpen(false);
              }}
              className="text-xs font-label text-reader-text-muted transition-colors hover:text-error"
            >
              Remove from issue
            </button>
            <button
              onClick={close}
              className="rounded bg-reader-hover px-3 py-1 text-xs font-label text-reader-text transition-colors hover:opacity-80"
            >
              Done
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

function PaneHeader({
  title,
  url,
  onClose,
  onMinimize,
  speech,
  keyPoints,
  chat,
  settings,
  highlights,
  save,
  issue,
}: {
  title: string | null;
  url: string;
  onClose: () => void;
  onMinimize?: () => void;
  speech?: SpeechControls;
  keyPoints?: KeyPointsControls;
  chat?: ChatControls;
  settings?: ReaderSettings;
  highlights?: HighlightControls;
  save?: SaveControls;
  issue?: IssueControls;
}) {
  const [isDropdownOpen, setIsDropdownOpen] = useState(false);
  const dropdownRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    function handleClickOutside(e: MouseEvent) {
      if (
        dropdownRef.current &&
        !dropdownRef.current.contains(e.target as Node)
      )
        setIsDropdownOpen(false);
    }
    if (isDropdownOpen)
      document.addEventListener("mousedown", handleClickOutside);
    return () => document.removeEventListener("mousedown", handleClickOutside);
  }, [isDropdownOpen]);

  const domain = (() => {
    try {
      return new URL(url).hostname.replace(/^www\./, "");
    } catch {
      return "";
    }
  })();

  return (
    <div className="flex items-center gap-3 border-b border-reader-border bg-reader-header-bg px-4 py-3 shrink-0 text-reader-text transition-colors duration-200">
      <button
        onClick={onClose}
        aria-label="Close article pane"
        className="flex h-7 w-7 shrink-0 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
      >
        <svg
          className="h-4 w-4"
          fill="none"
          stroke="currentColor"
          viewBox="0 0 24 24"
        >
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            strokeWidth={2}
            d="M6 18L18 6M6 6l12 12"
          />
        </svg>
      </button>

      {onMinimize && (
        <button
          onClick={onMinimize}
          aria-label="Minimize to mini player"
          title="Minimize"
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
        >
          <svg
            className="h-4 w-4"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth={2}
              d="M19 9l-7 7-7-7"
            />
          </svg>
        </button>
      )}

      <div className="flex min-w-0 flex-1 flex-col">
        {title && (
          <span className="truncate text-ui-label font-headline font-semibold leading-tight">
            {title}
          </span>
        )}
        <span className="truncate text-ui-small font-label uppercase tracking-[0.14em] text-reader-text-muted">
          {domain}
        </span>
      </div>

      {/* Save (bookmark) button */}
      {save && (
        <button
          onClick={save.onToggle}
          aria-label={save.saved ? "Remove from Saved" : "Save article"}
          title={save.saved ? "Remove from Saved" : "Save article"}
          className={`flex h-7 w-7 shrink-0 items-center justify-center rounded transition-colors hover:bg-reader-hover ${save.saved ? "text-reader-text" : "text-reader-text-muted hover:text-reader-text"}`}
        >
          <svg
            className="h-3.5 w-3.5"
            viewBox="0 0 24 24"
            fill={save.saved ? "currentColor" : "none"}
            stroke="currentColor"
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth={1.75}
              d="M5 5a2 2 0 012-2h10a2 2 0 012 2v16l-7-3.5L5 21V5z"
            />
          </svg>
        </button>
      )}

      {issue && <IssueButton issue={issue} />}

      {/* Key points button */}
      {keyPoints && (
        <button
          onClick={keyPoints.loading ? undefined : keyPoints.onGenerate}
          disabled={keyPoints.loading}
          aria-label={
            keyPoints.hasPoints ? "Regenerate key points" : "Get key points"
          }
          title={
            keyPoints.hasPoints ? "Regenerate key points" : "Get key points"
          }
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text disabled:opacity-40"
        >
          {keyPoints.loading ? (
            <svg
              className="h-3.5 w-3.5 animate-spin"
              fill="none"
              viewBox="0 0 24 24"
            >
              <circle
                className="opacity-25"
                cx="12"
                cy="12"
                r="10"
                stroke="currentColor"
                strokeWidth="2"
              />
              <path
                className="opacity-75"
                fill="currentColor"
                d="M4 12a8 8 0 018-8v8H4z"
              />
            </svg>
          ) : (
            <svg
              className="h-3.5 w-3.5"
              fill="none"
              stroke="currentColor"
              viewBox="0 0 24 24"
            >
              <path
                strokeLinecap="round"
                strokeLinejoin="round"
                strokeWidth={1.75}
                d="M9.813 15.904L9 18.75l-.813-2.846a4.5 4.5 0 00-3.09-3.09L2.25 12l2.846-.813a4.5 4.5 0 003.09-3.09L9 5.25l.813 2.846a4.5 4.5 0 003.09 3.09L15.75 12l-2.846.813a4.5 4.5 0 00-3.09 3.09z"
              />
            </svg>
          )}
        </button>
      )}

      {/* Chat button */}
      {chat && (
        <button
          onClick={chat.onToggle}
          aria-label="Ask about article"
          title="Ask about this article"
          className={`flex h-7 w-7 shrink-0 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text ${chat.open ? "bg-reader-hover text-reader-text" : ""}`}
        >
          <svg
            className="h-3.5 w-3.5"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth={1.75}
              d="M8 12h.01M12 12h.01M16 12h.01M21 12c0 4.418-4.03 8-9 8a9.863 9.863 0 01-4.255-.949L3 20l1.395-3.72C3.512 15.042 3 13.574 3 12c0-4.418 4.03-8 9-8s9 3.582 9 8z"
            />
          </svg>
        </button>
      )}

      {/* Highlights button */}
      {highlights && (
        <button
          onClick={highlights.onToggle}
          aria-label="Highlights"
          title="Highlights"
          className={`relative flex h-7 w-7 shrink-0 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text ${highlights.open ? "bg-reader-hover text-reader-text" : ""}`}
        >
          <svg
            className="h-3.5 w-3.5"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth={1.75}
              d="M15.232 5.232l3.536 3.536m-2.036-5.036a2.5 2.5 0 113.536 3.536L6.5 21.036H3v-3.572L16.732 3.732z"
            />
          </svg>
          {highlights.count > 0 && (
            <span className="absolute -right-0.5 -top-0.5 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-reader-primary px-0.5 text-[8px] font-bold text-white">
              {highlights.count}
            </span>
          )}
        </button>
      )}

      {/* TTS controls */}
      {speech && (
        <div className="flex items-center gap-1">
          <button
            onClick={speech.onCycleSpeed}
            aria-label="Playback speed"
            title="Playback speed"
            className="flex h-7 min-w-7 shrink-0 items-center justify-center rounded px-1 text-ui-small font-bold text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
          >
            {speech.speed}×
          </button>
          {speech.state === "playing" ? (
            <button
              onClick={speech.onPause}
              aria-label="Pause"
              className="flex h-7 w-7 shrink-0 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
            >
              <svg
                className="h-3.5 w-3.5"
                fill="currentColor"
                viewBox="0 0 24 24"
              >
                <path d="M6 19h4V5H6v14zm8-14v14h4V5h-4z" />
              </svg>
            </button>
          ) : (
            <button
              onClick={speech.onPlay}
              aria-label="Listen"
              className="flex h-7 w-7 shrink-0 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
            >
              <svg
                className="h-3.5 w-3.5"
                fill="currentColor"
                viewBox="0 0 24 24"
              >
                <path d="M8 5v14l11-7z" />
              </svg>
            </button>
          )}
          {speech.state !== "idle" && (
            <button
              onClick={speech.onStop}
              aria-label="Stop"
              className="flex h-7 w-7 shrink-0 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
            >
              <svg
                className="h-3.5 w-3.5"
                fill="currentColor"
                viewBox="0 0 24 24"
              >
                <path d="M6 6h12v12H6z" />
              </svg>
            </button>
          )}
        </div>
      )}

      {/* Reader settings */}
      {settings && (
        <div className="relative" ref={dropdownRef}>
          <button
            onClick={() => setIsDropdownOpen(!isDropdownOpen)}
            aria-label="Reader settings"
            className={`flex h-7 w-7 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text ${isDropdownOpen ? "bg-reader-hover text-reader-text" : ""}`}
          >
            <span className="font-headline text-ui-label font-bold">Aa</span>
          </button>
          {isDropdownOpen && (
            <div className="absolute right-0 mt-2 w-72 origin-top-right rounded-lg border border-reader-border bg-reader-header-bg p-4 ambient-shadow z-50 text-reader-text">
              <h4 className="text-ui-small font-label font-bold uppercase tracking-wider text-reader-text-muted mb-3">
                Display settings
              </h4>
              <div className="mb-4">
                <span className="block text-ui-small text-reader-text-muted mb-2">
                  Font
                </span>
                <div className="grid grid-cols-3 gap-1">
                  {[
                    { id: "sans", label: "Sans" },
                    { id: "serif", label: "Serif" },
                    { id: "mono", label: "Mono" },
                  ].map((f) => (
                    <button
                      key={f.id}
                      onClick={() =>
                        settings.onChangeFontFamily(
                          f.id as "sans" | "serif" | "mono",
                        )
                      }
                      className={`rounded px-2 py-1.5 text-center text-xs border transition-all ${settings.fontFamily === f.id ? "bg-reader-primary text-white border-transparent font-bold" : "border-reader-border hover:bg-reader-hover"}`}
                    >
                      {f.label}
                    </button>
                  ))}
                </div>
              </div>
              <div className="mb-4">
                <span className="block text-ui-small text-reader-text-muted mb-2">
                  Font Size
                </span>
                <div className="flex items-center justify-between gap-2 border border-reader-border rounded p-1">
                  <button
                    onClick={() =>
                      settings.onChangeFontSize(
                        Math.max(settings.fontSize - 1, 14),
                      )
                    }
                    disabled={settings.fontSize <= 14}
                    className="flex h-7 w-12 items-center justify-center rounded text-xs font-bold transition-colors hover:bg-reader-hover disabled:opacity-30"
                  >
                    A−
                  </button>
                  <span className="text-xs font-bold">
                    {settings.fontSize}px
                  </span>
                  <button
                    onClick={() =>
                      settings.onChangeFontSize(
                        Math.min(settings.fontSize + 1, 28),
                      )
                    }
                    disabled={settings.fontSize >= 28}
                    className="flex h-7 w-12 items-center justify-center rounded text-xs font-bold transition-colors hover:bg-reader-hover disabled:opacity-30"
                  >
                    A+
                  </button>
                </div>
              </div>
              <div className="mb-4">
                <span className="block text-ui-small text-reader-text-muted mb-2">
                  Width
                </span>
                <div className="grid grid-cols-3 gap-1">
                  {[
                    { id: "narrow", label: "Narrow" },
                    { id: "medium", label: "Medium" },
                    { id: "wide", label: "Wide" },
                  ].map((w) => (
                    <button
                      key={w.id}
                      onClick={() =>
                        settings.onChangeColumnWidth(
                          w.id as "narrow" | "medium" | "wide",
                        )
                      }
                      className={`rounded py-1 text-center text-xs border transition-all ${settings.columnWidth === w.id ? "bg-reader-primary text-white border-transparent font-bold" : "border-reader-border hover:bg-reader-hover"}`}
                    >
                      {w.label}
                    </button>
                  ))}
                </div>
              </div>
              <div>
                <span className="block text-ui-small text-reader-text-muted mb-2">
                  Spacing
                </span>
                <div className="grid grid-cols-3 gap-1">
                  {[
                    { id: "compact", label: "Compact" },
                    { id: "normal", label: "Normal" },
                    { id: "roomy", label: "Roomy" },
                  ].map((lh) => (
                    <button
                      key={lh.id}
                      onClick={() =>
                        settings.onChangeLineHeight(
                          lh.id as "compact" | "normal" | "roomy",
                        )
                      }
                      className={`rounded py-1 text-center text-xs border transition-all ${settings.lineHeight === lh.id ? "bg-reader-primary text-white border-transparent font-bold" : "border-reader-border hover:bg-reader-hover"}`}
                    >
                      {lh.label}
                    </button>
                  ))}
                </div>
              </div>
            </div>
          )}
        </div>
      )}

      <button
        onClick={() => openUrl(url)}
        aria-label="Open in browser"
        className="flex h-7 w-7 shrink-0 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
      >
        <svg
          className="h-3.5 w-3.5"
          fill="none"
          stroke="currentColor"
          viewBox="0 0 24 24"
        >
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            strokeWidth={2}
            d="M10 6H6a2 2 0 00-2 2v10a2 2 0 002 2h10a2 2 0 002-2v-4M14 4h6m0 0v6m0-6L10 14"
          />
        </svg>
      </button>
    </div>
  );
}

const chatMarkdownComponents = {
  p: ({ children }: { children?: React.ReactNode }) => (
    <p className="mb-2 last:mb-0">{children}</p>
  ),
  ul: ({ children }: { children?: React.ReactNode }) => (
    <ul className="mb-2 ml-4 list-disc space-y-1 last:mb-0">{children}</ul>
  ),
  ol: ({ children }: { children?: React.ReactNode }) => (
    <ol className="mb-2 ml-4 list-decimal space-y-1 last:mb-0">{children}</ol>
  ),
  li: ({ children }: { children?: React.ReactNode }) => (
    <li className="leading-relaxed">{children}</li>
  ),
  strong: ({ children }: { children?: React.ReactNode }) => (
    <strong className="font-semibold">{children}</strong>
  ),
  h1: ({ children }: { children?: React.ReactNode }) => (
    <p className="font-bold mb-1.5">{children}</p>
  ),
  h2: ({ children }: { children?: React.ReactNode }) => (
    <p className="font-bold mb-1.5">{children}</p>
  ),
  h3: ({ children }: { children?: React.ReactNode }) => (
    <p className="font-semibold mb-1">{children}</p>
  ),
  code: ({ children }: { children?: React.ReactNode }) => (
    <code className="bg-reader-bg rounded px-1 font-mono text-xs">
      {children}
    </code>
  ),
};

function ChatPanel({
  messages,
  loading,
  streaming,
  suggestions,
  suggestionsLoading,
  quote,
  onClearQuote,
  onSend,
  onClose,
  model,
  filled = false,
}: {
  messages: ChatMessageEntry[];
  loading: boolean;
  streaming: string | null;
  suggestions: string[];
  suggestionsLoading: boolean;
  quote: string | null;
  onClearQuote: () => void;
  onSend: (q: string) => void;
  onClose: () => void;
  model: string;
  /** Fills its container (the shell's chat column) instead of being a drawer. */
  filled?: boolean;
}) {
  const [input, setInput] = useState("");
  const [panelHeight, setPanelHeight] = useState(480);
  const isDragging = useRef(false);
  const dragStartY = useRef(0);
  const dragStartHeight = useRef(0);
  const bottomRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages, loading, streaming, suggestions]);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  function onDragHandleMouseDown(e: React.MouseEvent) {
    e.preventDefault();
    isDragging.current = true;
    dragStartY.current = e.clientY;
    dragStartHeight.current = panelHeight;
    document.body.style.cursor = "ns-resize";
    document.body.style.userSelect = "none";

    function onMouseMove(ev: MouseEvent) {
      if (!isDragging.current) return;
      const delta = dragStartY.current - ev.clientY;
      const next = Math.min(
        Math.max(dragStartHeight.current + delta, 200),
        window.innerHeight * 0.8,
      );
      setPanelHeight(next);
    }

    function onMouseUp() {
      isDragging.current = false;
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      document.removeEventListener("mousemove", onMouseMove);
      document.removeEventListener("mouseup", onMouseUp);
    }

    document.addEventListener("mousemove", onMouseMove);
    document.addEventListener("mouseup", onMouseUp);
  }

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    const q = input.trim();
    if (!q || loading) return;
    setInput("");
    onSend(q);
  }

  function handleSuggestion(q: string) {
    onSend(q);
  }

  return (
    <div
      className={
        filled
          ? "flex h-full flex-col border-l border-reader-border bg-reader-bg"
          : "flex flex-col border-t border-reader-border bg-reader-bg"
      }
      style={filled ? undefined : { height: `${panelHeight}px` }}
    >
      {!filled && (
        <div
          onMouseDown={onDragHandleMouseDown}
          className="flex items-center justify-center h-3 shrink-0 cursor-ns-resize hover:bg-reader-hover/60 transition-colors group"
          aria-label="Drag to resize"
        >
          <div className="w-8 h-1 rounded-full bg-reader-border group-hover:bg-reader-text-muted transition-colors" />
        </div>
      )}

      {/* Chat header */}
      <div className="flex items-center justify-between px-4 py-2.5 border-b border-reader-border shrink-0">
        <span className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-reader-text-muted">
          Ask · {model}
        </span>
        <button
          onClick={onClose}
          aria-label="Close chat"
          className="flex h-6 w-6 items-center justify-center rounded text-reader-text-muted hover:bg-reader-hover hover:text-reader-text transition-colors"
        >
          <svg
            className="h-3.5 w-3.5"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth={2}
              d="M6 18L18 6M6 6l12 12"
            />
          </svg>
        </button>
      </div>

      {/* Message list */}
      <div className="flex-1 overflow-y-auto px-4 py-4 space-y-4 min-h-0">
        {messages.length === 0 &&
          !loading &&
          suggestions.length === 0 &&
          !suggestionsLoading && (
            <p className="text-sm text-reader-text-muted text-center pt-6">
              Ask a question about this article.
            </p>
          )}
        {messages.map((msg, i) => (
          <div
            key={i}
            className={`flex ${msg.role === "user" ? "justify-end" : "justify-start"}`}
          >
            <div
              className={`max-w-[85%] rounded-xl px-4 py-2.5 text-sm leading-relaxed ${
                msg.role === "user"
                  ? "bg-reader-primary text-white"
                  : "bg-reader-hover text-reader-text border border-reader-border"
              }`}
            >
              {msg.role === "user" ? (
                msg.content
              ) : (
                <ReactMarkdown components={chatMarkdownComponents}>
                  {msg.content}
                </ReactMarkdown>
              )}
            </div>
          </div>
        ))}
        {loading && streaming && (
          <div className="flex justify-start">
            <div className="max-w-[85%] rounded-xl px-4 py-2.5 text-sm leading-relaxed bg-reader-hover text-reader-text border border-reader-border">
              <ReactMarkdown components={chatMarkdownComponents}>
                {streaming}
              </ReactMarkdown>
            </div>
          </div>
        )}
        {loading && !streaming && (
          <div className="flex justify-start">
            <div className="bg-reader-hover border border-reader-border rounded-xl px-4 py-3">
              <span className="flex gap-1.5 items-center h-4">
                <span
                  className="w-2 h-2 rounded-full bg-reader-text-muted animate-bounce"
                  style={{ animationDelay: "0ms" }}
                />
                <span
                  className="w-2 h-2 rounded-full bg-reader-text-muted animate-bounce"
                  style={{ animationDelay: "150ms" }}
                />
                <span
                  className="w-2 h-2 rounded-full bg-reader-text-muted animate-bounce"
                  style={{ animationDelay: "300ms" }}
                />
              </span>
            </div>
          </div>
        )}

        {/* Suggested questions */}
        {!loading && (suggestions.length > 0 || suggestionsLoading) && (
          <div className="flex flex-col gap-2 pt-1">
            {suggestionsLoading && suggestions.length === 0 && (
              <div className="flex flex-col gap-2">
                {[1, 2, 3].map((i) => (
                  <div
                    key={i}
                    className="h-8 w-3/4 rounded-full bg-reader-hover animate-pulse"
                  />
                ))}
              </div>
            )}
            {suggestions.map((q, i) => (
              <button
                key={i}
                onClick={() => handleSuggestion(q)}
                className="self-start text-left rounded-full border border-reader-border bg-reader-hover px-4 py-1.5 text-sm text-reader-text-muted hover:bg-reader-primary hover:text-white hover:border-transparent transition-colors leading-snug"
              >
                {q}
              </button>
            ))}
          </div>
        )}

        <div ref={bottomRef} />
      </div>

      {/* Pending quote from text selection */}
      {quote && (
        <div className="flex items-start gap-2 px-4 pt-2.5 border-t border-reader-border shrink-0">
          <p className="flex-1 text-xs italic text-reader-text-muted border-l-2 border-reader-primary pl-2.5 line-clamp-2">
            “{quote}”
          </p>
          <button
            onClick={onClearQuote}
            aria-label="Remove quote"
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded text-reader-text-muted hover:bg-reader-hover hover:text-reader-text transition-colors"
          >
            <svg
              className="h-3 w-3"
              fill="none"
              stroke="currentColor"
              viewBox="0 0 24 24"
            >
              <path
                strokeLinecap="round"
                strokeLinejoin="round"
                strokeWidth={2}
                d="M6 18L18 6M6 6l12 12"
              />
            </svg>
          </button>
        </div>
      )}

      {/* Input */}
      <form
        onSubmit={handleSubmit}
        className={`flex items-center gap-2 px-4 py-3 shrink-0 ${quote ? "" : "border-t border-reader-border"}`}
      >
        <input
          ref={inputRef}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          placeholder="Ask a question…"
          disabled={loading}
          className="flex-1 bg-reader-hover border border-reader-border rounded-full px-4 py-2 text-sm text-reader-text placeholder:text-reader-text-muted outline-none focus:ring-1 focus:ring-reader-primary disabled:opacity-50 transition-colors"
        />
        <button
          type="submit"
          disabled={loading || !input.trim()}
          aria-label="Send"
          className="flex h-9 w-9 items-center justify-center rounded-full bg-reader-primary text-white disabled:opacity-40 hover:opacity-90 transition-opacity shrink-0"
        >
          <svg
            className="h-4 w-4"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth={2}
              d="M12 19l9 2-9-18-9 18 9-2zm0 0v-8"
            />
          </svg>
        </button>
      </form>
    </div>
  );
}

function LoadingSkeleton() {
  return (
    <div className="flex flex-col gap-4 p-8 animate-pulse">
      <div className="h-6 w-3/4 rounded bg-reader-hover" />
      <div className="h-3 w-1/3 rounded bg-reader-hover" />
      <div className="mt-4 flex flex-col gap-3">
        {[100, 95, 88, 100, 72, 90, 60].map((w, i) => (
          <div
            key={i}
            className="h-3 rounded bg-reader-hover"
            style={{ width: `${w}%` }}
          />
        ))}
      </div>
    </div>
  );
}

// ─── Main component ───────────────────────────────────────────────────────────

export default function ArticlePane({
  url,
  title,
  itemId,
  content,
  docked = false,
  onClose,
}: Props) {
  const [result, setResult] = useState<ExtractResult>({ state: "loading" });
  // Save state. Feed articles (itemId set) save by starring the item; external
  // (⌘L) reads, which have no itemId, save by becoming an item in Saved.
  const isExternal = !itemId;
  const [isSaved, setIsSaved] = useState(false);
  // For external (⌘L) reads: the saved item's id once saved, so tags can attach.
  const [savedItemId, setSavedItemId] = useState<string | null>(null);
  const tagItemId = itemId ?? savedItemId;
  // Collapse the pane into a floating mini-player (keeps TTS playing).
  // Garamond at 20px is Lumina's reading default. Garamond runs small for its
  // point size, so 20 here sits close to the old 14px sans in apparent size.
  // Anyone with saved settings keeps theirs — this only affects a fresh reader.
  const [fontFamily, setFontFamily] = useState<"sans" | "serif" | "mono">(
    "serif",
  );
  const [fontSize, setFontSize] = useState(20);
  const [columnWidth, setColumnWidth] = useState<"narrow" | "medium" | "wide">(
    "medium",
  );
  const [lineHeight, setLineHeight] = useState<"compact" | "normal" | "roomy">(
    "normal",
  );

  // Scroll progress
  const scrollRef = useRef<HTMLDivElement>(null);
  const progressBarRef = useRef<HTMLDivElement>(null);
  const progressRafRef = useRef(0);

  // Persisted reading progress (only when opened from the timeline with an itemId)
  const [resumeProgress, setResumeProgress] = useState(0);
  const restoredRef = useRef(false);
  const lastProgressRef = useRef(0);
  const saveProgressTimerRef = useRef(0);

  // TTS state
  const [speechState, setSpeechState] = useState<SpeechState>("idle");
  const [currentParagraphIndex, setCurrentParagraphIndex] = useState<
    number | null
  >(null);
  const lastTtsScrollRef = useRef<number | null>(null);
  const [speed, setSpeed] = useState(1);
  const speedRef = useRef(1);
  // Why read-aloud stopped, and where, so the reader can offer a retry.
  const [speechError, setSpeechError] = useState<{
    message: string;
    index: number;
  } | null>(null);
  const audioRef = useRef<HTMLAudioElement | null>(null);
  // Web Speech utterance, for the "web" fallback engine.
  const utterRef = useRef<SpeechSynthesisUtterance | null>(null);
  // Engine resolved once per playback session. "system" is the Mac's own
  // voices through `say`, played as audio like the cloud engines; "web" is
  // the webview's Web Speech API, used only where `say` isn't available
  // (WebKit hides downloaded voices from it). A cloud engine without a key
  // falls back to whichever of the two works.
  const engineRef = useRef<TtsEngine | "web">("system");
  const freeEngineRef = useRef<"system" | "web">("system");
  // System voice picked in Settings ("" = automatic), read once per session,
  // and the installed voice chosen for this article.
  const systemVoiceRef = useRef("");
  const nativeVoiceRef = useRef<string | null>(null);
  const isPlayingRef = useRef(false);
  // Incremented on stop/jump so stale in-flight synthesis results are discarded
  const playSessionRef = useRef(0);
  // Audio engines: paragraph index -> in-flight/resolved base64 audio promise.
  // Lets us synthesize the next paragraph while the current one plays, hiding
  // the network round-trip. Cleared on stop/jump (see stopSpeech/jumpToParagraph).
  const ttsCacheRef = useRef(new Map<number, Promise<string>>());
  const titleRef = useRef<HTMLHeadingElement>(null);
  const articleContentRef = useRef<HTMLDivElement>(null);

  const [aiSettings, setAiSettings] = useState<AiSettings | null>(null);

  // Chat state
  const { chatOpen, setChatOpen, minimized, setMinimized, chatSlot } =
    useReader();
  const [chatMessages, setChatMessages] = useState<ChatMessageEntry[]>([]);
  const [chatLoading, setChatLoading] = useState(false);
  const [chatStream, setChatStream] = useState<string | null>(null);
  const [suggestions, setSuggestions] = useState<string[]>([]);
  const [suggestionsLoading, setSuggestionsLoading] = useState(false);

  // Text selection toolbar
  const [selToolbar, setSelToolbar] = useState<SelectionToolbar | null>(null);
  const [pendingQuote, setPendingQuote] = useState<string | null>(null);

  // Highlights
  const [highlights, setHighlights] = useState<Highlight[]>([]);
  const [highlightsOpen, setHighlightsOpen] = useState(false);
  // The note box under a highlight. `focus` is false right after creating a
  // highlight, so the box can be ignored, and true when opening an existing one.
  const [activeNote, setActiveNote] = useState<{
    id: string;
    x: number;
    y: number;
    focus: boolean;
  } | null>(null);
  const [noteDraft, setNoteDraft] = useState("");
  const notePopoverRef = useRef<HTMLDivElement>(null);
  // This article's Obsidian note, once one exists. Keyed by item so a note
  // found for a previous article is never shown for the next one.
  const [obsidianNoteState, setObsidianNoteState] = useState<{
    itemId: string;
    path: string;
  } | null>(null);

  // Key points
  const [takeaways, setTakeaways] = useState<string[] | null>(null);
  const [takeawaysLoading, setTakeawaysLoading] = useState(false);
  const [takeawaysOpen, setTakeawaysOpen] = useState(true);
  const [takeawaysError, setTakeawaysError] = useState<string | null>(null);
  // Bumped by every key-points run and every article change. A run whose
  // number is no longer current drops its result, so an answer for one
  // article can never land on the next.
  const takeawaysRunRef = useRef(0);

  // Link hover previews
  const [linkPreview, setLinkPreview] = useState<LinkPreviewCard | null>(null);
  const previewCacheRef = useRef(new Map<string, LinkPreviewData | null>());
  const hoverTimerRef = useRef(0);
  const hoverUrlRef = useRef<string | null>(null);

  // Ambient accent derived from the article's lead image
  const [accentHue, setAccentHue] = useState<number | null>(null);

  const isYT = isYouTubeWatch(url);

  // YouTube can't be embedded in the production app (tauri:// origin → no
  // referrer → playback error 153), so play it top-level in its own window.
  async function openVideoWindow() {
    try {
      await invoke("open_video_window", { url, title });
    } catch (e) {
      console.error("Failed to open video window:", e);
    }
  }

  // Auto-open the video window once per YouTube article.
  const openedVideoUrlRef = useRef<string | null>(null);
  useEffect(() => {
    if (!isYT || openedVideoUrlRef.current === url) return;
    openedVideoUrlRef.current = url;
    openVideoWindow();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isYT, url]);

  const articleLang = result.state === "ok" ? (result.lang ?? null) : null;

  const paragraphs = useMemo(() => {
    if (result.state !== "ok") return [];
    return [result.title, ...articleParagraphs(result.content)];
  }, [result]);

  const taggedContent = useMemo(() => {
    if (result.state !== "ok") return "";
    return tagSpeakableBlocks(result.content);
  }, [result]);

  const readMinutes = useMemo(() => {
    if (paragraphs.length === 0) return null;
    const words = paragraphs.join(" ").split(/\s+/).filter(Boolean).length;
    return Math.max(1, Math.round(words / 220));
  }, [paragraphs]);

  function handleScroll() {
    setSelToolbar(null);
    setLinkPreview(null);
    cancelAnimationFrame(progressRafRef.current);
    progressRafRef.current = requestAnimationFrame(() => {
      const el = scrollRef.current;
      if (!el) return;
      const max = el.scrollHeight - el.clientHeight;
      const p = max > 0 ? Math.min(el.scrollTop / max, 1) : 0;
      if (progressBarRef.current)
        progressBarRef.current.style.width = `${p * 100}%`;
      lastProgressRef.current = p;
      if (itemId && p > 0) {
        clearTimeout(saveProgressTimerRef.current);
        saveProgressTimerRef.current = window.setTimeout(() => {
          upsertItemState(itemId, { read_progress: p >= 0.97 ? 1 : p }).catch(
            () => {},
          );
        }, 800);
      }
    });
  }

  // (active-paragraph highlight is re-asserted below, after the highlight-painting
  // effect, so a repaint can't leave it stranded — see that effect.)

  useEffect(() => {
    const el = articleContentRef.current;
    if (!el) return;
    const handler = (e: MouseEvent) => {
      const anchor = (e.target as HTMLElement).closest("a");
      if (anchor?.href) {
        e.preventDefault();
        openUrl(anchor.href);
        return;
      }
      // While TTS is active, clicking a paragraph jumps playback there
      if (speechState === "idle") return;
      const sel = window.getSelection();
      if (sel && !sel.isCollapsed) return;
      const p = (e.target as HTMLElement).closest("[data-tts-idx]");
      if (!p) return;
      jumpToParagraph(Number(p.getAttribute("data-tts-idx")) + 1);
    };
    el.addEventListener("click", handler);
    return () => el.removeEventListener("click", handler);
  }, [taggedContent, speechState]); // eslint-disable-line react-hooks/exhaustive-deps

  // Track whether the current drag started inside the article content
  const mouseDownInArticle = useRef(false);

  // Selection toolbar: show on mouseup only when the drag started inside the article
  useEffect(() => {
    function onMouseDown(e: MouseEvent) {
      mouseDownInArticle.current = !!articleContentRef.current?.contains(
        e.target as Node,
      );
    }
    function onMouseUp() {
      if (!mouseDownInArticle.current) return;
      setTimeout(() => {
        const sel = window.getSelection();
        const container = articleContentRef.current;
        if (!sel || sel.isCollapsed || sel.rangeCount === 0 || !container) {
          setSelToolbar(null);
          return;
        }
        const text = sel.toString().trim();
        const range = sel.getRangeAt(0);
        if (!text || !container.contains(range.commonAncestorContainer)) {
          setSelToolbar(null);
          return;
        }
        const rect = range.getBoundingClientRect();
        const node = range.startContainer;
        const startEl =
          node.nodeType === Node.ELEMENT_NODE
            ? (node as Element)
            : node.parentElement;
        const ttsEl = startEl?.closest("[data-tts-idx]");
        let anchor: TextAnchor | null = null;
        try {
          anchor = anchorFromRange(container, range);
        } catch {
          /* selection stays usable without highlight */
        }
        setSelToolbar({
          x: Math.min(
            Math.max(rect.left + rect.width / 2, 90),
            window.innerWidth - 90,
          ),
          y: rect.top,
          text: text.slice(0, 1500),
          ttsIdx: ttsEl ? Number(ttsEl.getAttribute("data-tts-idx")) : null,
          anchor,
        });
      }, 0);
    }
    document.addEventListener("mousedown", onMouseDown);
    document.addEventListener("mouseup", onMouseUp);
    return () => {
      document.removeEventListener("mousedown", onMouseDown);
      document.removeEventListener("mouseup", onMouseUp);
    };
  }, []);

  // Paint highlight marks once the article DOM is in place; unwrap-then-reapply
  // keeps this idempotent across highlight changes (wrapping preserves the
  // text-node content, so anchors stay valid).
  useEffect(() => {
    const container = articleContentRef.current;
    if (!container || result.state !== "ok") return;
    unwrapHighlights(container);
    for (const h of highlights) {
      const range = findRange(container, h);
      if (range) wrapRangeWithMarks(range, h.id, !!h.note);
    }
  }, [result, highlights, taggedContent]);

  // Re-assert the TTS active-paragraph highlight after every render. Defined
  // after the highlight-painting effect so it runs last and can't be wiped by a
  // content repaint while audio is still on the same paragraph. Only scrolls
  // when the paragraph actually changes, so manual scrolling isn't hijacked.
  useEffect(() => {
    const title = titleRef.current;
    const container = articleContentRef.current;
    const active: HTMLElement | null =
      currentParagraphIndex === null
        ? null
        : currentParagraphIndex === 0
          ? title
          : (container?.querySelector(
              `[data-tts-idx="${currentParagraphIndex - 1}"]`,
            ) as HTMLElement | null);

    if (title && title !== active) title.classList.remove("tts-active");
    container?.querySelectorAll(".tts-active").forEach((el) => {
      if (el !== active) el.classList.remove("tts-active");
    });

    if (active) {
      active.classList.add("tts-active");
      if (currentParagraphIndex !== lastTtsScrollRef.current) {
        active.scrollIntoView({ behavior: "smooth", block: "nearest" });
      }
    }
    lastTtsScrollRef.current = currentParagraphIndex;
  });

  // Clicking a highlight opens its note popover
  useEffect(() => {
    const el = articleContentRef.current;
    if (!el) return;
    const handler = (e: MouseEvent) => {
      const mark = (e.target as HTMLElement).closest?.(
        "mark.reader-highlight",
      ) as HTMLElement | null;
      if (!mark || !el.contains(mark)) return;
      const id = mark.dataset.highlightId;
      if (!id) return;
      const sel = window.getSelection();
      if (sel && !sel.isCollapsed) return; // selecting inside a mark, not clicking it
      const rect = mark.getBoundingClientRect();
      const h = highlights.find((x) => x.id === id);
      setNoteDraft(h?.note ?? "");
      setActiveNote({
        id,
        x: Math.min(
          Math.max(rect.left + rect.width / 2, 150),
          window.innerWidth - 150,
        ),
        y: rect.bottom,
        focus: true,
      });
    };
    el.addEventListener("click", handler);
    return () => el.removeEventListener("click", handler);
  }, [taggedContent, highlights]);

  // Dismiss the note popover (saving the draft) when clicking outside it
  useEffect(() => {
    if (!activeNote) return;
    function onMouseDown(e: MouseEvent) {
      if (
        notePopoverRef.current &&
        !notePopoverRef.current.contains(e.target as Node)
      ) {
        saveActiveNote();
      }
    }
    document.addEventListener("mousedown", onMouseDown);
    return () => document.removeEventListener("mousedown", onMouseDown);
  }, [activeNote, noteDraft]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    try {
      const saved = localStorage.getItem("feedlight:reader-settings");
      if (saved) {
        const p = JSON.parse(saved);
        // p.theme may exist from before the single-surface reader; ignored.
        if (p.fontFamily) setFontFamily(p.fontFamily);
        if (p.fontSize) setFontSize(p.fontSize);
        if (p.columnWidth) setColumnWidth(p.columnWidth);
        if (p.lineHeight) setLineHeight(p.lineHeight);
        if (p.speed) {
          setSpeed(p.speed);
          speedRef.current = p.speed;
        }
      }
    } catch {
      /* ignore */
    }
  }, []);

  const saveSettings = useMemo(
    () =>
      (
        updates: Partial<{
          fontFamily: typeof fontFamily;
          fontSize: number;
          columnWidth: typeof columnWidth;
          lineHeight: typeof lineHeight;
          speed: number;
        }>,
      ) => {
        try {
          const current = {
            fontFamily,
            fontSize,
            columnWidth,
            lineHeight,
            speed,
            ...updates,
          };
          localStorage.setItem(
            "feedlight:reader-settings",
            JSON.stringify(current),
          );
        } catch {
          /* ignore */
        }
      },
    [fontFamily, fontSize, columnWidth, lineHeight, speed],
  );

  useEffect(() => {
    getAiSettings().then(setAiSettings).catch(console.error);
  }, []);

  // Flush the pending progress save when the item changes or the pane closes
  useEffect(() => {
    return () => {
      clearTimeout(saveProgressTimerRef.current);
      const p = lastProgressRef.current;
      if (itemId && p > 0) {
        upsertItemState(itemId, { read_progress: p >= 0.97 ? 1 : p }).catch(
          () => {},
        );
      }
    };
  }, [itemId]);

  // Load saved progress for the new item
  useEffect(() => {
    setResumeProgress(0);
    if (itemId)
      getItemProgress(itemId)
        .then(setResumeProgress)
        .catch(() => {});
  }, [itemId, url]);

  // Restore scroll position once content is rendered and saved progress is known
  useEffect(() => {
    if (restoredRef.current || isYT || result.state !== "ok") return;
    if (resumeProgress <= 0 || resumeProgress >= 0.97) return;
    restoredRef.current = true;
    const t = window.setTimeout(() => {
      const el = scrollRef.current;
      if (!el) return;
      const max = el.scrollHeight - el.clientHeight;
      if (max > 0) el.scrollTop = max * resumeProgress;
    }, 80);
    return () => clearTimeout(t);
  }, [result, resumeProgress, isYT]);

  // Reset per-article state on URL change
  useEffect(() => {
    if (progressBarRef.current) progressBarRef.current.style.width = "0%";
    lastProgressRef.current = 0;
    restoredRef.current = false;
    scrollRef.current?.scrollTo({ top: 0 });
    stopSpeech();
    setSpeechError(null);
    setChatOpen(false);
    setChatMessages([]);
    setChatLoading(false);
    setChatStream(null);
    setSuggestions([]);
    setSuggestionsLoading(false);
    setSelToolbar(null);
    setPendingQuote(null);
    takeawaysRunRef.current++;
    setTakeaways(null);
    setTakeawaysLoading(false);
    setTakeawaysOpen(true);
    setTakeawaysError(null);
    setLinkPreview(null);
    hoverUrlRef.current = null;
  }, [url]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    return () => {
      isPlayingRef.current = false;
      audioRef.current?.pause();
      window.speechSynthesis.cancel();
      cancelAnimationFrame(progressRafRef.current);
    };
  }, []);

  useEffect(() => {
    if (isYT) return;
    // Pre-extracted content (e.g. an imported PDF) — render it directly, no fetch.
    if (content) {
      setResult({ state: "ok", ...content });
      return;
    }
    setResult({ state: "loading" });
    let stale = false;

    (async () => {
      // Highlighted articles are archived locally — prefer that copy so
      // highlight anchors resolve against stable text (and opens are instant).
      if (itemId) {
        try {
          const archived = await getItemContent(itemId);
          if (archived && !stale) {
            setResult({ state: "ok", ...archived });
            return;
          }
        } catch {
          /* fall through to network */
        }
      }

      try {
        const html = await invoke<string>("fetch_article_html", { url });
        if (stale) return;
        const doc = new DOMParser().parseFromString(html, "text/html");
        // Set base URL so relative links resolve correctly
        const base = doc.createElement("base");
        base.href = url;
        doc.head.appendChild(base);

        const article = new Readability(doc).parse();
        if (!article) {
          setResult({
            state: "error",
            message: "Could not extract article content",
          });
          return;
        }
        setResult({
          state: "ok",
          title: article.title || article.excerpt || "",
          byline: article.byline ?? null,
          siteName: article.siteName ?? null,
          content: DOMPurify.sanitize(article.content ?? ""),
          lang: article.lang ?? null,
        });
      } catch (err) {
        if (!stale) setResult({ state: "error", message: String(err) });
      }
    })();

    return () => {
      stale = true;
    };
  }, [url, isYT, itemId, content]);

  // Whether this item comes from a feed (only those save here by starring),
  // whether it may go in the newsletter, and whether it's saved, kept in step
  // with the timeline and Saved view, which can change it while it's open.
  const [feedArticle, setFeedArticle] = useState(false);
  const [itemShareable, setItemShareable] = useState(false);
  useEffect(() => {
    if (!itemId) return;
    let stale = false;
    getItemSaveState(itemId)
      .then((state) => {
        if (stale) return;
        setFeedArticle(state.feedArticle);
        setItemShareable(state.shareable);
        setIsSaved(state.saved);
      })
      .catch(() => {});
    const stop = onSavedChange((id, saved) => {
      if (id === itemId) setIsSaved(saved);
    });
    return () => {
      stale = true;
      stop();
    };
  }, [itemId]);

  // The newsletter takes feed articles and web pages opened with ⌘L, never
  // PDFs or other local files. An unsaved ⌘L page has no item yet: adding it
  // to the issue saves it first (pickItemId is then its new Saved item).
  const shareable = itemId ? itemShareable : isShareable(true, url);
  const pickItemId = itemId ?? savedItemId;

  // This article's pick in the newsletter draft, if any.
  const [issuePick, setIssuePick] = useState<IssuePick | null>(null);
  useEffect(() => {
    if (!pickItemId || !shareable) return;
    let stale = false;
    const load = () =>
      getDraftPickFor(pickItemId)
        .then((pick) => {
          if (!stale) setIssuePick(pick);
        })
        .catch(() => {});
    load();
    const stop = onIssueChange(load);
    return () => {
      stale = true;
      stop();
    };
  }, [pickItemId, shareable]);

  // Track whether this external article is already saved (and its item id)
  useEffect(() => {
    if (!isExternal) return;
    let stale = false;
    getSavedArticleId(url)
      .then((id) => {
        if (!stale) {
          setSavedItemId(id);
          setIsSaved(!!id);
        }
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [url, isExternal]);

  // Load persisted highlights for this item
  useEffect(() => {
    if (!itemId) return;
    getHighlightsForItem(itemId)
      .then(setHighlights)
      .catch(() => {});
  }, [itemId]);

  // Track this article's Obsidian note so "Open in Obsidian" can appear.
  const noteItemId = itemId ?? savedItemId;
  const obsidianNote =
    noteItemId && obsidianNoteState?.itemId === noteItemId
      ? obsidianNoteState.path
      : null;
  useEffect(() => {
    if (!noteItemId) return;
    let stale = false;
    findObsidianNote(noteItemId)
      .then((path) => {
        if (!stale && path) setObsidianNoteState({ itemId: noteItemId, path });
      })
      .catch(() => {});
    const unsubscribe = onObsidianNoteWritten((id, path) => {
      if (id === noteItemId) setObsidianNoteState({ itemId: id, path });
    });
    return () => {
      stale = true;
      unsubscribe();
    };
  }, [noteItemId]);

  /**
   * Shows the key points for the open article. `open` (on load) only shows the
   * saved ones, so opening an article never calls a model. `generate` (the ✦
   * button, Retry) asks the model.
   */
  async function runKeyPoints(mode: "open" | "generate") {
    if (isYT || result.state !== "ok" || !aiSettings?.enabled) return;
    const run = ++takeawaysRunRef.current;
    const isCurrent = () => takeawaysRunRef.current === run;
    const config = aiConfig(aiSettings);
    setTakeawaysError(null);

    if (mode === "open") {
      setTakeaways(null);
      setTakeawaysLoading(false);
      if (itemId) {
        try {
          const cached = await getItemTakeaways(itemId);
          if (!isCurrent()) return;
          if (
            cached &&
            cached.model === config.model &&
            cached.takeaways.length > 0
          ) {
            setTakeaways(cached.takeaways);
            return;
          }
        } catch {
          /* nothing saved to show */
        }
      }
      return;
    }

    setTakeawaysLoading(true);
    const text = articleParagraphs(result.content).join("\n\n");
    try {
      const points = await invoke<string[]>("key_takeaways", {
        config,
        title: result.title || null,
        text,
      });
      if (!isCurrent()) return;
      if (points.length === 0) {
        setTakeawaysError("The model returned no key points.");
        return;
      }
      setTakeaways(points);
      setTakeawaysOpen(true);
      if (itemId) {
        setItemTakeaways(itemId, points, config.model)
          .then(() => queueObsidianSync(itemId))
          .catch(() => {});
      }
    } catch (err) {
      if (isCurrent()) setTakeawaysError(String(err));
    } finally {
      if (isCurrent()) setTakeawaysLoading(false);
    }
  }

  useEffect(() => {
    void runKeyPoints("open");
  }, [result, aiSettings, isYT, itemId]); // eslint-disable-line react-hooks/exhaustive-deps

  // Ambient accent: dominant hue of the article's first image
  useEffect(() => {
    setAccentHue(null);
    if (isYT || result.state !== "ok") return;
    const doc = new DOMParser().parseFromString(result.content, "text/html");
    const src = doc.querySelector("img")?.getAttribute("src");
    if (!src || !/^https?:/i.test(src)) return;
    let stale = false;
    invoke<{ mime: string; data: string }>("fetch_image_base64", { url: src })
      .then(
        ({ mime, data }) =>
          new Promise<HTMLImageElement>((resolve, reject) => {
            const img = new Image();
            img.onload = () => resolve(img);
            img.onerror = reject;
            img.src = `data:${mime};base64,${data}`;
          }),
      )
      .then((img) => {
        if (stale) return;
        const hue = dominantHue(img);
        if (hue !== null) setAccentHue(hue);
      })
      .catch(() => {
        /* keep default theme accent */
      });
    return () => {
      stale = true;
    };
  }, [result, isYT]);

  // Link hover previews
  useEffect(() => {
    const el = articleContentRef.current;
    if (!el) return;
    function onOver(e: MouseEvent) {
      const anchor = (e.target as HTMLElement).closest("a");
      if (!anchor?.href || !/^https?:/i.test(anchor.href)) return;
      const href = anchor.href;
      if (hoverUrlRef.current === href) return;
      hoverUrlRef.current = href;
      const rect = anchor.getBoundingClientRect();
      clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = window.setTimeout(async () => {
        let data = previewCacheRef.current.get(href);
        if (data === undefined) {
          try {
            const html = await invoke<string>("fetch_article_html", {
              url: href,
            });
            data = parseLinkPreview(html, href);
          } catch {
            data = null;
          }
          previewCacheRef.current.set(href, data);
        }
        if (!data || hoverUrlRef.current !== href) return;
        const domain = (() => {
          try {
            return new URL(href).hostname.replace(/^www\./, "");
          } catch {
            return "";
          }
        })();
        setLinkPreview({
          ...data,
          domain,
          x: Math.min(
            Math.max(rect.left + rect.width / 2, 152),
            window.innerWidth - 152,
          ),
          y: rect.bottom,
        });
      }, 450);
    }
    function onOut(e: MouseEvent) {
      const anchor = (e.target as HTMLElement).closest("a");
      if (!anchor || anchor.contains(e.relatedTarget as Node)) return;
      hoverUrlRef.current = null;
      clearTimeout(hoverTimerRef.current);
      setLinkPreview(null);
    }
    el.addEventListener("mouseover", onOver);
    el.addEventListener("mouseout", onOut);
    return () => {
      el.removeEventListener("mouseover", onOver);
      el.removeEventListener("mouseout", onOut);
      clearTimeout(hoverTimerRef.current);
    };
  }, [taggedContent]);

  // ── TTS handlers ────────────────────────────────────────────────────────────

  function stopSpeech() {
    playSessionRef.current++;
    ttsCacheRef.current.clear();
    isPlayingRef.current = false;
    if (audioRef.current) {
      audioRef.current.pause();
      audioRef.current = null;
    }
    window.speechSynthesis.cancel();
    utterRef.current = null;
    setSpeechState("idle");
    setCurrentParagraphIndex(null);
  }

  /** Stops reading and says why, instead of skipping on in silence. */
  function failSpeech(index: number, reason: string) {
    stopSpeech();
    setSpeechError({ index, message: reason });
  }

  function jumpToParagraph(index: number) {
    playSessionRef.current++;
    ttsCacheRef.current.clear();
    isPlayingRef.current = false;
    audioRef.current?.pause();
    audioRef.current = null;
    window.speechSynthesis.cancel();
    playParagraph(index);
  }

  /**
   * Google TTS: returns a cached or freshly-started synthesis promise for the
   * given paragraph. Failed requests are evicted so they can be retried.
   */
  function synthParagraph(index: number): Promise<string> {
    const cached = ttsCacheRef.current.get(index);
    if (cached) return cached;
    const text = paragraphs[index];
    const promise =
      engineRef.current === "system"
        ? invoke<string>("synthesize_speech_system", {
            text,
            voice: nativeVoiceRef.current,
          })
        : engineRef.current === "elevenlabs"
          ? invoke<string>("synthesize_speech_elevenlabs", { text })
          : invoke<string>("synthesize_speech", { text, lang: articleLang });
    promise.catch(() => ttsCacheRef.current.delete(index));
    ttsCacheRef.current.set(index, promise);
    return promise;
  }

  function cycleSpeed() {
    const next = nextSpeed(speed);
    setSpeed(next);
    speedRef.current = next;
    if (audioRef.current) audioRef.current.playbackRate = next;
    saveSettings({ speed: next });
    // A speaking system-voice utterance can't change rate mid-flight; restart
    // the current paragraph so the new speed takes effect immediately.
    if (
      engineRef.current === "web" &&
      speechState === "playing" &&
      currentParagraphIndex !== null
    ) {
      jumpToParagraph(currentParagraphIndex);
    }
  }

  /** Resolves the engine once, then starts reading at `from` (the top). */
  async function startSpeech(from = 0) {
    setSpeechError(null);
    ttsCacheRef.current.clear(); // drop any audio synthesized with a previous engine
    systemVoiceRef.current = await getSystemVoice().catch(() => "");
    try {
      const voices = await loadSystemVoices();
      freeEngineRef.current = "system";
      nativeVoiceRef.current =
        pickSystemVoice(
          asVoiceLike(voices),
          articleLang,
          systemVoiceRef.current || null,
        )?.name ?? null;
    } catch {
      freeEngineRef.current = "web";
      nativeVoiceRef.current = null;
    }
    const free = freeEngineRef.current;
    try {
      const pref = await getTtsEngine();
      if (pref === "google") {
        engineRef.current = (await hasGoogleTtsApiKey()) ? "google" : free;
      } else if (pref === "elevenlabs") {
        engineRef.current = (await hasElevenLabsApiKey()) ? "elevenlabs" : free;
      } else {
        engineRef.current = free;
      }
    } catch {
      engineRef.current = free;
    }
    playParagraph(from);
  }

  async function playParagraph(index: number) {
    if (index >= paragraphs.length) {
      stopSpeech();
      return;
    }

    const session = playSessionRef.current;
    setCurrentParagraphIndex(index);
    setSpeechState("playing");
    isPlayingRef.current = true;

    // Fallback: the webview's Web Speech API.
    if (engineRef.current === "web") {
      const utter = new SpeechSynthesisUtterance(paragraphs[index]);
      utter.rate = speedRef.current;
      const voice = pickSystemVoice(
        window.speechSynthesis.getVoices(),
        articleLang,
        systemVoiceRef.current || null,
      );
      if (voice) utter.voice = voice;
      const utterLang = voice?.lang || articleLang;
      if (utterLang) utter.lang = utterLang;
      utterRef.current = utter;
      const advance = () => {
        if (isPlayingRef.current && playSessionRef.current === session)
          playParagraph(index + 1);
      };
      utter.onend = advance;
      utter.onerror = (e) => {
        // Pausing, stopping and jumping cancel the utterance; that's not a
        // failure.
        if (e.error === "interrupted" || e.error === "canceled") return;
        if (isPlayingRef.current && playSessionRef.current === session)
          failSpeech(index, `The system voice failed (${e.error}).`);
      };
      window.speechSynthesis.speak(utter);
      return;
    }

    // Audio engines: the Mac's voices, Google or ElevenLabs.
    try {
      const b64 = await synthParagraph(index);
      if (!isPlayingRef.current || playSessionRef.current !== session) return;

      // Prefetch the next paragraph so its synthesis overlaps current playback,
      // hiding the API round-trip. Swallow rejections (e.g. no_api_key) here;
      // they're handled when that paragraph actually plays.
      if (index + 1 < paragraphs.length) {
        synthParagraph(index + 1).catch(() => {});
      }

      const audioUrl = audioUrlFromBase64(b64);
      const audio = new Audio(audioUrl);
      audio.playbackRate = speedRef.current;
      audioRef.current = audio;

      audio.onended = () => {
        URL.revokeObjectURL(audioUrl);
        if (isPlayingRef.current && playSessionRef.current === session)
          playParagraph(index + 1);
      };
      audio.onerror = () => {
        URL.revokeObjectURL(audioUrl);
        if (isPlayingRef.current && playSessionRef.current === session)
          failSpeech(index, "The audio couldn't be played.");
      };

      if (isPlayingRef.current) await audio.play();
      else URL.revokeObjectURL(audioUrl);
    } catch (err) {
      // Key missing/invalid — fall back to the free system voice for this session.
      if (String(err).includes("no_api_key")) {
        engineRef.current = freeEngineRef.current;
        if (isPlayingRef.current && playSessionRef.current === session)
          playParagraph(index);
        return;
      }
      if (isPlayingRef.current && playSessionRef.current === session)
        failSpeech(index, String(err));
    }
  }

  function pauseSpeech() {
    isPlayingRef.current = false;
    audioRef.current?.pause();
    if (engineRef.current === "web") window.speechSynthesis.pause();
    setSpeechState("paused");
  }

  function resumeSpeech() {
    setSpeechState("playing");
    isPlayingRef.current = true;
    if (engineRef.current === "web") {
      if (utterRef.current) window.speechSynthesis.resume();
      else playParagraph(currentParagraphIndex ?? 0);
    } else if (audioRef.current) {
      audioRef.current.play().catch(() => stopSpeech());
    } else {
      playParagraph(currentParagraphIndex ?? 0);
    }
  }

  // ── Controls objects ────────────────────────────────────────────────────────

  const settingsControls: ReaderSettings = {
    fontFamily,
    fontSize,
    columnWidth,
    lineHeight,
    onChangeFontFamily: (f) => {
      setFontFamily(f);
      saveSettings({ fontFamily: f });
    },
    onChangeFontSize: (s) => {
      setFontSize(s);
      saveSettings({ fontSize: s });
    },
    onChangeColumnWidth: (w) => {
      setColumnWidth(w);
      saveSettings({ columnWidth: w });
    },
    onChangeLineHeight: (lh) => {
      setLineHeight(lh);
      saveSettings({ lineHeight: lh });
    },
  };

  const speechControls: SpeechControls | undefined =
    result.state === "ok" && paragraphs.length > 0
      ? {
          state: speechState,
          speed,
          onPlay: () =>
            speechState === "paused" ? resumeSpeech() : startSpeech(),
          onPause: pauseSpeech,
          onStop: stopSpeech,
          onCycleSpeed: cycleSpeed,
        }
      : undefined;

  /** Play from the top, resume, or pause: the `p` key and media keys. */
  function togglePlayback() {
    if (!speechControls) return;
    if (speechState === "playing") pauseSpeech();
    else speechControls.onPlay();
  }

  function skipParagraph(delta: number) {
    if (speechState === "idle" || currentParagraphIndex === null) return;
    const target = Math.min(
      Math.max(currentParagraphIndex + delta, 0),
      paragraphs.length - 1,
    );
    jumpToParagraph(target);
  }

  useKeyboardShortcuts({ p: togglePlayback });

  // Media keys, AirPods and Now Playing. Every engine plays real audio except
  // the Web Speech fallback, which macOS doesn't treat as media. The handlers
  // go through a ref so they always see the current state.
  const mediaHandlersRef = useRef({ togglePlayback, skipParagraph });
  useEffect(() => {
    mediaHandlersRef.current = { togglePlayback, skipParagraph };
  });
  const mediaTitle = result.state === "ok" ? result.title : title;
  const mediaArtist = result.state === "ok" ? result.siteName : null;
  useEffect(() => {
    const session =
      typeof navigator !== "undefined" ? navigator.mediaSession : undefined;
    if (!session) return;
    if (speechState === "idle") {
      session.metadata = null;
      session.playbackState = "none";
      for (const action of [
        "play",
        "pause",
        "nexttrack",
        "previoustrack",
      ] as const) {
        session.setActionHandler(action, null);
      }
      return;
    }
    session.metadata = new MediaMetadata({
      title: mediaTitle ?? "Article",
      artist: mediaArtist ?? "Feedlight",
    });
    session.playbackState = speechState === "playing" ? "playing" : "paused";
    session.setActionHandler("play", () =>
      mediaHandlersRef.current.togglePlayback(),
    );
    session.setActionHandler("pause", () =>
      mediaHandlersRef.current.togglePlayback(),
    );
    session.setActionHandler("nexttrack", () =>
      mediaHandlersRef.current.skipParagraph(1),
    );
    session.setActionHandler("previoustrack", () =>
      mediaHandlersRef.current.skipParagraph(-1),
    );
  }, [speechState, mediaTitle, mediaArtist]);

  const keyPointsControls: KeyPointsControls | undefined =
    !isYT && result.state === "ok" && aiSettings?.enabled
      ? {
          loading: takeawaysLoading,
          hasPoints: takeaways !== null,
          onGenerate: () => void runKeyPoints("generate"),
        }
      : undefined;

  async function fetchSuggestions(
    articleText: string,
    history: ChatMessageEntry[],
  ) {
    if (!aiSettings) return;
    setSuggestionsLoading(true);
    setSuggestions([]);
    try {
      const qs = await invoke<string[]>("suggest_questions", {
        config: aiConfig(aiSettings),
        articleText,
        history: history.map((m) => ({ role: m.role, content: m.content })),
      });
      setSuggestions(qs);
    } catch {
      setSuggestions([]);
    } finally {
      setSuggestionsLoading(false);
    }
  }

  async function handleChatSend(question: string) {
    if (!aiSettings || result.state !== "ok") return;
    const articleText = articleParagraphs(result.content).join(" ");
    const newMessages: ChatMessageEntry[] = [
      ...chatMessages,
      { role: "user", content: question },
    ];
    setChatMessages(newMessages);
    setChatLoading(true);
    setChatStream(null);
    setSuggestions([]);
    const onToken = new Channel<string>();
    onToken.onmessage = (tok) => setChatStream((s) => (s ?? "") + tok);
    try {
      const historyForApi = chatMessages.map((m) => ({
        role: m.role,
        content: m.content,
      }));
      const answer = await invoke<string>("chat_article", {
        config: aiConfig(aiSettings),
        articleText,
        history: historyForApi,
        question,
        onToken,
      });
      const finalMessages: ChatMessageEntry[] = [
        ...newMessages,
        { role: "assistant", content: answer },
      ];
      setChatMessages(finalMessages);
      fetchSuggestions(articleText, finalMessages);
    } catch (err) {
      setChatMessages([
        ...newMessages,
        { role: "assistant", content: `Error: ${String(err)}` },
      ]);
    } finally {
      setChatLoading(false);
      setChatStream(null);
    }
  }

  // Wraps handleChatSend, prepending the pending selection quote (if any) as context
  function sendChat(question: string) {
    let q = question;
    if (pendingQuote) {
      q = `Regarding this passage from the article:\n"${pendingQuote}"\n\n${question}`;
      setPendingQuote(null);
    }
    handleChatSend(q);
  }

  function dismissSelection() {
    window.getSelection()?.removeAllRanges();
    setSelToolbar(null);
  }

  /** Highlights the passage, then offers an optional note under it. */
  async function createHighlight(anchor: TextAnchor) {
    if (!itemId) return;
    const id = crypto.randomUUID();
    const pos = selToolbar ? { x: selToolbar.x, y: selToolbar.y } : null;
    dismissSelection();
    try {
      await addHighlight({
        id,
        item_id: itemId,
        quote: anchor.quote,
        prefix: anchor.prefix,
        suffix: anchor.suffix,
        note: null,
      });
      queueObsidianSync(itemId);
      // Archive the extracted article on first highlight so anchors stay stable
      if (result.state === "ok") {
        setItemContent(itemId, {
          title: result.title,
          byline: result.byline,
          siteName: result.siteName,
          content: result.content,
        }).catch(() => {});
      }
      const h: Highlight = {
        id,
        item_id: itemId,
        quote: anchor.quote,
        prefix: anchor.prefix,
        suffix: anchor.suffix,
        note: null,
        created_at: new Date().toISOString(),
      };
      setHighlights((prev) => [...prev, h]);
      if (pos) {
        setNoteDraft("");
        setActiveNote({ id, x: pos.x, y: pos.y, focus: false });
      }
    } catch (err) {
      console.error("Failed to save highlight:", err);
    }
  }

  async function saveActiveNote() {
    if (!activeNote) return;
    const note = noteDraft.trim() || null;
    const current =
      highlights.find((h) => h.id === activeNote.id)?.note ?? null;
    if (note === current) {
      // Nothing changed (e.g. a new highlight whose note box was ignored).
      setActiveNote(null);
      return;
    }
    try {
      await updateHighlightNote(activeNote.id, note);
      queueObsidianSync(itemId);
      setHighlights((prev) =>
        prev.map((h) => (h.id === activeNote.id ? { ...h, note } : h)),
      );
    } catch (err) {
      console.error("Failed to save note:", err);
    }
    setActiveNote(null);
  }

  async function removeActiveHighlight() {
    if (!activeNote) return;
    try {
      await deleteHighlight(activeNote.id);
      queueObsidianSync(itemId);
      setHighlights((prev) => prev.filter((h) => h.id !== activeNote.id));
    } catch (err) {
      console.error("Failed to delete highlight:", err);
    }
    setActiveNote(null);
  }

  function scrollToHighlight(id: string) {
    articleContentRef.current
      ?.querySelector(`mark[data-highlight-id="${id}"]`)
      ?.scrollIntoView({ behavior: "smooth", block: "center" });
  }

  function copyHighlightsMarkdown() {
    const markdown = buildNoteBody({
      title: result.state === "ok" ? result.title : title,
      link: url,
      feedTitle: null,
      author: null,
      takeaways: [],
      highlights,
    });
    navigator.clipboard.writeText(markdown).catch(() => {});
  }

  function openChatPanel() {
    if (!chatOpen) {
      if (chatMessages.length === 0 && result.state === "ok") {
        fetchSuggestions(articleParagraphs(result.content).join(" "), []);
      }
      setChatOpen(true);
    }
  }

  const chatControls: ChatControls | undefined =
    !isYT && result.state === "ok" && aiSettings?.enabled
      ? {
          open: chatOpen,
          onToggle: () => {
            if (
              !chatOpen &&
              chatMessages.length === 0 &&
              result.state === "ok"
            ) {
              const articleText = articleParagraphs(result.content).join(" ");
              fetchSuggestions(articleText, []);
            }
            setChatOpen(!chatOpen);
          },
        }
      : undefined;

  /** Saves this ⌘L page to Saved, with its text; returns the new item's id. */
  async function saveExternal(): Promise<string> {
    const savedContent =
      result.state === "ok"
        ? {
            title: result.title,
            byline: result.byline,
            siteName: result.siteName,
            content: result.content,
          }
        : null;
    const id = await saveExternalArticle({
      url,
      title: result.state === "ok" ? result.title : title,
      content: savedContent,
    });
    setSavedItemId(id); // makes the tag bar available now that it's a real item
    setIsSaved(true);
    queueObsidianSync(id);
    return id;
  }

  async function handleToggleSave() {
    const next = !isSaved;
    setIsSaved(next); // optimistic
    if (itemId) {
      try {
        await upsertItemState(itemId, { is_starred: next });
        announceSaved(itemId, next);
        queueObsidianSync(itemId);
        // Keep the text, as highlighting does: saved articles read offline
        // and assistants get the full text rather than the feed's summary.
        if (next && result.state === "ok") {
          setItemContent(itemId, {
            title: result.title,
            byline: result.byline,
            siteName: result.siteName,
            content: result.content,
          }).catch(() => {});
        }
      } catch (err) {
        setIsSaved(!next); // revert on failure
        console.error("Failed to toggle saved state:", err);
      }
      return;
    }
    try {
      if (next) {
        await saveExternal();
      } else {
        await removeSavedArticleByUrl(url);
        setSavedItemId(null);
      }
    } catch (err) {
      setIsSaved(!next); // revert on failure
      console.error("Failed to toggle saved state:", err);
    }
  }

  // ⌘L reads save by becoming an item in Saved; feed articles by starring.
  // Items already in Saved (opened from there) keep Saved's own controls.
  const saveControls: SaveControls | undefined =
    isExternal || feedArticle
      ? { saved: isSaved, onToggle: handleToggleSave }
      : undefined;

  const issueControls: IssueControls | undefined =
    shareable && (itemId || result.state === "ok")
      ? {
          pick: issuePick,
          quotes: highlights.map((h) => h.quote),
          onAdd: () => {
            (pickItemId ? Promise.resolve(pickItemId) : saveExternal())
              .then((id) => addPick(id))
              .then((pick) => {
                setIssuePick(pick);
                announceIssueChanged();
              })
              .catch(console.error);
          },
          onRemove: () => {
            if (!issuePick) return;
            setIssuePick(null);
            removePick(issuePick.id)
              .then(announceIssueChanged)
              .catch(console.error);
          },
          onComment: (comment) => {
            if (!issuePick) return;
            setIssuePick({ ...issuePick, comment });
            updatePick(issuePick, { comment })
              .then(announceIssueChanged)
              .catch(console.error);
          },
          onQuote: (quote) => {
            if (!issuePick) return;
            setIssuePick({ ...issuePick, quote });
            updatePick(issuePick, { quote })
              .then(announceIssueChanged)
              .catch(console.error);
          },
        }
      : undefined;

  const paneTitle = result.state === "ok" ? result.title : title;
  // The article's font, also used by the highlights panel so a quote there
  // looks like the passage it came from.
  const readerFontClass =
    fontFamily === "sans"
      ? "font-reader-sans"
      : fontFamily === "mono"
        ? "font-reader-mono"
        : "font-reader-serif";
  const paneDomain = (() => {
    try {
      return new URL(url).hostname.replace(/^www\./, "");
    } catch {
      return "";
    }
  })();

  // Ambient accent: fixed saturation/lightness keeps text contrast safe against
  // the paper surface.
  const accentColor =
    accentHue === null ? undefined : `hsl(${accentHue} 50% 30%)`;

  return (
    <>
      {!docked && !minimized && (
        <div
          className="fixed inset-0 z-40 bg-black/25"
          onClick={onClose}
          aria-hidden="true"
        />
      )}

      {minimized && (
        <div
          className={`fixed bottom-4 right-4 z-50 flex w-80 max-w-[calc(100vw-2rem)] items-center gap-2 rounded-lg border px-3 py-2 ambient-shadow bg-reader-bg border-reader-border text-reader-text`}
          style={
            accentColor
              ? ({ "--reader-primary": accentColor } as React.CSSProperties)
              : undefined
          }
        >
          <button
            onClick={() => setMinimized(false)}
            aria-label="Expand article"
            title="Expand"
            className="flex min-w-0 flex-1 items-center gap-2 text-left"
          >
            <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded bg-reader-primary/15 text-reader-primary">
              <svg className="h-4 w-4" fill="currentColor" viewBox="0 0 24 24">
                <path d="M3 9v6h4l5 5V4L7 9H3zm13.5 3a4.5 4.5 0 00-2.5-4.03v8.05A4.5 4.5 0 0016.5 12z" />
              </svg>
            </span>
            <span className="min-w-0 flex-1">
              <span className="block truncate text-ui-label font-headline font-semibold leading-tight">
                {paneTitle ?? "Reading"}
              </span>
              <span className="block truncate text-ui-small font-label uppercase tracking-[0.14em] text-reader-text-muted">
                {paneDomain}
              </span>
            </span>
          </button>

          {speechControls && (
            <div className="flex shrink-0 items-center gap-0.5">
              <button
                onClick={speechControls.onCycleSpeed}
                aria-label="Playback speed"
                title="Playback speed"
                className="flex h-7 min-w-7 items-center justify-center rounded px-1 text-ui-small font-bold text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
              >
                {speechControls.speed}×
              </button>
              {speechControls.state === "playing" ? (
                <button
                  onClick={speechControls.onPause}
                  aria-label="Pause"
                  className="flex h-7 w-7 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
                >
                  <svg
                    className="h-3.5 w-3.5"
                    fill="currentColor"
                    viewBox="0 0 24 24"
                  >
                    <path d="M6 19h4V5H6v14zm8-14v14h4V5h-4z" />
                  </svg>
                </button>
              ) : (
                <button
                  onClick={speechControls.onPlay}
                  aria-label="Listen"
                  className="flex h-7 w-7 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
                >
                  <svg
                    className="h-3.5 w-3.5"
                    fill="currentColor"
                    viewBox="0 0 24 24"
                  >
                    <path d="M8 5v14l11-7z" />
                  </svg>
                </button>
              )}
              {speechControls.state !== "idle" && (
                <button
                  onClick={speechControls.onStop}
                  aria-label="Stop"
                  className="flex h-7 w-7 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
                >
                  <svg
                    className="h-3.5 w-3.5"
                    fill="currentColor"
                    viewBox="0 0 24 24"
                  >
                    <path d="M6 6h12v12H6z" />
                  </svg>
                </button>
              )}
            </div>
          )}

          <button
            onClick={onClose}
            aria-label="Close article"
            className="flex h-7 w-7 shrink-0 items-center justify-center rounded text-reader-text-muted transition-colors hover:bg-reader-hover hover:text-reader-text"
          >
            <svg
              className="h-4 w-4"
              fill="none"
              stroke="currentColor"
              viewBox="0 0 24 24"
            >
              <path
                strokeLinecap="round"
                strokeLinejoin="round"
                strokeWidth={2}
                d="M6 18L18 6M6 6l12 12"
              />
            </svg>
          </button>
        </div>
      )}

      <div
        className={[
          "flex flex-col bg-reader-bg text-reader-text transition-colors duration-200",
          docked
            ? "min-w-0 flex-1 border-r border-reader-border"
            : "fixed right-0 top-0 bottom-0 z-50 w-full border-l ambient-shadow sm:w-[72vw] xl:w-[64vw] border-reader-border",
          minimized ? "hidden" : "",
        ].join(" ")}
        style={
          accentColor
            ? ({ "--reader-primary": accentColor } as React.CSSProperties)
            : undefined
        }
      >
        {!isYT && result.state === "ok" && (
          <div className="h-[2px] shrink-0 bg-surface-container-highest">
            <div
              ref={progressBarRef}
              className="h-full bg-tertiary transition-[width] duration-150 ease-out"
              style={{ width: "0%" }}
            />
          </div>
        )}
        <PaneHeader
          title={paneTitle}
          url={url}
          onClose={onClose}
          onMinimize={() => setMinimized(true)}
          speech={speechControls}
          keyPoints={keyPointsControls}
          chat={chatControls}
          save={saveControls}
          issue={issueControls}
          settings={isYT ? undefined : settingsControls}
          highlights={
            itemId && !isYT
              ? {
                  count: highlights.length,
                  open: highlightsOpen,
                  onToggle: () => setHighlightsOpen((o) => !o),
                }
              : undefined
          }
        />
        {tagItemId && <TagBar itemId={tagItemId} />}
        {speechError && (
          <div
            role="alert"
            className="flex items-start gap-3 border-b border-reader-border bg-reader-hover/40 px-5 py-2.5"
          >
            <p className="min-w-0 flex-1 break-words font-label text-ui-small text-reader-text">
              Read aloud stopped: {speechError.message}
            </p>
            <button
              onClick={() => void startSpeech(speechError.index)}
              className="shrink-0 font-label text-ui-small font-semibold text-reader-primary hover:underline"
            >
              Retry
            </button>
            <button
              onClick={() => setSpeechError(null)}
              aria-label="Dismiss"
              className="shrink-0 font-label text-ui-small text-reader-text-muted hover:text-reader-text"
            >
              ✕
            </button>
          </div>
        )}
        <div
          ref={scrollRef}
          onScroll={handleScroll}
          className="flex-1 overflow-y-auto min-h-0"
        >
          {isYT ? (
            <div className="flex h-full flex-col items-center justify-center gap-5 p-8 text-center text-reader-text">
              <div className="flex h-16 w-16 items-center justify-center rounded-full bg-primary/15">
                <svg
                  className="h-7 w-7 translate-x-0.5 text-primary"
                  viewBox="0 0 24 24"
                  fill="currentColor"
                >
                  <path d="M8 5v14l11-7z" />
                </svg>
              </div>
              <div>
                <p className="text-sm font-headline font-semibold">
                  {title ?? "Video"}
                </p>
                <p className="mt-1 text-ui-small font-label uppercase tracking-[0.14em] text-reader-text-muted">
                  Plays in a separate window
                </p>
              </div>
              <button
                onClick={openVideoWindow}
                className="ghost-border bg-primary px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary transition-opacity hover:opacity-90"
              >
                Play video
              </button>
            </div>
          ) : result.state === "loading" ? (
            <LoadingSkeleton />
          ) : result.state === "error" ? (
            <div className="flex flex-col items-center justify-center gap-4 p-12 text-center text-reader-text">
              <p className="text-ui-label font-label text-reader-text-muted uppercase tracking-[0.14em]">
                {result.message}
              </p>
              <button
                onClick={() => openUrl(url)}
                className="border border-reader-border hover:bg-reader-hover px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] transition-colors"
              >
                Open in browser ↗
              </button>
            </div>
          ) : (
            <div
              className={`mx-auto px-reading-margin-mobile py-stack-lg transition-all md:px-16 ${columnWidth === "narrow" ? "max-w-md" : columnWidth === "wide" ? "max-w-5xl" : "max-w-reading"} ${readerFontClass} ${lineHeight === "compact" ? "leading-normal" : lineHeight === "roomy" ? "leading-loose" : "leading-relaxed"}`}
            >
              {/* Key points */}
              {(takeawaysLoading || takeaways || takeawaysError) && (
                <div className="mb-8 rounded border border-reader-border bg-reader-hover/40 px-4 py-3">
                  {takeawaysLoading ? (
                    <span className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-reader-text-muted animate-pulse">
                      ✦ Key points · generating…
                    </span>
                  ) : takeawaysError ? (
                    <div className="flex items-start justify-between gap-3">
                      <div className="min-w-0">
                        <p className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-reader-text-muted">
                          ✦ Couldn't generate key points
                        </p>
                        <p className="mt-1 text-ui-small font-body text-reader-text-muted break-words">
                          {takeawaysError}
                        </p>
                      </div>
                      <button
                        onClick={() => void runKeyPoints("generate")}
                        className="shrink-0 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-reader-primary hover:underline"
                      >
                        Retry
                      </button>
                    </div>
                  ) : (
                    <>
                      <button
                        onClick={() => setTakeawaysOpen((o) => !o)}
                        className="flex w-full items-center justify-between text-left"
                        aria-expanded={takeawaysOpen}
                      >
                        <span className="text-ui-small font-label font-bold uppercase tracking-[0.14em] text-reader-text-muted">
                          ✦ Key points
                        </span>
                        <svg
                          className={`h-3 w-3 text-reader-text-muted transition-transform ${takeawaysOpen ? "rotate-180" : ""}`}
                          fill="none"
                          stroke="currentColor"
                          viewBox="0 0 24 24"
                        >
                          <path
                            strokeLinecap="round"
                            strokeLinejoin="round"
                            strokeWidth={2}
                            d="M19 9l-7 7-7-7"
                          />
                        </svg>
                      </button>
                      {takeawaysOpen && (
                        <ul
                          className="mt-3 space-y-2"
                          // The reader's own font (inherited) at 90% of the
                          // article size, so A−/A+ resizes the points too.
                          style={{
                            fontSize: `${Math.max(14, Math.round(fontSize * 0.9))}px`,
                          }}
                        >
                          {takeaways!.map((t, i) => (
                            <li
                              key={i}
                              className="flex gap-2.5 leading-relaxed text-reader-text"
                            >
                              <span className="text-reader-primary shrink-0">
                                •
                              </span>
                              <span>{t}</span>
                            </li>
                          ))}
                        </ul>
                      )}
                    </>
                  )}
                </div>
              )}
              <header className="mb-stack-lg text-center">
                {(result.siteName || paneDomain) && (
                  <p className="mb-stack-sm font-label text-ui-small uppercase tracking-[0.18em] text-reader-text-muted">
                    {result.siteName || paneDomain}
                  </p>
                )}
                <h1
                  ref={titleRef}
                  className="font-headline text-headline-lg-mobile text-reader-text md:text-headline-lg"
                >
                  {result.title || paneTitle || "Untitled"}
                </h1>
                {(result.byline || readMinutes) && (
                  <p className="mt-stack-sm font-body text-lg italic text-reader-text-muted">
                    {[
                      result.byline,
                      readMinutes ? `${readMinutes} min read` : null,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </p>
                )}
              </header>
              <div
                ref={articleContentRef}
                className="article-content article-content--dropcap"
                style={{ fontSize: `${fontSize}px` }}
                dangerouslySetInnerHTML={{ __html: taggedContent }}
              />
            </div>
          )}
        </div>
        {/* Link hover preview */}
        {linkPreview && (
          <div
            className="fixed z-[60] w-72 -translate-x-1/2 overflow-hidden rounded-lg border border-reader-border bg-reader-header-bg ambient-shadow pointer-events-none text-reader-text"
            style={{
              left: linkPreview.x,
              top: Math.min(linkPreview.y + 8, window.innerHeight - 220),
            }}
          >
            {linkPreview.image && (
              <img
                src={linkPreview.image}
                alt=""
                className="h-28 w-full object-cover"
              />
            )}
            <div className="p-3">
              <p className="text-ui-small font-label uppercase tracking-[0.14em] text-reader-text-muted mb-1">
                {linkPreview.domain}
              </p>
              <p className="text-xs font-headline font-semibold leading-snug line-clamp-2">
                {linkPreview.title}
              </p>
              {linkPreview.description && (
                <p className="mt-1 text-ui-small font-body text-reader-text-muted leading-snug line-clamp-3">
                  {linkPreview.description}
                </p>
              )}
            </div>
          </div>
        )}

        {/* Floating selection toolbar */}
        {selToolbar && !isYT && result.state === "ok" && (
          <div
            className="fixed z-[60] flex -translate-x-1/2 items-center gap-0.5 rounded-lg border border-reader-border bg-reader-header-bg p-1 ambient-shadow text-reader-text"
            style={{ left: selToolbar.x, top: Math.max(selToolbar.y - 44, 8) }}
            onMouseDown={(e) => e.preventDefault()}
          >
            {chatControls && (
              <>
                <button
                  onClick={() => {
                    const passage = selToolbar.text;
                    dismissSelection();
                    setChatOpen(true);
                    handleChatSend(
                      `Explain this passage from the article:\n"${passage}"`,
                    );
                  }}
                  className="rounded px-2 py-1 text-ui-small font-label font-semibold transition-colors hover:bg-reader-hover"
                >
                  Explain
                </button>
                <button
                  onClick={() => {
                    setPendingQuote(selToolbar.text);
                    dismissSelection();
                    openChatPanel();
                  }}
                  className="rounded px-2 py-1 text-ui-small font-label font-semibold transition-colors hover:bg-reader-hover"
                >
                  Ask
                </button>
              </>
            )}
            {speechControls && selToolbar.ttsIdx !== null && (
              <button
                onClick={() => {
                  const idx = selToolbar.ttsIdx!;
                  dismissSelection();
                  jumpToParagraph(idx + 1);
                }}
                className="rounded px-2 py-1 text-ui-small font-label font-semibold transition-colors hover:bg-reader-hover"
              >
                Listen
              </button>
            )}
            {itemId && selToolbar.anchor && (
              <>
                <button
                  onClick={() => createHighlight(selToolbar.anchor!)}
                  className="rounded px-2 py-1 text-ui-small font-label font-semibold transition-colors hover:bg-reader-hover"
                >
                  Highlight
                </button>
              </>
            )}
            <button
              onClick={() => {
                navigator.clipboard.writeText(selToolbar.text).catch(() => {});
                dismissSelection();
              }}
              className="rounded px-2 py-1 text-ui-small font-label font-semibold transition-colors hover:bg-reader-hover"
            >
              Copy
            </button>
          </div>
        )}
        {activeNote && (
          <div
            key={activeNote.id}
            ref={notePopoverRef}
            className="fixed z-[60] w-72 -translate-x-1/2 rounded-lg border border-reader-border bg-reader-header-bg p-3 ambient-shadow text-reader-text"
            style={{
              left: activeNote.x,
              top: Math.min(activeNote.y + 8, window.innerHeight - 190),
            }}
          >
            <textarea
              value={noteDraft}
              onChange={(e) => setNoteDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && e.metaKey) {
                  e.preventDefault();
                  saveActiveNote();
                } else if (e.key === "Escape") {
                  e.preventDefault();
                  setActiveNote(null);
                }
              }}
              rows={3}
              autoFocus={activeNote.focus}
              placeholder="Add a note (optional)…"
              className="w-full rounded border border-reader-border bg-reader-bg px-2 py-1.5 text-xs font-body text-reader-text placeholder-reader-text-muted focus:outline-none resize-none"
            />
            <div className="mt-2 flex items-center justify-between">
              <button
                onClick={removeActiveHighlight}
                className="text-ui-small font-label text-reader-text-muted transition-colors hover:text-error"
              >
                Delete highlight
              </button>
              <div className="flex gap-2">
                <button
                  onClick={() => setActiveNote(null)}
                  className="text-ui-small font-label text-reader-text-muted transition-colors hover:text-reader-text"
                >
                  Cancel
                </button>
                <button
                  onClick={saveActiveNote}
                  className="rounded bg-reader-primary px-3 py-1 text-ui-small font-label font-bold text-white transition-opacity hover:opacity-90"
                >
                  Save
                </button>
              </div>
            </div>
          </div>
        )}
        {highlightsOpen && (
          <div className="absolute right-3 top-14 z-[55] max-h-[70vh] w-80 overflow-y-auto rounded-lg border border-reader-border bg-reader-header-bg p-3 ambient-shadow text-reader-text">
            <div className="mb-2 flex items-center justify-between gap-3">
              <h4 className="whitespace-nowrap text-ui-small font-label font-bold uppercase tracking-wider text-reader-text-muted">
                Highlights ({highlights.length})
              </h4>
              {highlights.length > 0 && (
                <div className="flex items-center gap-3">
                  <button
                    onClick={copyHighlightsMarkdown}
                    title="Copy highlights as Markdown"
                    className="whitespace-nowrap text-ui-small font-label text-reader-text-muted transition-colors hover:text-reader-text"
                  >
                    Copy
                  </button>
                  {obsidianNote && (
                    <button
                      onClick={() =>
                        openUrl(obsidianOpenUrl(obsidianNote)).catch(
                          console.error,
                        )
                      }
                      className="whitespace-nowrap text-ui-small font-label text-reader-text-muted transition-colors hover:text-reader-text"
                    >
                      Open in Obsidian
                    </button>
                  )}
                </div>
              )}
            </div>
            {highlights.length === 0 ? (
              <p className="py-4 text-center text-xs text-reader-text-muted">
                Select text in the article to highlight it.
              </p>
            ) : (
              <ul className="space-y-2">
                {highlights.map((h) => (
                  <li key={h.id}>
                    <button
                      onClick={() => scrollToHighlight(h.id)}
                      className="w-full rounded border border-reader-border p-2 text-left transition-colors hover:bg-reader-hover"
                    >
                      <p
                        className={`${readerFontClass} text-[13px] leading-[1.55]`}
                      >
                        “{previewText(h.quote, 110)}”
                      </p>
                      {h.note && (
                        <p
                          className={`${readerFontClass} mt-1.5 text-[13px] leading-[1.55] text-reader-text-muted`}
                        >
                          {previewText(h.note, 100)}
                        </p>
                      )}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
        {/* Docked, the conversation owns the right-hand column so the reading
            column keeps its full height; otherwise it stays a bottom drawer. */}
        {chatOpen &&
          chatControls &&
          aiSettings &&
          (docked ? (
            chatSlot &&
            createPortal(
              <ChatPanel
                messages={chatMessages}
                loading={chatLoading}
                streaming={chatStream}
                suggestions={suggestions}
                suggestionsLoading={suggestionsLoading}
                quote={pendingQuote}
                onClearQuote={() => setPendingQuote(null)}
                onSend={sendChat}
                onClose={() => setChatOpen(false)}
                model={aiConfig(aiSettings).model}
                filled
              />,
              chatSlot,
            )
          ) : (
            <ChatPanel
              messages={chatMessages}
              loading={chatLoading}
              streaming={chatStream}
              suggestions={suggestions}
              suggestionsLoading={suggestionsLoading}
              quote={pendingQuote}
              onClearQuote={() => setPendingQuote(null)}
              onSend={sendChat}
              onClose={() => setChatOpen(false)}
              model={aiConfig(aiSettings).model}
            />
          ))}
      </div>
    </>
  );
}
