import { useState, type FormEvent } from "react";
import { ConfirmButton, type SettingsProps } from "../controls";
import type { WebShortcut } from "../settings";

type WebDraft = WebShortcut & { index: number | null };

export default function WebSearchPage({ settings, onChange }: SettingsProps) {
  const [draft, setDraft] = useState<WebDraft | null>(null);
  const shortcuts = settings.webShortcuts;

  async function save(event: FormEvent) {
    event.preventDefault();
    if (!draft) return;
    const next: WebShortcut = {
      keyword: draft.keyword.trim(),
      name: draft.name.trim(),
      url: draft.url.trim(),
    };
    const webShortcuts =
      draft.index === null
        ? [...shortcuts, next]
        : shortcuts.map((shortcut, index) => (index === draft.index ? next : shortcut));
    if (await onChange({ webShortcuts })) setDraft(null);
  }

  if (draft) {
    const set = (change: Partial<WebDraft>) => setDraft({ ...draft, ...change });
    return (
      <form
        className="form"
        onKeyDown={(event) => {
          if (event.key !== "Escape") return;
          event.preventDefault();
          event.stopPropagation();
          setDraft(null);
        }}
        onSubmit={(event) => void save(event)}
      >
        <label>
          Name
          <input
            autoFocus
            onChange={(event) => set({ name: event.target.value })}
            placeholder="Arch Wiki"
            required
            value={draft.name}
          />
        </label>
        <label>
          Keyword
          <input
            onChange={(event) => set({ keyword: event.target.value })}
            placeholder="aw"
            required
            value={draft.keyword}
          />
        </label>
        <label className="wide">
          Address, with %s where the search goes
          <input
            onChange={(event) => set({ url: event.target.value })}
            placeholder="https://wiki.archlinux.org/index.php?search=%s"
            required
            value={draft.url}
          />
        </label>
        <div className="wide actions">
          <button className="button" onClick={() => setDraft(null)} type="button">
            Cancel
          </button>
          <button className="button primary" type="submit">
            Save shortcut
          </button>
        </div>
      </form>
    );
  }

  return (
    <>
      <p className="intro">
        Type a keyword and what to look for, such as <code>g cats</code>. The first one is also
        offered when nothing else matches.
      </p>
      {shortcuts.map((shortcut, index) => (
        <div className="row" key={shortcut.keyword}>
          <div>
            <h3>
              {shortcut.name} <code>{shortcut.keyword}</code>
            </h3>
            <p className="one-line">{shortcut.url}</p>
          </div>
          <div className="row-control">
            <button
              className="button"
              onClick={() => setDraft({ ...shortcut, index })}
              type="button"
            >
              Edit
            </button>
            <ConfirmButton
              onConfirm={() =>
                void onChange({ webShortcuts: shortcuts.filter((_, at) => at !== index) })
              }
              question="Delete it?"
            >
              Delete
            </ConfirmButton>
          </div>
        </div>
      ))}
      <div className="actions">
        <button
          className="button primary"
          onClick={() => setDraft({ index: null, keyword: "", name: "", url: "" })}
          type="button"
        >
          Add a shortcut
        </button>
      </div>
    </>
  );
}
