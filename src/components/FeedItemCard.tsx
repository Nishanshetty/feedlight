import { displayAuthor, isYouTubeWatch, progressLabel } from "../lib/feed-card";
import type { TimelineItem } from "../types/database";

function stripHtml(html: string): string {
  return html
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function extractFirstImage(html: string): string | null {
  const src = html.match(/<img[^>]+src=["']([^"']+)["']/i)?.[1] ?? null;
  return src && /^https?:\/\//i.test(src) ? src : null;
}

function formatRelative(iso: string | null): string {
  if (!iso) return "";
  const diff = Date.now() - new Date(iso).getTime();
  const mins = Math.floor(diff / 60_000);
  if (mins < 60) return `${mins}m ago`;
  const hrs = Math.floor(diff / 3_600_000);
  if (hrs < 24) return `${hrs}h ago`;
  const days = Math.floor(diff / 86_400_000);
  if (days < 7) return `${days}d ago`;
  return new Date(iso).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });
}

type Props = {
  item: TimelineItem;
  isRead: boolean;
  isStarred: boolean;
  isSelected: boolean;
  layout: "card" | "row" | "compact";
  hero?: boolean;
  onActivate: () => void;
  onOpen: () => void;
  onToggleStar: (e: React.MouseEvent) => void;
  elRef: (el: HTMLLIElement | null) => void;
};

/**
 * Reading progress for an article that was started but not finished: a faint
 * full-width track with the read part filled, so it reads as a progress bar.
 */
function ProgressLine({ progress }: { progress: number }) {
  if (!progressLabel(progress)) return null;
  return (
    <div className="pointer-events-none absolute inset-x-0 bottom-0 h-0.5 bg-outline-variant/40">
      <div
        className="h-full bg-tertiary"
        style={{ width: `${progress * 100}%` }}
      />
    </div>
  );
}

function StarButton({
  isStarred,
  onToggleStar,
}: {
  isStarred: boolean;
  onToggleStar: (e: React.MouseEvent) => void;
}) {
  return (
    <button
      onClick={onToggleStar}
      aria-label={isStarred ? "Remove from Saved" : "Save"}
      className={[
        "rounded p-0.5 transition-colors",
        isStarred
          ? "text-tertiary"
          : "text-outline opacity-0 group-hover:opacity-100 hover:text-tertiary",
      ].join(" ")}
    >
      <svg
        className="h-3.5 w-3.5"
        viewBox="0 0 24 24"
        fill={isStarred ? "currentColor" : "none"}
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
  );
}

function OpenButton({
  isVideo,
  onOpen,
}: {
  isVideo: boolean;
  onOpen: () => void;
}) {
  return (
    <button
      onClick={(e) => {
        e.stopPropagation();
        onOpen();
      }}
      aria-label={isVideo ? "Open video" : "Open article"}
      className="rounded p-0.5 text-outline transition-colors opacity-0 group-hover:opacity-100 hover:text-primary"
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
  );
}

function TagChips({ tags, max = 3 }: { tags: string[]; max?: number }) {
  if (!tags || tags.length === 0) return null;
  const shown = tags.slice(0, max);
  return (
    <div className="flex flex-wrap items-center gap-1 min-w-0">
      {shown.map((t) => (
        <span
          key={t}
          className="truncate rounded-sm bg-surface-container px-1.5 py-0.5 font-label text-ui-small text-on-surface-variant"
        >
          #{t}
        </span>
      ))}
      {tags.length > shown.length && (
        <span className="font-label text-ui-small text-outline">
          +{tags.length - shown.length}
        </span>
      )}
    </div>
  );
}

/** "4d ago · 40% read" */
function TimeAndProgress({ item }: { item: TimelineItem }) {
  const progress = progressLabel(item.read_progress);
  return (
    <span className="shrink-0 font-label text-ui-small text-outline">
      {formatRelative(item.published_at)}
      {progress && <span className="text-tertiary"> · {progress}</span>}
    </span>
  );
}

