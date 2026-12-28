import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, appIcon, type ResultItem } from "./api";
import Icon, { type IconName } from "./Icon";
import type { AppSettings } from "./settings";

const COMMAND_ICONS: Record<string, IconName> = {
  "ntem.files": "folder",
  "ntem.files-on": "folder",
  "ntem.windows": "windows",
  "ntem.emoji": "smile",
  "ntem.clipboard": "clipboard",
  "ntem.snippets": "snippet",
  "ntem.settings": "settings",
  "system.lock": "lock",
  "system.sleep": "moon",
  "system.reboot": "restart",
  "system.shutdown": "power",
};

/** Commands that close everything, so they ask for a second Enter. */
const NEEDS_CONFIRMATION: Record<string, string> = {
  "system.reboot": "Press Enter again to restart",
  "system.shutdown": "Press Enter again to shut down",
};

type Description = { icon: IconName; label: string; action: string };

function describe({ kind }: ResultItem): Description {
  if ("Application" in kind) return { icon: "app", label: "App", action: "Open" };
  if ("File" in kind) {
    return kind.File.folder
      ? { icon: "folder", label: "Folder", action: "Open" }
      : { icon: "file", label: "File", action: "Open" };
  }
  if ("Window" in kind) return { icon: "windows", label: "Window", action: "Switch" };
  if ("Emoji" in kind) return { icon: "smile", label: "Emoji", action: "Copy" };
  if ("Calculation" in kind) {
    return { icon: "calculator", label: "Result", action: "Copy result" };
  }
  if ("ClipboardHistory" in kind) {
    return { icon: "clipboard", label: "Copied", action: "Copy again" };
  }
  if ("Web" in kind) return { icon: "web", label: "Web", action: "Search" };
  if ("Extension" in kind) {
    const { action } = kind.Extension;
    return {
      icon: "extension",
      label: "Extension",
      action: "copy" in action ? "Copy" : "open" in action ? "Open" : "Run",
    };
  }
  if ("Snippet" in kind) return { icon: "snippet", label: "Snippet", action: "Copy text" };
  if ("SystemControl" in kind) {
    const brightness = kind.SystemControl.action.control === "Brightness";
    return { icon: brightness ? "sun" : "volume", label: "System", action: "Apply" };
  }
  const id = kind.Command.id;
  if (id.startsWith("type:")) return { icon: "keyboard", label: "Keyword", action: "Use" };
  const own = id.startsWith("ntem.");
  return {
    icon: COMMAND_ICONS[id.split(":")[0]] ?? "app",
    label: own ? "Ntem" : "System",
    action: id === "ntem.files-on" ? "Turn on" : own ? "Open" : "Run",
  };
}

/** Screens of their own, apart from apps and commands. */
type View = "root" | "files" | "windows" | "emoji";

const VIEWS: Record<
  Exclude<View, "root">,
  {
    /** What opens it when typed in the main search. */
    typed: RegExp;
    placeholder: string;
    empty: string;
    search: (query: string) => Promise<ResultItem[]>;
  }
> = {
  files: {
    typed: /^files?\s(.*)$/i,
    placeholder: "Search files by name or by what is inside",
    empty: "No files in your home folder yet.",
    search: api.searchFiles,
  },
  windows: {
    typed: /^windows?\s(.*)$/i,
    placeholder: "Switch to an open window",
    empty: "No other windows are open.",
    search: api.searchWindows,
  },
  emoji: {
    typed: /^emojis?\s(.*)$/i,
    placeholder: "Search emoji",
    empty: "",
    search: api.searchEmoji,
  },
};

type Found = {
  view: View;
  query: string;
  items: ResultItem[];
  /** Where the files found by their contents start in `items`. */
  contentsAt: number;
};

/** Reading files takes longer, so it waits for a pause in typing. */
const CONTENTS_PAUSE = 200;
const CONTENTS_MIN_LENGTH = 3;

const lookUp = (view: View, query: string) =>
  view === "root" ? api.search(query) : VIEWS[view].search(query);

const pathOf = ({ kind }: ResultItem) => ("File" in kind ? kind.File.path : "");

