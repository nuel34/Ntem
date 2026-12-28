import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import Preferences from "./Preferences";
import {
  DEFAULT_SETTINGS,
  type AppSettings,
} from "./settings";

type ResultKind =
  | { Application: { exec: string; icon: string | null; terminal: boolean } }
  | { File: { path: string } }
  | { Command: { id: string } }
  | { Calculation: { expression: string; value: number } }
  | {
      SystemControl: {
        action: { control: "Brightness" | "Volume"; percentage: number };
      };
    }
  | { ClipboardHistory: { id: number } }
  | { Snippet: { id: number; keyword: string; content: string } };

type Snippet = {
  id: number;
  title: string;
  keyword: string;
  content: string;
  updatedAt: number;
};

type ResultItem = {
  title: string;
  subtitle: string | null;
  kind: ResultKind;
};

type View = "loading" | "onboarding" | "launcher" | "settings";
type SettingsTab = "general" | "clipboard" | "snippets" | "shortcuts";

const WINDOW_WIDTH = 760;
const COLLAPSED_HEIGHT = 64;
const EXPANDED_HEIGHT = 480;

export default function App() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [draftSettings, setDraftSettings] = useState<AppSettings | null>(null);
  const [view, setView] = useState<View>("loading");
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("general");
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<ResultItem[]>([]);
  const [selected, setSelected] = useState(0);
  const [status, setStatus] = useState("");
  const [hotkeyStatus, setHotkeyStatus] = useState<string>("initializing");
  const [clipboardHistoryCount, setClipboardHistoryCount] = useState(0);
  const [snippets, setSnippets] = useState<Snippet[]>([]);
  const [editingSnippetId, setEditingSnippetId] = useState<number | null>(null);
  const [snippetTitle, setSnippetTitle] = useState("");
  const [snippetKeyword, setSnippetKeyword] = useState("");
  const [snippetContent, setSnippetContent] = useState("");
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

  const isExpanded = view !== "launcher" || query.trim().length > 0;

  useEffect(() => {
    const height = isExpanded ? EXPANDED_HEIGHT : COLLAPSED_HEIGHT;
    const launcherWindow = getCurrentWindow();
    // Hyprland ignores a floating window that asks to shrink, but keeps it
    // within its minimum and maximum size.
    void launcherWindow
      .setSizeConstraints({
        minWidth: WINDOW_WIDTH,
        maxWidth: WINDOW_WIDTH,
        minHeight: height,
        maxHeight: height,
      })
      .then(() => launcherWindow.setSize(new LogicalSize(WINDOW_WIDTH, height)))
      .catch((error: unknown) => setStatus(String(error)));
  }, [isExpanded]);

  useEffect(() => {
    if (view === "launcher") inputRef.current?.focus();
  }, [view]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen("vela://focus-search", () => {
      if (view === "launcher") {
        inputRef.current?.focus();
        inputRef.current?.select();
      }
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    const handleWindowFocus = () => {
      if (view === "launcher") {
        inputRef.current?.focus();
      }
    };
    window.addEventListener("focus", handleWindowFocus);

    return () => {
      disposed = true;
      unlisten?.();
      window.removeEventListener("focus", handleWindowFocus);
    };
  }, [view]);

  useEffect(() => {
    if (view !== "onboarding" && view !== "settings") return;
    let cancelled = false;
    invoke<string>("get_hotkey_status")
      .then((nextStatus) => {
        if (!cancelled) setHotkeyStatus(nextStatus);
      })
      .catch(() => {});

    return () => {
      cancelled = true;
    };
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

    invoke<Snippet[]>("list_snippets")
      .then((items) => {
        if (!cancelled) setSnippets(items);
      })
      .catch((error: unknown) => {
        if (!cancelled) setStatus(`Could not load snippets: ${String(error)}`);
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
    setSettingsTab("general");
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
      if ("Calculation" in item.kind) {
        setStatus("Done");
      } else {
        setQuery("");
        setStatus("");
        await getCurrentWindow().hide();
      }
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

  function resetSnippetForm() {
    setEditingSnippetId(null);
    setSnippetTitle("");
    setSnippetKeyword("");
    setSnippetContent("");
  }

  async function handleSaveSnippet() {
    try {
      await invoke<Snippet>("save_snippet", {
        id: editingSnippetId,
        title: snippetTitle,
        keyword: snippetKeyword,
        content: snippetContent,
      });
      const updated = await invoke<Snippet[]>("list_snippets");
      setSnippets(updated);
      resetSnippetForm();
      setStatus("");
    } catch (error) {
      setStatus(String(error));
    }
  }

  async function handleDeleteSnippet(id: number) {
    try {
      await invoke("delete_snippet", { id });
      setSnippets((prev) => prev.filter((item) => item.id !== id));
      if (editingSnippetId === id) resetSnippetForm();
      setStatus("");
    } catch (error) {
      setStatus(String(error));
    }
  }

  useEffect(() => {
    const onWindowKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.defaultPrevented) return;

      if (view === "settings" && event.key === "Escape") {
        event.preventDefault();
        setDraftSettings(settings);
        setStatus("");
        setView("launcher");
        return;
      }

      if (view !== "launcher") return;

      if (event.key === "ArrowDown" && results.length > 0) {
        event.preventDefault();
        setSelected((index) => (index + 1) % results.length);
        inputRef.current?.focus();
      } else if (event.key === "ArrowUp" && results.length > 0) {
        event.preventDefault();
        setSelected((index) => (index - 1 + results.length) % results.length);
        inputRef.current?.focus();
      } else if (event.key === "Enter" && results[selected]) {
        const activeTag = document.activeElement?.tagName;
        if (activeTag === "BUTTON") return;
        event.preventDefault();
        void activate(results[selected]);
      } else if (event.key === "Escape") {
        event.preventDefault();
        if (query) {
          changeQuery("");
          inputRef.current?.focus();
        } else {
          void getCurrentWindow().hide();
        }
      } else if (
        event.key.length === 1 &&
        !event.ctrlKey &&
        !event.metaKey &&
        !event.altKey &&
        document.activeElement !== inputRef.current
      ) {
        inputRef.current?.focus();
      }
    };

    window.addEventListener("keydown", onWindowKeyDown);
    return () => window.removeEventListener("keydown", onWindowKeyDown);
  }, [view, results, selected, query, settings]);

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
          <div>
            <p className="eyebrow">WELCOME TO VELA</p>
            <h1>Set up your launcher</h1>
          </div>
          <p className="setup-description">
            Pick your global shortcut and theme. You can adjust everything later in Settings.
          </p>
        </div>

        <div className="setup-scroll">
          <Preferences
            settings={draftSettings}
            onChange={setDraftSettings}
            hotkeyStatus={hotkeyStatus}
            section="general"
          />
          <section className="pref-card tips-card">
            <h2 className="preference-label">Quick tips</h2>
            <div className="tips-grid">
              <div className="tip-item">
                <code>firefox</code>
                <span>Launch installed apps</span>
              </div>
              <div className="tip-item">
                <code>clipboard</code>
                <span>Search copied history</span>
              </div>
              <div className="tip-item">
                <code>volume 60%</code>
                <span>Adjust audio or brightness</span>
              </div>
              <div className="tip-item">
                <code>24 * 16</code>
                <span>Inline calculator</span>
              </div>
            </div>
          </section>
          {status && <p className="status-message">{status}</p>}
        </div>

        <div className="setup-actions">
          <button
            className="secondary-button"
            onClick={() => void finishOnboarding(true)}
            type="button"
          >
            Use defaults
          </button>
          <button
            className="primary-button"
            onClick={() => void finishOnboarding()}
            type="button"
          >
            Start using Vela
          </button>
        </div>
      </main>
    );
  }

  if (view === "settings") {
    const hasUnsavedChanges =
      JSON.stringify(draftSettings) !== JSON.stringify(settings);

    return (
      <main className="launcher setup-shell" data-theme={activeTheme}>
        <div className="settings-heading">
          <div>
            <p className="eyebrow">VELA</p>
            <h1>Settings</h1>
          </div>
          <nav className="settings-tabs" aria-label="Settings sections">
            <button
              className={`tab-button${settingsTab === "general" ? " active" : ""}`}
              onClick={() => setSettingsTab("general")}
              type="button"
            >
              General
            </button>
            <button
              className={`tab-button${settingsTab === "clipboard" ? " active" : ""}`}
              onClick={() => setSettingsTab("clipboard")}
              type="button"
            >
              Clipboard
            </button>
            <button
              className={`tab-button${settingsTab === "snippets" ? " active" : ""}`}
              onClick={() => setSettingsTab("snippets")}
              type="button"
            >
              Snippets
            </button>
            <button
              className={`tab-button${settingsTab === "shortcuts" ? " active" : ""}`}
              onClick={() => setSettingsTab("shortcuts")}
              type="button"
            >
              Commands
            </button>
          </nav>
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
            Esc
          </button>
        </div>

        <div className="setup-scroll">
          {settingsTab === "snippets" ? (
            <div className="preferences">
              <section className="pref-card">
                <div className="pref-card-header">
                  <div>
                    <h2 className="preference-label">
                      {editingSnippetId ? "Edit snippet" : "New snippet"}
                    </h2>
                    <p className="preference-description">
                      Create reusable text snippets triggered by a keyword (e.g.{" "}
                      <code>;sig</code> or <code>snippets</code>).
                    </p>
                  </div>
                </div>
                <div className="pref-split">
                  <input
                    aria-label="Snippet title"
                    className="text-input"
                    onChange={(event) => setSnippetTitle(event.target.value)}
                    placeholder="Title (e.g. Email Signature)"
                    value={snippetTitle}
                  />
                  <input
                    aria-label="Snippet keyword"
                    className="text-input"
                    onChange={(event) => setSnippetKeyword(event.target.value)}
                    placeholder="Trigger keyword (e.g. ;sig)"
                    value={snippetKeyword}
                  />
                </div>
                <textarea
                  aria-label="Snippet content"
                  className="text-area"
                  onChange={(event) => setSnippetContent(event.target.value)}
                  placeholder="Snippet text to copy when triggered..."
                  rows={3}
                  value={snippetContent}
                />
                <div className="snippet-form-actions">
                  {editingSnippetId !== null && (
                    <button
                      className="secondary-button"
                      onClick={resetSnippetForm}
                      type="button"
                    >
                      Cancel edit
                    </button>
                  )}
                  <button
                    className="primary-button"
                    onClick={() => void handleSaveSnippet()}
                    type="button"
                  >
                    {editingSnippetId ? "Update snippet" : "Add snippet"}
                  </button>
                </div>
              </section>

              <section className="pref-card">
                <h2 className="preference-label">Saved snippets ({snippets.length})</h2>
                {snippets.length === 0 ? (
                  <p className="preference-description">
                    No snippets yet. Add one above to trigger it from the launcher.
                  </p>
                ) : (
                  <div className="snippets-list">
                    {snippets.map((snippet) => (
                      <div className="snippet-row" key={snippet.id}>
                        <div className="snippet-meta">
                          <div className="snippet-title-row">
                            <span className="snippet-title">{snippet.title}</span>
                            <code>{snippet.keyword}</code>
                          </div>
                          <span className="snippet-preview">{snippet.content}</span>
                        </div>
                        <div className="snippet-row-actions">
                          <button
                            className="pill-button"
                            onClick={() => {
                              setEditingSnippetId(snippet.id);
                              setSnippetTitle(snippet.title);
                              setSnippetKeyword(snippet.keyword);
                              setSnippetContent(snippet.content);
                            }}
                            type="button"
                          >
                            Edit
                          </button>
                          <button
                            className="pill-button danger-button"
                            onClick={() => void handleDeleteSnippet(snippet.id)}
                            type="button"
                          >
                            Delete
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </section>
            </div>
          ) : settingsTab === "shortcuts" ? (
            <section className="pref-card">
              <h2 className="preference-label">Launcher commands &amp; keys</h2>
              <p className="preference-description">
                Built-in keywords and keyboard navigation available inside Vela.
              </p>
              <div className="shortcuts-list">
                <div className="shortcut-row">
                  <span>Navigate results</span>
                  <code>↑ / ↓</code>
                </div>
                <div className="shortcut-row">
                  <span>Launch or copy selected item</span>
                  <code>Enter</code>
                </div>
                <div className="shortcut-row">
                  <span>Clear query or hide Vela</span>
                  <code>Esc</code>
                </div>
                <div className="shortcut-row">
                  <span>Search clipboard history</span>
                  <code>clipboard [query]</code>
                </div>
                <div className="shortcut-row">
                  <span>Display brightness</span>
                  <code>brightness 0–100%</code>
                </div>
                <div className="shortcut-row">
                  <span>System audio volume</span>
                  <code>volume 0–100%</code>
                </div>
                <div className="shortcut-row">
                  <span>System actions</span>
                  <code>Sleep, Reboot, Shutdown, Lock</code>
                </div>
              </div>
            </section>
          ) : (
            <Preferences
              settings={draftSettings}
              onChange={setDraftSettings}
              hotkeyStatus={hotkeyStatus}
              section={settingsTab}
              clipboardHistoryCount={clipboardHistoryCount}
              onClearClipboardHistory={() => void clearClipboardHistory()}
            />
          )}
          {status && <p className="status-message">{status}</p>}
        </div>

        <div className="setup-actions">
          <span className="unsaved-hint">
            {hasUnsavedChanges ? "Unsaved changes" : "All changes saved"}
          </span>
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
          <button
            className="primary-button"
            disabled={!hasUnsavedChanges}
            onClick={() => void savePreferences()}
            type="button"
          >
            Save changes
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
