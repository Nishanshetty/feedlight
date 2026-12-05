import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import ReactMarkdown from "react-markdown";
import type { Components } from "react-markdown";
import {
  addPick,
  getHighlightsForItem,
  getIssuePicks,
  getLastPublishedAt,
  getNewsletterSuggestions,
  getOrCreateDraft,
  listPublishedIssues,
  movePick,
  publishIssue,
  removePick,
  updateIssue,
  updatePick,
} from "../lib/db";
import { getAiSettings, aiConfig, type AiSettings } from "../lib/settings";
import {
  announceIssueChanged,
  onIssueChange,
  onSavedChange,
} from "../lib/app-events";
import {
  buildIssueMarkdown,
  orderPicks,
  suggestionsSince,
  type Issue,
  type IssuePick,
  type Suggestion,
} from "../lib/newsletter";

type Loaded = {
  issue: Issue;
  picks: IssuePick[];
  suggestions: Suggestion[];
  since: string;
  published: Issue[];
};

/**
 * The weekly newsletter. Articles are added while reading ("Add to issue" in
 * the reader, or from the suggestions here) into one persistent draft; this
 * view orders them, adds an intro, previews, copies and publishes the issue.
 */
export default function NewsletterView() {
  const [data, setData] = useState<Loaded | null>(null);
  const [error, setError] = useState("");
  const [title, setTitle] = useState("");
  const [intro, setIntro] = useState("");
  const [footer, setFooter] = useState(true);
  const [ai, setAi] = useState<AiSettings | null>(null);
  const [drafting, setDrafting] = useState(false);
  const [draftError, setDraftError] = useState("");
  const [confirmPublish, setConfirmPublish] = useState(false);
  const [pastIssue, setPastIssue] = useState<{
    issue: Issue;
    picks: IssuePick[];
  } | null>(null);

  // The issue whose title and intro are in the fields, so a reload only
  // resets them when a new issue starts (after publishing).
  const issueIdRef = useRef<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [issue, lastPublished, published] = await Promise.all([
        getOrCreateDraft(),
        getLastPublishedAt(),
        listPublishedIssues(),
      ]);
      const since = suggestionsSince(lastPublished, new Date());
      const [picks, suggestions] = await Promise.all([
        getIssuePicks(issue.id),
        getNewsletterSuggestions(since),
      ]);
      if (issueIdRef.current !== issue.id) {
        issueIdRef.current = issue.id;
        setTitle(issue.title);
        setIntro(issue.intro);
      }
      setData({ issue, picks, suggestions, since, published });
      setError("");
    } catch (err) {
      setError(String(err));
    }
  }, []);

  useEffect(() => {
    void load();
    getAiSettings().then(setAi).catch(console.error);
    const stopIssue = onIssueChange(() => void load());
    const stopSaved = onSavedChange(() => void load());
    return () => {
      stopIssue();
      stopSaved();
    };
  }, [load]);

  const markdown = useMemo(
    () =>
      data ? buildIssueMarkdown({ title, intro }, data.picks, { footer }) : "",
    [data, title, intro, footer],
  );

  if (error) {
    return (
      <p className="p-6 py-24 text-center text-sm font-label text-error">
        {error}
      </p>
    );
  }
  if (!data) {
    return (
      <p className="p-6 py-24 text-center text-ui-small font-label uppercase tracking-[0.14em] text-outline animate-pulse">
        Loading your issue…
      </p>
    );
  }
  if (pastIssue) {
    return (
      <PastIssue
        issue={pastIssue.issue}
        picks={pastIssue.picks}
        onBack={() => setPastIssue(null)}
      />
    );
  }

  const { issue, picks, suggestions, since, published } = data;
  const { featured, rest } = orderPicks(picks);
  const ordered = featured ? [featured, ...rest] : rest;

  function change(p: Promise<unknown>) {
    p.then(() => announceIssueChanged()).catch((err) => setError(String(err)));
  }

  async function draftIntro() {
    if (!ai) return;
    setDrafting(true);
    setDraftError("");
    try {
      const text = await invoke<string>("newsletter_intro", {
        config: aiConfig(ai),
        articles: ordered.map((p) => ({
          title: p.title ?? "Untitled",
          source: p.source ?? "",
          comment: p.comment,
          quote: p.quote,
        })),
      });
      setIntro(text);
      await updateIssue(issue.id, { intro: text });
    } catch (err) {
      setDraftError(String(err));
    } finally {
      setDrafting(false);
    }
  }

  async function publish() {
    await updateIssue(issue.id, { title, intro });
    await publishIssue(issue.id);
    setConfirmPublish(false);
    announceIssueChanged();
  }

  const pad =
    "px-reading-margin-mobile @3xl:px-16 @6xl:px-reading-margin-desktop";
  const sinceLabel = new Date(since).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });

  return (
    <div className="pb-stack-lg text-on-surface">
      <header className={`${pad} pb-4 pt-unit @3xl:pb-stack-md`}>
        <h1 className="font-headline text-headline-md text-primary @2xl:text-headline-lg-mobile @3xl:text-headline-lg">
          Newsletter
        </h1>
        <p className="mt-2 font-label text-ui-label text-on-surface-variant">
          Issue #{issue.number} · Draft · {picks.length} pick
          {picks.length !== 1 ? "s" : ""} · since {sinceLabel}
        </p>
      </header>

      <div className={`${pad} flex flex-col gap-stack-md`}>
        <section className="space-y-3">
          <Label>Title</Label>
          <input
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onBlur={() => change(updateIssue(issue.id, { title }))}
            aria-label="Issue title"
            className={fieldClass}
          />
          <div className="flex items-end justify-between gap-3">
            <Label>Intro (optional)</Label>
            {ai?.enabled && (
              <button
                onClick={draftIntro}
                disabled={drafting || picks.length === 0}
                className={textButton}
              >
                {drafting ? "Drafting…" : "✦ Draft from my picks"}
              </button>
            )}
          </div>
          <textarea
            value={intro}
            onChange={(e) => setIntro(e.target.value)}
            onBlur={() => change(updateIssue(issue.id, { intro }))}
            rows={3}
            aria-label="Issue intro"
            placeholder="A few words about your week…"
            className={fieldClass}
          />
          {draftError && (
            <p className="font-label text-ui-small text-error">{draftError}</p>
          )}
        </section>

        <section className="space-y-2">
          <Label>Picks</Label>
          {picks.length === 0 ? (
            <p className="font-label text-ui-label text-on-surface-variant">
              Nothing picked yet. While reading, use{" "}
              <strong>Add to this week&rsquo;s issue</strong> in the
              reader&rsquo;s header, or add a suggestion below.
            </p>
          ) : (
            <ul className="flex flex-col">
              {ordered.map((pick, i) => (
                <PickRow
                  key={pick.id}
                  pick={pick}
                  first={i === 0}
                  last={i === ordered.length - 1}
                  onFeature={() =>
                    change(updatePick(pick, { featured: !pick.featured }))
                  }
                  onMove={(dir) => change(movePick(ordered, pick.id, dir))}
                  onComment={(comment) => change(updatePick(pick, { comment }))}
                  onQuote={(quote) => change(updatePick(pick, { quote }))}
                  onRemove={() => change(removePick(pick.id))}
                />
              ))}
            </ul>
          )}
        </section>

        {suggestions.length > 0 && (
          <section className="space-y-2">
            <Label>Suggestions</Label>
            <p className="font-label text-ui-small text-outline">
              Saved or highlighted since the last issue.
            </p>
            <ul className="flex flex-col">
              {suggestions.map((s) => (
                <li
                  key={s.item_id}
                  className="group flex items-center gap-3 border-l-2 border-transparent px-4 py-3 transition-colors hover:bg-surface-container-low"
                >
                  <span className="min-w-0 flex-1">
                    <span className="block line-clamp-2 font-headline text-base leading-snug text-on-surface">
                      {s.title ?? "Untitled"}
                    </span>
                    <Meta
                      parts={[
                        s.feed_title,
                        s.saved_at ? "Saved" : null,
                        s.highlight_count > 0
                          ? `${s.highlight_count} highlight${s.highlight_count !== 1 ? "s" : ""}`
                          : null,
                      ]}
                    />
                  </span>
                  <button
                    onClick={() => change(addPick(s.item_id))}
                    className={outlineButton}
                  >
                    Add
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )}

        <section className="space-y-3">
          <div className="flex flex-wrap items-end justify-between gap-3">
            <Label>Preview</Label>
            <Checkbox
              label="“Made with Feedlight” footer"
              checked={footer}
              onChange={setFooter}
            />
          </div>
          {markdown === "" ? (
            <p className="font-label text-ui-label text-on-surface-variant">
              Add at least one article to see the issue.
            </p>
          ) : (
            <>
              <Preview markdown={markdown} />
              <div className="flex flex-wrap items-center justify-between gap-3">
                <CopyButtons markdown={markdown} />
                {confirmPublish ? (
                  <span className="flex flex-wrap items-center gap-2 font-label text-ui-small text-on-surface">
                    Mark Issue #{issue.number} as published and start the next?
                    <button
                      onClick={() =>
                        publish().catch((err) => setError(String(err)))
                      }
                      className={primaryButton}
                    >
                      Publish
                    </button>
                    <button
                      onClick={() => setConfirmPublish(false)}
                      className={textButton}
                    >
                      Cancel
                    </button>
                  </span>
                ) : (
                  <button
                    onClick={() => setConfirmPublish(true)}
                    className={outlineButton}
                  >
                    Mark as Published
                  </button>
                )}
              </div>
            </>
          )}
        </section>

        {published.length > 0 && (
          <section className="space-y-2">
            <Label>Past issues</Label>
            <ul className="flex flex-col">
              {published.map((p) => (
                <li key={p.id}>
                  <button
                    onClick={() =>
                      getIssuePicks(p.id)
                        .then((picks) => setPastIssue({ issue: p, picks }))
                        .catch((err) => setError(String(err)))
                    }
                    className="group flex w-full items-center gap-3 border-l-2 border-transparent px-4 py-3 text-left transition-colors hover:bg-surface-container-low"
                  >
                    <span className="min-w-0 flex-1 truncate font-headline text-base text-on-surface transition-colors group-hover:text-primary">
                      {p.title || `Issue #${p.number}`}
                    </span>
                    <span className="shrink-0 font-label text-ui-small text-outline">
                      {p.published_at
                        ? new Date(p.published_at).toLocaleDateString()
                        : ""}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
    </div>
  );
}

// ─── Shared styles (as used elsewhere in the app) ─────────────────────────────

/** Settings-style text field. */
const fieldClass =
  "w-full ghost-border bg-surface-container-low px-3 py-2 font-label text-ui-label text-on-surface placeholder-outline focus:outline-none focus:ring-1 focus:ring-primary";
/** Filled button (Settings "Allow", Updates). */
const primaryButton =
  "shrink-0 bg-primary px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary transition-opacity hover:opacity-90 disabled:opacity-40";
/** Tinted button (Settings "Check Now", "Choose Folder…"). */
const secondaryButton =
  "shrink-0 bg-primary-container px-4 py-2 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-primary-container transition-opacity hover:opacity-90 disabled:opacity-40";
/** Outline button (Discover's "Add"). */
const outlineButton =
  "shrink-0 border border-outline-variant/60 px-3 py-1.5 text-ui-small font-label font-bold uppercase tracking-[0.14em] text-on-surface-variant transition-colors hover:border-primary hover:text-primary disabled:opacity-40";
/** Quiet text button (Settings "Sync existing articles now"). */
const textButton =
  "shrink-0 px-2 py-2 text-ui-small font-label text-on-surface-variant transition-colors hover:text-on-surface disabled:opacity-40";

function PickRow({
  pick,
  first,
  last,
  onFeature,
  onMove,
  onComment,
  onQuote,
  onRemove,
}: {
  pick: IssuePick;
  first: boolean;
  last: boolean;
  onFeature: () => void;
  onMove: (direction: -1 | 1) => void;
  onComment: (comment: string) => void;
  onQuote: (quote: string | null) => void;
  onRemove: () => void;
}) {
  // What's being typed; null shows the saved comment, which can also change
  // from the reader.
  const [typing, setTyping] = useState<string | null>(null);
  const [quotes, setQuotes] = useState<string[]>([]);

  useEffect(() => {
    if (!pick.item_id) return;
    let stale = false;
    getHighlightsForItem(pick.item_id)
      .then((hs) => {
        if (!stale) setQuotes(hs.map((h) => h.quote));
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [pick.item_id]);

  // The chosen quote stays selectable even if its highlight was deleted.
  const quoteOptions =
    pick.quote && !quotes.includes(pick.quote)
      ? [pick.quote, ...quotes]
      : quotes;

  return (
    <li
      className={[
        "group space-y-2 border-l-2 px-4 py-3 transition-colors",
        pick.featured
          ? "border-primary bg-secondary-container/40"
          : "border-transparent hover:bg-surface-container-low",
      ].join(" ")}
    >
      <div className="flex items-start gap-3">
        <span className="min-w-0 flex-1">
          <span className="block line-clamp-2 font-headline text-base leading-snug text-on-surface">
            {pick.title ?? "Untitled"}
          </span>
          <Meta
            parts={[
              pick.source,
              pick.featured ? "Featured" : null,
              pick.item_id ? null : "no longer in Feedlight",
            ]}
          />
        </span>
        <div className="flex shrink-0 items-center gap-1">
          <IconButton
            label={pick.featured ? "Unfeature" : "Feature this pick"}
            path={STAR}
            filled={pick.featured}
            onClick={onFeature}
            alwaysVisible={pick.featured}
          />
          <IconButton
            label="Move up"
            path={UP}
            disabled={first}
            onClick={() => onMove(-1)}
          />
          <IconButton
            label="Move down"
            path={DOWN}
            disabled={last}
            onClick={() => onMove(1)}
          />
          <IconButton
            label="Remove from issue"
            path={CLOSE}
            onClick={onRemove}
          />
        </div>
      </div>
      <textarea
        value={typing ?? pick.comment}
        onChange={(e) => setTyping(e.target.value)}
        onBlur={() => {
          if (typing !== null && typing !== pick.comment) onComment(typing);
          setTyping(null);
        }}
        rows={2}
        aria-label={`Why ${pick.title ?? "this article"} is worth reading`}
        placeholder="Why it's worth reading (one line for your readers)"
        className={`${fieldClass} resize-none leading-relaxed`}
      />
      {quoteOptions.length > 0 && (
        <select
          value={pick.quote ?? ""}
          onChange={(e) => onQuote(e.target.value || null)}
          aria-label="Quote"
          className="w-full ghost-border bg-surface-container-low px-2 py-1.5 font-label text-ui-small text-on-surface"
        >
          <option value="">No quote</option>
          {quoteOptions.map((q) => (
            <option key={q} value={q}>
              {q.length > 90 ? `${q.slice(0, 90)}…` : q}
            </option>
          ))}
        </select>
      )}
    </li>
  );
}

/** "Source · detail" under a title, as in the article list. */
function Meta({ parts }: { parts: Array<string | null | undefined> }) {
  const [source, ...rest] = parts;
  const details = rest.filter(Boolean);
  return (
    <span className="mt-1 block truncate font-label text-ui-small text-outline">
      {source && (
        <span className="font-semibold text-on-surface-variant">{source}</span>
      )}
      {details.length > 0 && `${source ? " · " : ""}${details.join(" · ")}`}
    </span>
  );
}

// Outline icons in the app's style (24px grid, 1.75 stroke).
const STAR =
  "M11.049 2.927c.3-.921 1.603-.921 1.902 0l1.519 4.674a1 1 0 00.95.69h4.915c.969 0 1.371 1.24.588 1.81l-3.976 2.888a1 1 0 00-.363 1.118l1.518 4.674c.3.922-.755 1.688-1.538 1.118l-3.976-2.888a1 1 0 00-1.176 0l-3.976 2.888c-.783.57-1.838-.197-1.538-1.118l1.518-4.674a1 1 0 00-.363-1.118l-3.976-2.888c-.784-.57-.38-1.81.588-1.81h4.914a1 1 0 00.951-.69l1.519-4.674z";
const UP = "M5 15l7-7 7 7";
const DOWN = "M19 9l-7 7-7-7";
const CLOSE = "M6 18L18 6M6 6l12 12";

/** A small icon action that shows on hover, like the list's bookmark. */
function IconButton({
  label,
  path,
  onClick,
  disabled,
  filled,
  alwaysVisible,
}: {
  label: string;
  path: string;
  onClick: () => void;
  disabled?: boolean;
  filled?: boolean;
  alwaysVisible?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      disabled={disabled}
      aria-label={label}
      title={label}
      className={[
        "rounded p-1 transition-colors disabled:pointer-events-none disabled:opacity-30",
        filled ? "text-primary" : "text-outline hover:text-primary",
        alwaysVisible
          ? ""
          : "opacity-0 group-hover:opacity-100 focus:opacity-100",
      ].join(" ")}
    >
      <svg
        className="h-3.5 w-3.5"
        viewBox="0 0 24 24"
        fill={filled ? "currentColor" : "none"}
        stroke="currentColor"
      >
        <path
          strokeLinecap="round"
          strokeLinejoin="round"
          strokeWidth={1.75}
          d={path}
        />
      </svg>
    </button>
  );
}

function Checkbox({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="flex cursor-pointer items-center gap-2 font-label text-ui-small text-on-surface-variant">
      <input
        type="checkbox"
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
        className="accent-primary"
      />
      {label}
    </label>
  );
}

function PastIssue({
  issue,
  picks,
  onBack,
}: {
  issue: Issue;
  picks: IssuePick[];
  onBack: () => void;
}) {
  const [footer, setFooter] = useState(true);
  const markdown = buildIssueMarkdown(issue, picks, { footer });
  const pad =
    "px-reading-margin-mobile @3xl:px-16 @6xl:px-reading-margin-desktop";
  return (
    <div className="pb-stack-lg text-on-surface">
      <header className={`${pad} pb-4 pt-unit @3xl:pb-stack-md`}>
        <button onClick={onBack} className={`${textButton} -ml-2 mb-2`}>
          ← Back to the current issue
        </button>
        <h1 className="font-headline text-headline-md text-primary @2xl:text-headline-lg-mobile @3xl:text-headline-lg">
          Issue #{issue.number}
        </h1>
        <p className="mt-2 font-label text-ui-label text-on-surface-variant">
          Published{" "}
          {issue.published_at
            ? new Date(issue.published_at).toLocaleDateString()
            : ""}{" "}
          · {picks.length} pick{picks.length !== 1 ? "s" : ""}
        </p>
      </header>
      <div className={`${pad} space-y-3`}>
        {markdown ? (
          <>
            <Preview markdown={markdown} />
            <div className="flex flex-wrap items-center gap-4">
              <CopyButtons markdown={markdown} />
              <Checkbox label="Footer" checked={footer} onChange={setFooter} />
            </div>
          </>
        ) : (
          <p className="font-label text-ui-label text-on-surface-variant">
            This issue has no articles.
          </p>
        )}
      </div>
    </div>
  );
}

/**
 * The issue as it reads: the reader's article typography (.article-content,
 * reader font and colours), like any article in Feedlight.
 */
function Preview({ markdown }: { markdown: string }) {
  return (
    <article className="select-text border border-outline-variant bg-reader-bg px-reading-margin-mobile py-stack-md text-reader-text @3xl:px-12">
      <div className="article-content font-reader-serif text-body-main leading-relaxed max-w-reading">
        <ReactMarkdown components={previewLinks}>{markdown}</ReactMarkdown>
      </div>
    </article>
  );
}

/**
 * Copy rich text (HTML, for Substack, Ghost, Gmail and other editors that keep
 * formatting) or Markdown (Buttondown, GitHub, Obsidian).
 */
function CopyButtons({ markdown }: { markdown: string }) {
  const [copied, setCopied] = useState<"rich" | "md" | null>(null);

  function done(kind: "rich" | "md") {
    setCopied(kind);
    setTimeout(() => setCopied(null), 1500);
  }

  function copyMarkdown() {
    navigator.clipboard
      .writeText(markdown)
      .then(() => done("md"))
      .catch(console.error);
  }

  function copyRich() {
    const html = renderToStaticMarkup(
      <ReactMarkdown>{markdown}</ReactMarkdown>,
    );
    if (typeof ClipboardItem === "undefined") return copyMarkdown();
    navigator.clipboard
      .write([
        new ClipboardItem({
          "text/html": new Blob([html], { type: "text/html" }),
          "text/plain": new Blob([markdown], { type: "text/plain" }),
        }),
      ])
      .then(() => done("rich"))
      .catch((err) => {
        console.error("Rich copy failed, copying Markdown instead:", err);
        copyMarkdown();
      });
  }

  return (
    <span className="flex flex-wrap gap-2">
      <button onClick={copyRich} className={primaryButton}>
        {copied === "rich" ? "Copied ✓" : "Copy Rich Text"}
      </button>
      <button onClick={copyMarkdown} className={secondaryButton}>
        {copied === "md" ? "Copied ✓" : "Copy Markdown"}
      </button>
    </span>
  );
}

function Label({ children }: { children: ReactNode }) {
  return (
    <p className="font-label text-ui-small font-bold uppercase tracking-[0.14em] text-outline">
      {children}
    </p>
  );
}

/** Links in the preview open in the browser rather than the app. */
const previewLinks: Components = {
  a: ({ href, children }) => (
    <a
      href={href}
      onClick={(e) => {
        e.preventDefault();
        if (href) openUrl(href).catch(console.error);
      }}
    >
      {children}
    </a>
  ),
};