export default function FeedItemCard({
  item,
  isRead,
  isStarred,
  isSelected,
  layout,
  hero,
  onActivate,
  onOpen,
  onToggleStar,
  elRef,
}: Props) {
  const stripped = item.content ? stripHtml(item.content) : null;
  const imageUrl =
    item.thumbnail_url ??
    (item.content ? extractFirstImage(item.content) : null);
  const isVideo = !!item.link && isYouTubeWatch(item.link);
  const isHero = !!hero && layout === "card" && !item.thumbnail_url;
  const preview = stripped ? stripped.slice(0, isHero ? 320 : 200) : null;
  const author = displayAuthor(item.author, item.feed_title);
  const dimmed = isRead && !isSelected;

  // Reading list: the column is ~340px, where the row layout's feed badge,
  // tags, timestamp and actions all collide. Titles only — everything else is
  // one click away in the article itself.
  if (layout === "compact") {
    return (
      <li
        ref={elRef}
        onClick={onActivate}
        className={[
          "group relative cursor-pointer select-none border-l-2 px-4 py-3 transition-colors",
          isSelected
            ? "border-primary bg-secondary-container"
            : "border-transparent hover:bg-surface-container-low",
          dimmed ? "opacity-70" : "",
        ].join(" ")}
      >
        <span className="line-clamp-3 font-headline text-base leading-snug text-on-surface transition-colors group-hover:text-primary">
          {item.title ?? "Untitled"}
        </span>
        <ProgressLine progress={item.read_progress} />
      </li>
    );
  }

  if (layout === "row") {
    return (
      <li
        ref={elRef}
        onClick={onActivate}
        className={[
          "group relative flex items-center gap-3 px-4 py-2 border-l-2 cursor-pointer select-none transition-colors",
          isSelected
            ? "border-primary bg-secondary-container"
            : "border-transparent hover:bg-surface-container-low",
          dimmed ? "opacity-70" : "",
        ].join(" ")}
      >
        <span
          className={`h-1.5 w-1.5 shrink-0 rounded-full ${isRead ? "bg-outline-variant/60" : "bg-primary"}`}
        />
        {item.feed_title && (
          <span className="hidden @2xl:inline-block shrink-0 max-w-[10rem] truncate font-label text-ui-small font-semibold text-on-surface-variant">
            {item.feed_title}
          </span>
        )}
        <span className="min-w-0 flex-1 truncate font-headline text-base text-on-surface transition-colors group-hover:text-primary">
          {item.title ?? "Untitled"}
        </span>
        {item.tags.length > 0 && (
          <div className="hidden @4xl:flex shrink-0 max-w-[12rem]">
            <TagChips tags={item.tags} max={2} />
          </div>
        )}
        <TimeAndProgress item={item} />
        <div className="flex items-center gap-1 shrink-0">
          <StarButton isStarred={isStarred} onToggleStar={onToggleStar} />
          <OpenButton isVideo={isVideo} onOpen={onOpen} />
        </div>
        <ProgressLine progress={item.read_progress} />
      </li>
    );
  }

  // Grid card. Every card has the same order, with or without an image:
  // image, feed · time, title, excerpt, tags, then author and actions.
  return (
    <li
      ref={elRef}
      className={[
        "group relative flex flex-col rounded transition-colors duration-200",
        isHero ? "col-span-full" : "",
        isSelected
          ? "bg-secondary-container"
          : "hover:bg-surface-container-low",
      ].join(" ")}
    >
      <div
        onClick={onActivate}
        className={`flex flex-col flex-1 cursor-pointer select-none transition-opacity ${dimmed ? "opacity-70" : ""}`}
      >
        {imageUrl && (
          <div
            className={`relative overflow-hidden rounded-lg bg-surface-container-low ${isHero ? "h-60" : "h-36"}`}
          >
            <img
              src={imageUrl}
              alt=""
              loading="lazy"
              onError={(e) => {
                (e.currentTarget.parentElement as HTMLElement).style.display =
                  "none";
              }}
              className="h-full w-full object-cover"
            />
            {isVideo && (
              <div className="absolute inset-0 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity duration-150">
                <div className="flex h-10 w-10 items-center justify-center bg-primary/90">
                  <svg
                    className="h-4 w-4 translate-x-0.5 text-on-primary"
                    viewBox="0 0 24 24"
                    fill="currentColor"
                  >
                    <path d="M8 5v14l11-7z" />
                  </svg>
                </div>
              </div>
            )}
          </div>
        )}
        <div className="flex flex-col flex-1 p-5">
          <div className="flex justify-between items-center gap-2 mb-3">
            <div className="flex items-center gap-2 min-w-0">
              {!isRead && (
                <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-primary" />
              )}
              {item.feed_title && (
                <span className="truncate font-label text-ui-small font-semibold text-on-surface-variant">
                  {item.feed_title}
                </span>
              )}
            </div>
            <TimeAndProgress item={item} />
          </div>
          <h3
            className={`font-headline font-semibold leading-snug mb-2 text-on-surface transition-colors group-hover:text-primary ${isHero ? "text-headline-md" : "text-base"}`}
          >
            {item.title ?? "Untitled"}
          </h3>
          {preview && (
            <p
              className={`mb-4 font-label leading-relaxed text-on-surface-variant ${isHero ? "text-base line-clamp-3 max-w-prose" : imageUrl ? "text-sm line-clamp-2" : "text-sm line-clamp-3"}`}
            >
              {preview}
            </p>
          )}
          {item.tags.length > 0 && (
            <div className="mb-3">
              <TagChips tags={item.tags} />
            </div>
          )}
          <div className="mt-auto flex items-center justify-between gap-2 border-t border-outline-variant/60 pt-3">
            <span className="truncate font-label text-ui-small text-outline">
              {author ?? ""}
            </span>
            <div className="flex items-center gap-2 shrink-0">
              <StarButton isStarred={isStarred} onToggleStar={onToggleStar} />
              <OpenButton isVideo={isVideo} onOpen={onOpen} />
            </div>
          </div>
        </div>
      </div>
      <ProgressLine progress={item.read_progress} />
    </li>
  );
}