type Action = {
  label: string;
  icon: IconName;
  /** Asked before it runs, for what cannot be undone. */
  question?: string;
  /** Hides Ntem afterwards; otherwise the results are read again. */
  closes?: boolean;
  run: () => Promise<unknown>;
};

const commandId = (item?: ResultItem) =>
  item && "Command" in item.kind ? item.kind.Command.id : "";

function ResultIcon({ item, fallback }: { item: ResultItem; fallback: IconName }) {
  const name =
    "Application" in item.kind
      ? item.kind.Application.icon
      : "Window" in item.kind
        ? item.kind.Window.icon
        : null;
  const [source, setSource] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setSource(null);
    if (name) {
      void appIcon(name).then((icon) => {
        if (!cancelled) setSource(icon);
      });
    }
    return () => {
      cancelled = true;
    };
  }, [name]);

  return (
    <span className="result-icon">
      {"Emoji" in item.kind ? (
        <span className="emoji">{item.kind.Emoji.text}</span>
      ) : source ? (
        <img alt="" onError={() => setSource(null)} src={source} />
      ) : (
        <Icon name={fallback} />
      )}
    </span>
  );
}

/** The question on the left and the answer on the right, large enough to read at a glance. */
function Calculation(props: {
  expression: string;
  answer: string;
  names: [string, string];
  note?: string | null;
}) {
  const side = (text: string, name: string) => (
    <div className={text.length > 26 ? "side longest" : text.length > 13 ? "side long" : "side"}>
      <strong>{text}</strong>
      <span className="side-name">{name}</span>
    </div>
  );
  return (
    <>
      <div className="sides">
        {side(props.expression, props.names[0])}
        <Icon name="arrow" />
        {side(props.answer, props.names[1])}
      </div>
      {props.note && <p className="note">{props.note}</p>}
    </>
  );
}

