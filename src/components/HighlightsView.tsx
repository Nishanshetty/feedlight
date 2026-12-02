import { useEffect, useMemo, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { getAllHighlights, deleteHighlight } from "../lib/db";
import { buildNoteBody, obsidianOpenUrl } from "../lib/obsidian-note";
import {
  findObsidianNote,
  onObsidianNoteWritten,
  queueObsidianSync,
} from "../lib/obsidian-sync";
import type { HighlightWithArticle } from "../types/database";
import { useReader } from "../lib/reader-context";

type ArticleGroup = {
  itemId: string;
  title: string | null;
  link: string | null;
  feedTitle: string | null;
  highlights: HighlightWithArticle[];
};

function groupMarkdown(group: ArticleGroup): string {
  return buildNoteBody({
    title: group.title,
    link: group.link,
    feedTitle: group.feedTitle,
    author: null,
    takeaways: [],
    highlights: group.highlights,
  });
}

export default function HighlightsView() {
  const [all, setAll] = useState<HighlightWithArticle[]>([]);
  const [loaded, setLoaded] = useState(false);
  // itemId → path of that article's Obsidian note, for "Open in Obsidian".
  const [notePaths, setNotePaths] = useState<Record<string, string>>({});
  const reader = useReader();

  useEffect(() => {
    getAllHighlights()
      .then(setAll)
      .catch(console.error)
      .finally(() => setLoaded(true));
    return onObsidianNoteWritten((itemId, path) =>
      setNotePaths((prev) =>
        prev[itemId] === path ? prev : { ...prev, [itemId]: path },
      ),
    );
  }, []);

  const groups = useMemo<ArticleGroup[]>(() => {
    const map = new Map<string, ArticleGroup>();
    for (const h of all) {
      let g = map.get(h.item_id);
      if (!g) {
        g = {
          itemId: h.item_id,
          title: h.article_title,
          link: h.article_link,
          feedTitle: h.feed_title,
          highlights: [],
        };
        map.set(h.item_id, g);
      }
      g.highlights.push(h);
    }
    return Array.from(map.values());
  }, [all]);

  const groupIds = groups.map((g) => g.itemId).join(",");
  useEffect(() => {
    let stale = false;
    for (const id of groupIds ? groupIds.split(",") : []) {
      findObsidianNote(id)
        .then((path) => {
          if (!stale && path)
            setNotePaths((prev) =>
              prev[id] === path ? prev : { ...prev, [id]: path },
            );
        })
        .catch(() => {});
    }
    return () => {
      stale = true;
    };
  }, [groupIds]);

  async function handleDelete(id: string) {
    const itemId = all.find((h) => h.id === id)?.item_id;
    try {
      await deleteHighlight(id);
      setAll((prev) => prev.filter((h) => h.id !== id));
      queueObsidianSync(itemId);
    } catch (err) {
      console.error("Failed to delete highlight:", err);
    }
  }

  return (
    <div className="px-reading-margin-mobile @3xl:px-16 @6xl:px-reading-margin-desktop py-unit">
      <header className="pb-stack-md">
        <h1 className="font-headline text-headline-md text-primary @2xl:text-headline-lg-mobile @3xl:text-headline-lg">
          Highlights
        </h1>
        <p className="mt-2 font-label text-ui-label text-on-surface-variant">
          {all.length > 0
            ? `${all.length} across ${groups.length} article${groups.length !== 1 ? "s" : ""}`
            : "Nothing marked yet"}
        </p>
      </header>

      {loaded && all.length === 0 && (
        <div className="py-20 text-center">
          <p className="text-ui-label font-label text-outline uppercase tracking-[0.14em]">
            No highlights yet. Select text while reading an article to create
            one.
          </p>
        </div>
      )}

      <div className="mx-auto max-w-3xl space-y-6">
        {groups.map((group) => (
          <section
            key={group.itemId}
            className="border border-outline-variant bg-surface-container-lowest"
          >
            <div className="flex items-start justify-between gap-3 border-b border-outline-variant px-5 py-3">
              <div className="min-w-0">
                <button
                  onClick={() =>
                    group.link &&
                    reader.open({
                      url: group.link,
                      title: group.title,
                      itemId: group.itemId,
                      onClose: () => {
                        getAllHighlights()
                          .then(setAll)
                          .catch(() => {});
                      },
                    })
                  }
                  className="block max-w-full truncate text-left text-sm font-headline font-semibold text-on-surface transition-colors hover:text-primary"
                >
                  {group.title ?? "Untitled"}
                </button>
                {group.feedTitle && (
                  <p className="text-ui-small font-label uppercase tracking-[0.14em] text-outline">
                    {group.feedTitle}
                  </p>
                )}
              </div>
              <div className="flex shrink-0 items-center gap-3">
                <button
                  onClick={() =>
                    navigator.clipboard
                      .writeText(groupMarkdown(group))
                      .catch(() => {})
                  }
                  className="text-ui-small font-label text-on-surface-variant transition-colors hover:text-on-surface"
                >
                  Copy
                </button>
                {notePaths[group.itemId] && (
                  <button
                    onClick={() =>
                      openUrl(obsidianOpenUrl(notePaths[group.itemId])).catch(
                        console.error,
                      )
                    }
                    className="text-ui-small font-label text-on-surface-variant transition-colors hover:text-on-surface"
                  >
                    Open in Obsidian
                  </button>
                )}
              </div>
            </div>
            <ul className="divide-y divide-outline-variant/20">
              {group.highlights.map((h) => (
                <li
                  key={h.id}
                  className="group flex items-start gap-3 px-5 py-3"
                >
                  <div className="min-w-0 flex-1">
                    <p className="border-l-2 border-primary/40 pl-3 text-ui-label font-body leading-relaxed text-on-surface">
                      {h.quote.trim()}
                    </p>
                    {h.note && (
                      <p className="mt-1.5 pl-3 text-xs font-body text-on-surface-variant">
                        {h.note}
                      </p>
                    )}
                    <p className="mt-1 pl-3 text-ui-small font-label uppercase tracking-[0.14em] text-outline">
                      {new Date(h.created_at).toLocaleDateString(undefined, {
                        month: "short",
                        day: "numeric",
                        year: "numeric",
                      })}
                    </p>
                  </div>
                  <button
                    onClick={() => handleDelete(h.id)}
                    aria-label="Delete highlight"
                    className="shrink-0 rounded p-1 text-outline opacity-0 transition-colors hover:text-error group-hover:opacity-100"
                  >
                    <svg
                      className="h-3 w-3"
                      viewBox="0 0 20 20"
                      fill="currentColor"
                    >
                      <path
                        fillRule="evenodd"
                        clipRule="evenodd"
                        d="M4.293 4.293a1 1 0 011.414 0L10 8.586l4.293-4.293a1 1 0 111.414 1.414L11.414 10l4.293 4.293a1 1 0 01-1.414 1.414L10 11.414l-4.293 4.293a1 1 0 01-1.414-1.414L8.586 10 4.293 5.707a1 1 0 010-1.414z"
                      />
                    </svg>
                  </button>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </div>
  );
}
