import { useEffect, useRef, useState, type FormEvent } from "react";
import { api, type Snippet } from "./api";
import {
  AutostartSetting,
  Choice,
  ClipboardSwitch,
  ConfirmButton,
  Row,
  ShortcutSetting,
  Switch,
  ThemeSetting,
  type SettingsProps,
} from "./controls";
import Icon, { type IconName } from "./Icon";
import type { ClipboardMaxItems, ClipboardRetentionDays } from "./settings";

type Page = "general" | "clipboard" | "snippets" | "keys";

const PAGES: Array<[Page, string, IconName]> = [
  ["general", "General", "settings"],
  ["clipboard", "Clipboard", "clipboard"],
  ["snippets", "Snippets", "snippet"],
  ["keys", "Keys", "keyboard"],
];

function GeneralPage(props: SettingsProps) {
  const [cleared, setCleared] = useState(false);
  return (
    <>
      <ShortcutSetting {...props} />
      <AutostartSetting onError={props.onError} />
      <ThemeSetting {...props} />
      <Row detail="Looks through names in your home folder." title="Find files">
        <Switch
          checked={props.settings.searchFiles}
          label="Find files"
          onChange={(searchFiles) => props.onChange({ searchFiles })}
        />
      </Row>
      <Row
        detail="Things you open often move up the list. Kept on this computer."
        title="Recent items"
      >
        <ConfirmButton
          disabled={cleared}
          onConfirm={() =>
            api.clearRecent().then(
              () => setCleared(true),
              (reason: unknown) => props.onError(String(reason)),
            )
          }
          question="Clear them?"
        >
          {cleared ? "Cleared" : "Clear"}
        </ConfirmButton>
      </Row>
    </>
  );
}

function ClipboardPage(props: SettingsProps) {
  const history = props.settings.clipboardHistory;
  const [count, setCount] = useState(0);
  useEffect(() => {
    api.clipboardCount().then(setCount, (reason: unknown) => props.onError(String(reason)));
  }, [history]);

  return (
    <>
      <ClipboardSwitch {...props} />
      <Row title="Delete after">
        <Choice<ClipboardRetentionDays>
          label="Delete after"
          onChange={(retentionDays) =>
            props.onChange({ clipboardHistory: { ...history, retentionDays } })
          }
          options={[
            [1, "1 day"],
            [7, "7 days"],
            [30, "30 days"],
            [null, "Never"],
          ]}
          value={history.retentionDays}
        />
      </Row>
      <Row title="Keep at most">
        <Choice<ClipboardMaxItems>
          label="Keep at most"
          onChange={(maxItems) =>
            props.onChange({ clipboardHistory: { ...history, maxItems } })
          }
          options={[
            [100, "100"],
            [500, "500"],
            [1000, "1,000"],
            [null, "No limit"],
          ]}
          value={history.maxItems}
        />
      </Row>
      <Row
        detail={
          <>
            Type <code>clipboard</code> in the search box to find them.
          </>
        }
        title={count === 1 ? "1 item saved" : `${count.toLocaleString()} items saved`}
      >
        <ConfirmButton
          disabled={count === 0}
          onConfirm={() =>
            api.clearClipboard().then(
              () => setCount(0),
              (reason: unknown) => props.onError(String(reason)),
            )
          }
          question="Delete them all?"
        >
          Delete all
        </ConfirmButton>
      </Row>
    </>
  );
}

type Draft = { id: number | null; title: string; keyword: string; content: string };

function SnippetsPage({ onError }: { onError: (message: string) => void }) {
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
        className="snippet-form"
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
          Save text you use often, such as a signature or an address. Type its keyword in Vela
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

const KEYS: Array<[string, string]> = [
  ["Move through the results", "↑ ↓"],
  ["Open or copy the selected result", "Enter"],
  ["Clear the search, then hide Vela", "Esc"],
  ["Open settings", "Ctrl ,"],
];
const COMMANDS: Array<[string, string]> = [
  ["Something you copied", "clipboard invoice"],
  ["A saved snippet", "snippets sig"],
  ["A file or folder", "file report"],
  ["A sum", "24 * 16"],
  ["Volume", "volume 60%"],
  ["Screen brightness", "brightness 40%"],
];

function KeysPage() {
  return (
    <>
      <dl className="keys">
        {KEYS.map(([meaning, keys]) => (
          <div key={meaning}>
            <dt>{meaning}</dt>
            <dd>
              <kbd>{keys}</kbd>
            </dd>
          </div>
        ))}
      </dl>
      <h2>What you can type</h2>
      <dl className="keys">
        {COMMANDS.map(([meaning, example]) => (
          <div key={meaning}>
            <dt>{meaning}</dt>
            <dd>
              <code>{example}</code>
            </dd>
          </div>
        ))}
      </dl>
    </>
  );
}

export default function Settings(props: SettingsProps & { error: string; onClose: () => void }) {
  const [page, setPage] = useState<Page>("general");
  const sectionRef = useRef<HTMLElement>(null);
  // Tab then goes straight to the first setting.
  useEffect(() => sectionRef.current?.focus(), []);
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      props.onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [props.onClose]);

  return (
    <div className="settings">
      <nav aria-label="Settings">
        <button className="nav-back" onClick={props.onClose} type="button">
          <Icon name="back" /> Back to search
        </button>
        {PAGES.map(([id, label, icon]) => (
          <button
            aria-current={id === page ? "page" : undefined}
            key={id}
            onClick={() => {
              props.onError("");
              setPage(id);
            }}
            type="button"
          >
            <Icon name={icon} /> {label}
          </button>
        ))}
      </nav>
      <section ref={sectionRef} tabIndex={-1}>
        <h1>{PAGES.find(([id]) => id === page)?.[1]}</h1>
        {props.error && (
          <p className="error" role="alert">
            {props.error}
          </p>
        )}
        {page === "general" && <GeneralPage {...props} />}
        {page === "clipboard" && <ClipboardPage {...props} />}
        {page === "snippets" && <SnippetsPage onError={props.onError} />}
        {page === "keys" && <KeysPage />}
      </section>
    </div>
  );
}
