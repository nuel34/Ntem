import { useEffect, useState, type FormEvent } from "react";
import { api, type Snippet } from "../api";
import { ConfirmButton } from "../controls";

type Draft = { id: number | null; title: string; keyword: string; content: string };

export default function SnippetsPage({ onError }: { onError: (message: string) => void }) {
  const [snippets, setSnippets] = useState<Snippet[] | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const load = () =>
    api.snippets().then(setSnippets, (reason: unknown) => onError(String(reason)));
  useEffect(() => void load(), []);

  async function save(event: FormEvent) {
    event.preventDefault();
    if (!draft) return;
    try {
      await api.saveSnippet(draft);
      setDraft(null);
      onError("");
      await load();
    } catch (reason) {
      onError(String(reason));
    }
  }

  if (draft) {
    const set = (change: Partial<Draft>) => setDraft({ ...draft, ...change });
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
            onChange={(event) => set({ title: event.target.value })}
            placeholder="Email signature"
            required
            value={draft.title}
          />
        </label>
        <label>
          Keyword
          <input
            onChange={(event) => set({ keyword: event.target.value })}
            placeholder=";sig"
            required
            value={draft.keyword}
          />
        </label>
        <label className="wide">
          Text
          <textarea
            onChange={(event) => set({ content: event.target.value })}
            required
            rows={7}
            value={draft.content}
          />
        </label>
        <div className="wide actions">
          <button className="button" onClick={() => setDraft(null)} type="button">
            Cancel
          </button>
          <button className="button primary" type="submit">
            Save snippet
          </button>
        </div>
      </form>
    );
  }

  const add = () => setDraft({ id: null, title: "", keyword: "", content: "" });
  if (snippets?.length === 0) {
    return (
      <div className="blank">
        <p>
          Save text you use often, such as a signature or an address. Type its keyword in Ntem
          and press Enter to copy it.
        </p>
        <button className="button primary" onClick={add} type="button">
          Add a snippet
        </button>
      </div>
    );
  }
  return (
    <>
      {snippets?.map((snippet) => (
        <div className="row" key={snippet.id}>
          <div>
            <h3>
              {snippet.title} <code>{snippet.keyword}</code>
            </h3>
            <p className="one-line">{snippet.content}</p>
          </div>
          <div className="row-control">
            <button className="button" onClick={() => setDraft(snippet)} type="button">
              Edit
            </button>
            <ConfirmButton
              onConfirm={() =>
                api
                  .deleteSnippet(snippet.id)
                  .then(load, (reason: unknown) => onError(String(reason)))
              }
              question="Delete it?"
            >
              Delete
            </ConfirmButton>
          </div>
        </div>
      ))}
      {snippets && (
        <div className="actions">
          <button className="button primary" onClick={add} type="button">
            Add a snippet
          </button>
        </div>
      )}
    </>
  );
}