export default function Launcher({
  settings,
  onChange,
  onOpenSettings,
}: {
  settings: AppSettings;
  onChange: (change: Partial<AppSettings>) => Promise<boolean>;
  onOpenSettings: () => void;
}) {
  const compact = settings.layout === "compact";
  const [query, setQuery] = useState("");
  // The query travels with its results, so Enter never acts on an older list.
  const [view, setView] = useState<View>("root");
  const [found, setFound] = useState<Found | null>(null);
  const [reading, setReading] = useState<"" | "busy" | "partial">("");
  const [selected, setSelected] = useState(0);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState("");
  const [shown, setShown] = useState(0);
  // Whether the slim bar was opened without typing, to look at recent items.
  const [browsing, setBrowsing] = useState(false);
  const [actions, setActions] = useState<Action[] | null>(null);
  const [selectedAction, setSelectedAction] = useState(0);
  const collapsed = compact && view === "root" && !query.trim() && !browsing;
  const upToDate = found?.query === query && found.view === view;
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const items = found?.items ?? [];
  const current = items[selected];

  useEffect(() => {
    let cancelled = false;
    let timer: number;
    const readContents = async (names: ResultItem[]) => {
      try {
        const { items: inside, complete } = await api.searchContents(query);
        if (cancelled) return;
        const listed = new Set(names.map(pathOf));
        const added = inside.filter((item) => !listed.has(pathOf(item)));
        setFound({ view, query, items: [...names, ...added], contentsAt: names.length });
        setReading(complete ? "" : "partial");
      } catch (reason) {
        if (cancelled) return;
        setReading("");
        setError(String(reason));
      }
    };
    setReading("");
    timer = window.setTimeout(
      () => {
        lookUp(view, query)
          .then((next) => {
            if (cancelled) return;
            setFound({ view, query, items: next, contentsAt: next.length });
            setSelected(0);
            setConfirming(false);
            setActions(null);
            if (
              view === "files" &&
              settings.searchFiles &&
              query.trim().length >= CONTENTS_MIN_LENGTH
            ) {
              setReading("busy");
              timer = window.setTimeout(() => void readContents(next), CONTENTS_PAUSE);
            }
          })
          .catch((reason: unknown) => {
            if (cancelled) return;
            setFound({ view, query, items: [], contentsAt: 0 });
            setSelected(0);
            setActions(null);
            setError(String(reason));
          });
      },
      query ? 30 : 0,
    );
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [view, query, shown, settings.searchFiles]);

  useEffect(() => {
    listRef.current
      ?.querySelector('[aria-selected="true"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [selected, selectedAction, found?.query, found?.view]);

  useEffect(() => {
    const focus = () => inputRef.current?.focus();
    focus();
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen("ntem://focus-search", () => {
      focus();
      inputRef.current?.select();
      setShown((count) => count + 1);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    window.addEventListener("focus", focus);
    return () => {
      disposed = true;
      unlisten?.();
      window.removeEventListener("focus", focus);
    };
  }, []);

  function changeQuery(value: string) {
    setQuery(value);
    setActions(null);
    setError("");
    setConfirming(false);
    inputRef.current?.focus();
  }

  function openView(next: View, text: string) {
    setView(next);
    changeQuery(text);
  }

  /** Back to the main search, with nothing typed. */
  function reset() {
    setView("root");
    changeQuery("");
    setBrowsing(false);
  }

  function select(index: number) {
    if (index === selected) return;
    setSelected(index);
    setConfirming(false);
  }

  const activate = useCallback(
    async (item: ResultItem) => {
      const id = commandId(item);
      if (id === "ntem.settings") return onOpenSettings();
      if (id === "ntem.files") return openView("files", "");
      if (id === "ntem.windows") return openView("windows", "");
      if (id === "ntem.emoji") return openView("emoji", "");
      if (id.startsWith("ntem.files:")) return openView("files", id.slice("ntem.files:".length));
      if (id === "ntem.files-on") {
        if (await onChange({ searchFiles: true })) setShown((count) => count + 1);
        return;
      }
      if (id === "ntem.clipboard") return changeQuery("clipboard ");
      if (id.startsWith("type:")) return changeQuery(id.slice(5));
      if (id === "ntem.snippets") return changeQuery("snippets ");
      try {
        await api.launch(item);
        reset();
        await getCurrentWindow().hide();
      } catch (reason) {
        setError(String(reason));
      }
    },
    [onChange, onOpenSettings],
  );

  /** What else can be done with a result, besides what Enter does. */
  function moreActions({ kind }: ResultItem): Action[] {
    if ("Application" in kind) {
      const { exec } = kind.Application;
      const { pinnedApps } = settings;
      const pinned = pinnedApps.includes(exec);
      return [
        {
          label: pinned ? "Unpin" : "Pin to the top",
          icon: "pin",
          run: () =>
            onChange({
              pinnedApps: pinned
                ? pinnedApps.filter((pin) => pin !== exec)
                : [...pinnedApps, exec],
            }),
        },
      ];
    }
    if ("File" in kind) {
      const { path } = kind.File;
      return [
        {
          label: "Show in folder",
          icon: "folder",
          closes: true,
          run: () => api.showInFolder(path),
        },
        { label: "Copy path", icon: "clipboard", closes: true, run: () => api.copy(path) },
      ];
    }
    if ("ClipboardHistory" in kind) {
      const { id } = kind.ClipboardHistory;
      return [
        {
          label: "Delete from history",
          icon: "delete",
          question: "Press Enter again to delete it",
          run: () => api.deleteClipboardItem(id),
        },
      ];
    }
    return [];
  }

  function openActions() {
    if (collapsed || !current || !upToDate) return;
    const more = moreActions(current);
    if (more.length === 0) return;
    setActions(more);
    setSelectedAction(0);
    setConfirming(false);
  }

  async function runAction(action: Action) {
    if (action.question && !confirming) {
      setConfirming(true);
      return;
    }
    setConfirming(false);
    try {
      await action.run();
      setActions(null);
      if (action.closes) {
        reset();
        await getCurrentWindow().hide();
      } else {
        setShown((count) => count + 1);
      }
    } catch (reason) {
      setError(String(reason));
    }
  }

  function choose(item: ResultItem) {
    if (commandId(item) in NEEDS_CONFIRMATION && !confirming) {
      setConfirming(true);
      return;
    }
    void activate(item);
  }

  async function chooseCurrent() {
    // Nothing is on show in the slim bar, so there is nothing to choose.
    if (collapsed) return;
    if (upToDate) {
      if (current) choose(current);
      return;
    }
    // Enter came before the results did.
    try {
      const next = await lookUp(view, query);
      setFound({ view, query, items: next, contentsAt: next.length });
      setSelected(0);
      setConfirming(false);
      if (next[0]) {
        if (commandId(next[0]) in NEEDS_CONFIRMATION) setConfirming(true);
        else await activate(next[0]);
      }
    } catch (reason) {
      setError(String(reason));
    }
  }

  function onKeyDown(event: React.KeyboardEvent) {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Tab" && !event.shiftKey && !collapsed) {
      event.preventDefault();
      if (actions) setActions(null);
      else openActions();
      return;
    }
    if (actions && ["ArrowDown", "ArrowUp", "Enter", "Escape"].includes(event.key)) {
      event.preventDefault();
      if (event.key === "Enter") {
        if (!event.repeat) void runAction(actions[selectedAction]);
      } else if (event.key === "Escape") {
        if (confirming) setConfirming(false);
        else setActions(null);
      } else {
        const step = event.key === "ArrowDown" ? 1 : -1;
        setSelectedAction((selectedAction + step + actions.length) % actions.length);
        setConfirming(false);
      }
      return;
    }
    const move = (step: number) => {
      event.preventDefault();
      if (collapsed) setBrowsing(true);
      else if (items.length > 0) select((selected + step + items.length) % items.length);
    };
    if (event.key === "ArrowDown") move(1);
    else if (event.key === "ArrowUp") move(-1);
    else if (event.key === "Enter") {
      event.preventDefault();
      if (!event.repeat) void chooseCurrent();
    } else if (event.key === "Escape") {
      event.preventDefault();
      if (confirming) setConfirming(false);
      else if (query) changeQuery("");
      else if (view !== "root") reset();
      else if (compact && browsing) setBrowsing(false);
      else void getCurrentWindow().hide();
    } else if (event.key === "Backspace" && !query && view !== "root") {
      event.preventDefault();
      if (!event.repeat) reset();
    } else if (event.key === "," && event.ctrlKey) {
      event.preventDefault();
      onOpenSettings();
    }
  }

  const files = found?.view === "files";
  const home = (found?.view ?? "root") === "root" && !found?.query.trim();
  const heading = (item: ResultItem, index: number) => {
    if (files) {
      if (!("File" in item.kind)) return "";
      if (index >= found.contentsAt) return "Inside files";
      return found.query.trim() ? "Names" : "Recent files";
    }
    if (home) {
      if (commandId(item).startsWith("ntem.")) return "Ntem";
      const pinned =
        "Application" in item.kind && settings.pinnedApps.includes(item.kind.Application.exec);
      return pinned ? "Pinned" : "Recent";
    }
    return "Calculation" in item.kind ? "Calculator" : "";
  };
  const searchesClipboard = view === "root" && /^clipboard\b/i.test(query.trim());

  return (
    <>
      <div className={collapsed ? "search collapsed" : "search"}>
        {view !== "root" ? (
          <button aria-label="Back" className="search-back" onClick={reset} type="button">
            <Icon name="back" />
          </button>
        ) : (
          <Icon name="search" />
        )}
        <input
          ref={inputRef}
          aria-activedescendant={current ? `result-${selected}` : undefined}
          aria-controls="results"
          aria-expanded={!collapsed}
          aria-label="Search"
          autoComplete="off"
          onChange={(event) => {
            const text = event.target.value;
            // "file report" typed in the main search goes straight there.
            for (const [name, { typed }] of Object.entries(VIEWS)) {
              const match = view === "root" && typed.exec(text);
              if (match) return openView(name as View, match[1]);
            }
            changeQuery(text);
          }}
          onKeyDown={onKeyDown}
          placeholder={
            view !== "root"
              ? VIEWS[view].placeholder
              : (collapsed && error) || "Search apps and commands"
          }
          role="combobox"
          spellCheck={false}
          value={query}
        />
        {collapsed && (
          <button
            aria-label="Settings"
            className="search-settings"
            onClick={onOpenSettings}
            title="Settings (Ctrl+,)"
            type="button"
          >
            <Icon name="settings" />
          </button>
        )}
      </div>

      <div className="results" hidden={collapsed} id="results" ref={listRef} role="listbox">
        {actions && current && (
          <>
            <h2 className="group">{current.title}</h2>
            {actions.map((action, index) => (
              <div
                aria-selected={index === selectedAction}
                className="result"
                key={action.label}
                onClick={() => {
                  setSelectedAction(index);
                  void runAction(action);
                }}
                onMouseDown={(event) => event.preventDefault()}
                onMouseMove={() => {
                  if (index === selectedAction) return;
                  setSelectedAction(index);
                  setConfirming(false);
                }}
                role="option"
              >
                <span className="result-icon">
                  <Icon name={action.icon} />
                </span>
                <span className="result-title">{action.label}</span>
              </div>
            ))}
          </>
        )}
        {(actions ? [] : items).map((item, index) => {
          const { icon, label } = describe(item);
          const title = heading(item, index);
          const isNewGroup = title && (index === 0 || heading(items[index - 1], index - 1) !== title);
          return (
            <div key={`${index}-${item.title}`} role="presentation">
              {isNewGroup && <h2 className="group">{title}</h2>}
              <div
                aria-selected={index === selected}
                className={"Calculation" in item.kind ? "calculation" : "result"}
                id={`result-${index}`}
                onClick={() => {
                  if (index === selected) choose(item);
                  else {
                    select(index);
                    if (!(commandId(item) in NEEDS_CONFIRMATION)) void activate(item);
                    else setConfirming(true);
                  }
                }}
                onMouseDown={(event) => event.preventDefault()}
                onMouseMove={() => select(index)}
                role="option"
              >
                {"Calculation" in item.kind ? (
                  <Calculation {...item.kind.Calculation} answer={item.title} note={item.subtitle} />
                ) : (
                  <>
                    <ResultIcon fallback={icon} item={item} />
                    <span className="result-title">{item.title}</span>
                    <span className="result-subtitle">{item.subtitle}</span>
                    <span className="result-label">{label}</span>
                  </>
                )}
              </div>
            </div>
          );
        })}

        {!actions && home && found && !items.some((item, index) => ["Recent", "Pinned"].includes(heading(item, index))) && (
          <div className="tips">
            <h2 className="group">Try typing</h2>
            {[
              ["volume 60%", "Set the volume or brightness"],
              ["24 * 16", "Work something out"],
              ["10 km to miles", "Convert units or money"],
              ["file report", "Find a file by name or by what is inside"],
            ].map(([example, meaning]) => (
              <button key={example} onClick={() => (example.startsWith("file ") ? openView("files", example.slice(5)) : changeQuery(example))} type="button">
                <code>{example}</code>
                <span>{meaning}</span>
              </button>
            ))}
          </div>
        )}

        {found && !home && !error && items.length === 0 && reading !== "busy" && (
          <p className="empty">
            {searchesClipboard
              ? "Nothing copied yet that matches."
              : found.view !== "root" && !found.query.trim()
              ? VIEWS[found.view].empty
              : `No matches for “${found?.query.trim()}”.`}
          </p>
        )}
      </div>

      <footer className="bar" hidden={collapsed}>
        <span className={error ? "bar-message error" : "bar-message"} role="status">
          {error ||
            (confirming &&
              (actions
                ? actions[selectedAction].question
                : NEEDS_CONFIRMATION[commandId(current)])) ||
            (reading === "busy" && "Looking inside files…") ||
            (reading === "partial" && "Not every file was read. Type more to narrow it down.") ||
            ""}
        </span>
        {actions ? (
          <button className="hint" onClick={() => setActions(null)} type="button">
            Back <kbd>Esc</kbd>
          </button>
        ) : (
          current &&
          !confirming && (
            <>
              <span className="hint">
                {describe(current).action} <kbd>Enter</kbd>
              </span>
              {moreActions(current).length > 0 && (
                <button className="hint" onClick={openActions} type="button">
                  Actions <kbd>Tab</kbd>
                </button>
              )}
            </>
          )
        )}
        <button className="hint" onClick={onOpenSettings} type="button">
          Settings <kbd>Ctrl ,</kbd>
        </button>
      </footer>
    </>
  );
}
