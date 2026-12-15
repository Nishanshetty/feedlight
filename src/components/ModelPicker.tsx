import { useEffect, useId, useRef, useState } from "react";

export type ModelOption = {
  value: string;
  /** Shown muted on the right of the row, e.g. "Gemini 2.5 Pro". */
  hint?: string;
};

type Props = {
  value: string;
  options: ModelOption[];
  placeholder?: string;
  onChange: (value: string) => void;
  /** Called with the final value when the user leaves the field or picks a row. */
  onCommit: (value: string) => void;
};

/**
 * A free-text model field with a dropdown styled like the rest of Settings.
 * Replaces `<datalist>`, whose popup the WebView draws natively and CSS cannot
 * reach. Any id can still be typed; the list only suggests.
 */
export function ModelPicker({
  value,
  options,
  placeholder,
  onChange,
  onCommit,
}: Props) {
  const [open, setOpen] = useState(false);
  // Filter only once the user types: opening the list on a saved model should
  // show every option, not just the one that matches.
  const [query, setQuery] = useState<string | null>(null);
  const [active, setActive] = useState(-1);
  const rootRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const listId = useId();

  const q = (query ?? "").trim().toLowerCase();
  const shown = q
    ? options.filter(
        (o) =>
          o.value.toLowerCase().includes(q) ||
          (o.hint ?? "").toLowerCase().includes(q),
      )
    : options;

  // Click outside closes, like a native menu.
  useEffect(() => {
    if (!open) return;
    function onDown(e: MouseEvent) {
      if (!rootRef.current?.contains(e.target as Node)) close();
    }
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  });

  // Keep the highlighted row visible while arrowing through a long list.
  useEffect(() => {
    if (active < 0) return;
    listRef.current
      ?.querySelector<HTMLElement>(`[data-index="${active}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [active]);

  function close() {
    setOpen(false);
    setQuery(null);
    setActive(-1);
  }

  function pick(option: ModelOption) {
    onChange(option.value);
    onCommit(option.value);
    close();
  }

  function onKeyDown(e: React.KeyboardEvent<HTMLInputElement>) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!open) {
        setOpen(true);
        return;
      }
      if (shown.length === 0) return;
      const step = e.key === "ArrowDown" ? 1 : -1;
      setActive((i) => (i + step + shown.length) % shown.length);
    } else if (e.key === "Enter") {
      if (open && active >= 0 && shown[active]) {
        e.preventDefault();
        pick(shown[active]);
      } else {
        onCommit(value);
        close();
      }
    } else if (e.key === "Escape" && open) {
      e.preventDefault();
      close();
    }
  }

  return (
    <div ref={rootRef} className="relative flex-1">
      <div className="flex items-stretch ghost-border bg-surface-container-low focus-within:ring-1 focus-within:ring-primary">
        <input
          role="combobox"
          aria-expanded={open}
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={
            open && active >= 0 ? `${listId}-${active}` : undefined
          }
          value={value}
          placeholder={placeholder}
          onChange={(e) => {
            onChange(e.target.value);
            setQuery(e.target.value);
            setActive(-1);
            setOpen(true);
          }}
          onFocus={() => setOpen(true)}
          onClick={() => setOpen(true)}
          onBlur={() => onCommit(value)}
          onKeyDown={onKeyDown}
          spellCheck={false}
          autoComplete="off"
          className="min-w-0 flex-1 bg-transparent px-3 py-2 text-xs font-body text-on-surface placeholder-outline focus:outline-none"
        />
        <button
          type="button"
          tabIndex={-1}
          aria-label={open ? "Hide models" : "Show models"}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => (open ? close() : setOpen(true))}
          className="px-2 text-on-surface-variant hover:text-on-surface"
        >
          <svg
            width="10"
            height="10"
            viewBox="0 0 10 10"
            aria-hidden="true"
            className={`transition-transform ${open ? "rotate-180" : ""}`}
          >
            <path
              d="M1.5 3.5 5 7l3.5-3.5"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.4"
            />
          </svg>
        </button>
      </div>

      {open && shown.length > 0 && (
        <ul
          ref={listRef}
          id={listId}
          role="listbox"
          className="absolute left-0 right-0 top-full z-20 mt-1 max-h-64 overflow-y-auto border border-outline-variant bg-surface-container-lowest py-1 shadow-sm"
        >
          {shown.map((o, i) => {
            const selected = o.value === value;
            return (
              <li
                key={o.value}
                id={`${listId}-${i}`}
                data-index={i}
                role="option"
                aria-selected={selected}
                // mousedown, not click: the input's blur would otherwise commit
                // the old value first.
                onMouseDown={(e) => {
                  e.preventDefault();
                  pick(o);
                }}
                onMouseEnter={() => setActive(i)}
                className={[
                  "flex cursor-pointer items-baseline justify-between gap-3 border-l-2 px-3 py-1.5 text-xs font-body",
                  selected ? "border-primary" : "border-transparent",
                  i === active ? "bg-surface-container" : "",
                ].join(" ")}
              >
                <span
                  className={`truncate text-on-surface ${selected ? "font-semibold" : ""}`}
                >
                  {o.value}
                </span>
                {o.hint && (
                  <span className="max-w-[50%] shrink-0 truncate text-ui-small text-on-surface-variant">
                    {o.hint}
                  </span>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
