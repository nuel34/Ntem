import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import Preferences from "./Preferences";
import {
  DEFAULT_SETTINGS,
  type AppSettings,
} from "./settings";

type ResultKind =
  | { Application: { exec: string; icon: string | null } }
  | { File: { path: string } }
  | { Command: { id: string } }
  | { Calculation: { expression: string; value: number } }
  | {
      SystemControl: {
        action: { control: "Brightness" | "Volume"; percentage: number };
      };
    }
  | { ClipboardHistory: { id: number } };

type ResultItem = {
  title: string;
  subtitle: string | null;
  kind: ResultKind;
};

type View = "loading" | "onboarding" | "launcher" | "settings";

const WINDOW_WIDTH = 760;
const COLLAPSED_HEIGHT = 64;
const EXPANDED_HEIGHT = 480;

export default function App() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [draftSettings, setDraftSettings] = useState<AppSettings | null>(null);
  const [view, setView] = useState<View>("loading");
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<ResultItem[]>([]);
  const [selected, setSelected] = useState(0);
  const [status, setStatus] = useState("");
  const [clipboardHistoryCount, setClipboardHistoryCount] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let cancelled = false;
    invoke<AppSettings>("get_settings")
      .then((loadedSettings) => {
        if (!cancelled) {
          setSettings(loadedSettings);
          setDraftSettings(loadedSettings);
          setView(loadedSettings.onboardingComplete ? "launcher" : "onboarding");
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) setStatus(`Could not load Vela settings: ${String(error)}`);
      });

    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const height =
      view === "launcher" && !query.trim() ? COLLAPSED_HEIGHT : EXPANDED_HEIGHT;
    void getCurrentWindow()
      .setSize(new LogicalSize(WINDOW_WIDTH, height))
      .catch((error: unknown) => setStatus(String(error)));
  }, [query, view]);

  useEffect(() => {
    if (view === "launcher") inputRef.current?.focus();
  }, [view]);

  useEffect(() => {
    if (view !== "settings") return;
    let cancelled = false;
    invoke<number>("clipboard_history_count")
      .then((count) => {
        if (!cancelled) setClipboardHistoryCount(count);
      })
      .catch((error: unknown) => {
        if (!cancelled) setStatus(`Could not load clipboard history: ${String(error)}`);
      });

    return () => {
      cancelled = true;
    };
  }, [view]);

  useEffect(() => {
    if (view !== "launcher" || !query.trim()) {
      setResults([]);
      setSelected(0);
      return;
    }

    let cancelled = false;
    const timer = window.setTimeout(() => {
      invoke<ResultItem[]>("search_results", { query })
        .then((items) => {
          if (!cancelled) {
            setResults(items);
            setSelected(0);
          }
        })
        .catch((error: unknown) => {
          if (!cancelled) setStatus(String(error));
        });
    }, 40);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [query, view]);

  async function persistSettings(nextSettings: AppSettings) {
    try {
      await invoke("save_settings", { settings: nextSettings });
      setSettings(nextSettings);
      setDraftSettings(nextSettings);
      setStatus("");
      return true;
    } catch (error) {
      setStatus(`Could not save settings: ${String(error)}`);
      return false;
    }
  }

  async function finishOnboarding(useDefaults = false) {
    if (!draftSettings) return;
    const nextSettings = {
      ...(useDefaults ? DEFAULT_SETTINGS : draftSettings),
      onboardingComplete: true,
    };
    if (await persistSettings(nextSettings)) setView("launcher");
  }

  async function savePreferences() {
    if (!draftSettings) return;
    if (await persistSettings(draftSettings)) setView("launcher");
  }

  function openSettings() {
    if (!settings) return;
    setDraftSettings(settings);
    setQuery("");
    setStatus("");
    setView("settings");
  }

  function changeQuery(value: string) {
    setQuery(value);
    setStatus("");
  }

  async function activate(item: ResultItem) {
    try {
      await invoke("launch_result", { item });
      setStatus("ClipboardHistory" in item.kind ? "Copied to clipboard" : "Done");
    } catch (error) {
      setStatus(String(error));
    }
  }

  async function clearClipboardHistory() {
    if (!window.confirm("Clear all saved clipboard history? This cannot be undone.")) return;
    try {
      await invoke("clear_clipboard_history");
      setClipboardHistoryCount(0);
      setStatus("");
    } catch (error) {
      setStatus(`Could not clear clipboard history: ${String(error)}`);
    }
  }

  async function handleKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "ArrowDown" && results.length > 0) {
      event.preventDefault();
      setSelected((index) => (index + 1) % results.length);
    } else if (event.key === "ArrowUp" && results.length > 0) {
      event.preventDefault();
      setSelected((index) => (index - 1 + results.length) % results.length);
    } else if (event.key === "Enter" && results[selected]) {
      event.preventDefault();
      await activate(results[selected]);
    } else if (event.key === "Escape") {
      event.preventDefault();
      if (query) {
        changeQuery("");
        inputRef.current?.focus();
      } else {
        await getCurrentWindow().hide();
      }
    }
  }

  const activeTheme =
    view === "launcher" ? settings?.theme ?? "system" : draftSettings?.theme ?? "system";

  if (!settings || !draftSettings) {
    return (
      <main className="launcher setup-shell" data-theme="system">
        <p className={status ? "status-message" : "loading-message"}>
          {status || "Loading Vela..."}
        </p>
      </main>
    );
  }

  if (view === "onboarding") {
    return (
      <main className="launcher setup-shell" data-theme={activeTheme}>
        <div className="setup-header">
          <p className="eyebrow">WELCOME TO VELA</p>
          <h1>Make Vela yours</h1>
          <p className="setup-description">
            Choose a launcher shortcut and appearance. You can change both later in Settings.
          </p>
        </div>
        <Preferences settings={draftSettings} onChange={setDraftSettings} />
        <p className="setup-note">
          Global shortcuts use Linux input devices. Some systems may require permission to read{" "}
          <code>/dev/input</code>.
        </p>
        {status && <p className="status-message">{status}</p>}
        <div className="setup-actions">
          <button className="secondary-button" onClick={() => void finishOnboarding(true)} type="button">
            Use defaults
          </button>
          <button className="primary-button" onClick={() => void finishOnboarding()} type="button">
            Finish setup
          </button>
        </div>
      </main>
    );
  }

  if (view === "settings") {
    return (
      <main className="launcher setup-shell" data-theme={activeTheme}>
        <div className="settings-heading">
          <div>
            <p className="eyebrow">VELA</p>
            <h1>Settings</h1>
          </div>
          <button
            aria-label="Close settings"
            className="icon-button"
            onClick={() => {
              setDraftSettings(settings);
              setStatus("");
              setView("launcher");
            }}
            type="button"
          >
            Close
          </button>
        </div>
        <Preferences
          settings={draftSettings}
          onChange={setDraftSettings}
          showClipboardSettings
          clipboardHistoryCount={clipboardHistoryCount}
          onClearClipboardHistory={() => void clearClipboardHistory()}
        />
        {status && <p className="status-message">{status}</p>}
        <div className="setup-actions">
          <button
            className="secondary-button"
            onClick={() => {
              setDraftSettings(settings);
              setStatus("");
              setView("launcher");
            }}
            type="button"
          >
            Cancel
          </button>
          <button className="primary-button" onClick={() => void savePreferences()} type="button">
            Save settings
          </button>
        </div>
      </main>
    );
  }

  return (
    <main className="launcher" data-theme={activeTheme}>
      <div className="search-shell">
        <input
          ref={inputRef}
          aria-label="Search apps or commands"
          autoComplete="off"
          autoFocus
          className="search-input"
          onChange={(event) => changeQuery(event.target.value)}
          onKeyDown={handleKeyDown}
          placeholder="Search apps, commands, or type clipboard..."
          value={query}
        />
        <button
          aria-label="Open settings"
          className="settings-button"
          onClick={openSettings}
          type="button"
        >
          Settings
        </button>
      </div>

      {query.trim() && (
        <section aria-label="Search results" className="results">
          {results.length === 0 && !status ? (
            <p className="empty-message">
              {query.trim().toLowerCase().startsWith("clipboard")
                ? "No clipboard history yet. Copy text, an image, or files to add them."
                : "No results"}
            </p>
          ) : (
            results.map((item, index) => (
              <button
                className={`result-row${index === selected ? " selected" : ""}`}
                key={`${item.title}-${index}`}
                onClick={() => void activate(item)}
                onMouseEnter={() => setSelected(index)}
                type="button"
              >
                <span className="result-title">{item.title}</span>
                {item.subtitle && (
                  <span className="result-subtitle">{item.subtitle}</span>
                )}
              </button>
            ))
          )}
        </section>
      )}

      {status && <p className="status-message">{status}</p>}
    </main>
  );
}
