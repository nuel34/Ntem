import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, appIcon, type ResultItem } from "./api";
import Icon, { type IconName } from "./Icon";

const COMMAND_ICONS: Record<string, IconName> = {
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
  if ("File" in kind) return { icon: "file", label: "File", action: "Open" };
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
    icon: COMMAND_ICONS[id] ?? "app",
    label: own ? "Ntem" : "System",
    action: own ? "Open" : "Run",
  };
}

const commandId = (item?: ResultItem) =>
  item && "Command" in item.kind ? item.kind.Command.id : "";

function ResultIcon({ item, fallback }: { item: ResultItem; fallback: IconName }) {
  const name = "Application" in item.kind ? item.kind.Application.icon : null;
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
      {source ? (
        <img alt="" onError={() => setSource(null)} src={source} />
      ) : (
        <Icon name={fallback} />
      )}
    </span>
  );
}

export default function Launcher({
  compact,
  onOpenSettings,
}: {
  compact: boolean;
  onOpenSettings: () => void;
}) {
  const [query, setQuery] = useState("");
  // The query travels with its results, so Enter never acts on an older list.
  const [found, setFound] = useState<{ query: string; items: ResultItem[] } | null>(null);
  const [selected, setSelected] = useState(0);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState("");
  const [shown, setShown] = useState(0);
  // Whether the slim bar was opened without typing, to look at recent items.
  const [browsing, setBrowsing] = useState(false);
  const collapsed = compact && !query.trim() && !browsing;
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const items = found?.items ?? [];
  const current = items[selected];

  useEffect(() => {
    let cancelled = false;
    const timer = window.setTimeout(
      () => {
        api
          .search(query)
          .then((next) => {
            if (cancelled) return;
            setFound({ query, items: next });
            setSelected(0);
            setConfirming(false);
          })
          .catch((reason: unknown) => {
            if (!cancelled) setError(String(reason));
          });
      },
      query ? 30 : 0,
    );
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [query, shown]);

  useEffect(() => {
    listRef.current
      ?.querySelector('[aria-selected="true"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [selected, found]);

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
    setError("");
    setConfirming(false);
    inputRef.current?.focus();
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
      if (id === "ntem.clipboard") return changeQuery("clipboard ");
      if (id.startsWith("type:")) return changeQuery(id.slice(5));
      if (id === "ntem.snippets") return changeQuery("snippets ");
      try {
        await api.launch(item);
        changeQuery("");
        setBrowsing(false);
        await getCurrentWindow().hide();
      } catch (reason) {
        setError(String(reason));
      }
    },
    [onOpenSettings],
  );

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
    if (found?.query === query) {
      if (current) choose(current);
      return;
    }
    // Enter came before the results did.
    try {
      const next = await api.search(query);
      setFound({ query, items: next });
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
      else if (compact && browsing) setBrowsing(false);
      else void getCurrentWindow().hide();
    } else if (event.key === "," && event.ctrlKey) {
      event.preventDefault();
      onOpenSettings();
    }
  }

  const home = !found?.query.trim();
  const heading = (item: ResultItem) => {
    if (home) return commandId(item).startsWith("ntem.") ? "Ntem" : "Recent";
    return "File" in item.kind ? "Files" : "";
  };
  const searchesClipboard = /^clipboard\b/i.test(query.trim());

  return (
    <>
      <div className={collapsed ? "search collapsed" : "search"}>
        <Icon name="search" />
        <input
          ref={inputRef}
          aria-activedescendant={current ? `result-${selected}` : undefined}
          aria-controls="results"
          aria-expanded={!collapsed}
          aria-label="Search"
          autoComplete="off"
          onChange={(event) => changeQuery(event.target.value)}
          onKeyDown={onKeyDown}
          placeholder={(collapsed && error) || "Search apps, files and commands"}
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
        {items.map((item, index) => {
          const { icon, label } = describe(item);
          const title = heading(item);
          const isNewGroup = title && (index === 0 || heading(items[index - 1]) !== title);
          return (
            <div key={`${index}-${item.title}`} role="presentation">
              {isNewGroup && <h2 className="group">{title}</h2>}
              <div
                aria-selected={index === selected}
                className="result"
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
                <ResultIcon fallback={icon} item={item} />
                <span className="result-title">{item.title}</span>
                <span className="result-subtitle">{item.subtitle}</span>
                <span className="result-label">{label}</span>
              </div>
            </div>
          );
        })}

        {home && found && !items.some((item) => heading(item) === "Recent") && (
          <div className="tips">
            <h2 className="group">Try typing</h2>
            {[
              ["volume 60%", "Set the volume or brightness"],
              ["24 * 16", "Work something out"],
              ["file report", "Find a file by name"],
            ].map(([example, meaning]) => (
              <button key={example} onClick={() => changeQuery(example)} type="button">
                <code>{example}</code>
                <span>{meaning}</span>
              </button>
            ))}
          </div>
        )}

        {!home && items.length === 0 && (
          <p className="empty">
            {searchesClipboard
              ? "Nothing copied yet that matches."
              : `No matches for “${found?.query.trim()}”.`}
          </p>
        )}
      </div>

      <footer className="bar" hidden={collapsed}>
        <span className={error ? "bar-message error" : "bar-message"} role="status">
          {error || (confirming && NEEDS_CONFIRMATION[commandId(current)]) || ""}
        </span>
        {current && !confirming && (
          <span className="hint">
            {describe(current).action} <kbd>Enter</kbd>
          </span>
        )}
        <button className="hint" onClick={onOpenSettings} type="button">
          Settings <kbd>Ctrl ,</kbd>
        </button>
      </footer>
    </>
  );
}
