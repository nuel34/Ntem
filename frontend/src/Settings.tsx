import { useEffect, useRef, useState, type FormEvent } from "react";
import { api, canPaste, canSetHyper, canSetShortcuts, type Extensions, type Snippet } from "./api";
import {
  AutostartSetting,
  Choice,
  ClipboardSwitch,
  ConfirmButton,
  LayoutSetting,
  NewVersionSetting,
  Row,
  ShortcutSetting,
  Switch,
  ThemeSetting,
  type SettingsProps,
} from "./controls";
import Icon, { type IconName } from "./Icon";
import {
  formatHotkey,
  type HyperTap,
  type ClipboardMaxItems,
  type ClipboardRetentionDays,
  type WebShortcut,
} from "./settings";

type Page = "general" | "clipboard" | "snippets" | "web" | "extensions" | "keys";

const PAGES: Array<[Page, string, IconName]> = [
  ["general", "General", "settings"],
  ["clipboard", "Clipboard", "clipboard"],
  ["snippets", "Snippets", "snippet"],
  ["web", "Web search", "web"],
  ["extensions", "Extensions", "extension"],
  ["keys", "Keys", "keyboard"],
];

type NewerVersion = { newerVersion: string | null };

function GeneralPage(props: SettingsProps & NewerVersion) {
  const [cleared, setCleared] = useState(false);
  return (
    <>
      <ShortcutSetting {...props} />
      <AutostartSetting onError={props.onError} />
      <LayoutSetting {...props} />
      <ThemeSetting {...props} />
      <Row detail="Looks through names and text in your home folder. Hidden folders are left out." title="Find files">
        <Switch
          checked={props.settings.searchFiles}
          label="Find files"
          onChange={(searchFiles) => void props.onChange({ searchFiles })}
        />
      </Row>
      <NewVersionSetting {...props} />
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
  const [pastes, setPastes] = useState(false);
  useEffect(() => void canPaste().then(setPastes), []);
  useEffect(() => {
    api.clipboardCount().then(setCount, (reason: unknown) => props.onError(String(reason)));
  }, [history]);

  return (
    <>
      <ClipboardSwitch {...props} />
      {pastes && (
        <Row
          detail="Enter puts a copied item, emoji or snippet where you were typing. When off, it only copies it."
          title="Paste right away"
        >
          <Switch
            checked={props.settings.pasteDirectly}
            label="Paste right away"
            onChange={(pasteDirectly) => void props.onChange({ pasteDirectly })}
          />
        </Row>
      )}
      <Row title="Delete after">
        <Choice<ClipboardRetentionDays>
          label="Delete after"
          onChange={(retentionDays) =>
            void props.onChange({ clipboardHistory: { ...history, retentionDays } })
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
            void props.onChange({ clipboardHistory: { ...history, maxItems } })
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

type WebDraft = WebShortcut & { index: number | null };

function WebPage({ settings, onChange }: SettingsProps) {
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

function ExtensionsPage({ onError }: { onError: (message: string) => void }) {
  const [loaded, setLoaded] = useState<Extensions | null>(null);
  useEffect(() => {
    let cancelled = false;
    const load = () =>
      void api.extensions().then(
        (next) => {
          if (!cancelled) setLoaded(next);
        },
        (reason: unknown) => onError(String(reason)),
      );
    load();
    // New folders are picked up when the window gets the focus back.
    const timer = window.setInterval(load, 1500);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, []);

  return (
    <>
      <p className="intro">
        Small programs that add their own results. They have the same access as any app you run,
        so only add ones you trust.
      </p>
      {loaded?.extensions.map((extension) => (
        <div className="row" key={extension.id}>
          <div>
            <h3>
              {extension.name} <code>{extension.keyword}</code>
            </h3>
            {extension.description && <p>{extension.description}</p>}
          </div>
        </div>
      ))}
      {loaded?.problems.map(([id, reason]) => (
        <div className="row" key={id}>
          <div>
            <h3>{id}</h3>
            <p className="error">{reason}</p>
          </div>
        </div>
      ))}
      <div className="actions">
        <button
          className="button"
          onClick={() =>
            api.openExtensionsFolder().catch((reason: unknown) => onError(String(reason)))
          }
          type="button"
        >
          Open extensions folder
        </button>
      </div>
    </>
  );
}

const KEYS: Array<[string, string]> = [
  ["Move through the results", "↑ ↓"],
  ["Open or copy the selected result", "Enter"],
  ["Actions for a result", "Ctrl K"],
  ["Clear the search, then hide Ntem", "Esc"],
  ["Open settings", "Ctrl ,"],
];
const COMMANDS: Array<[string, string]> = [
  ["Something you copied", "clipboard invoice"],
  ["A saved snippet", "snippets sig"],
  ["A file or folder", "file report"],
  ["A web search", "g cats"],
  ["A sum", "24 * 16"],
  ["Volume", "volume 60%"],
  ["Screen brightness", "brightness 40%"],
];

function KeysPage({ settings, onChange }: SettingsProps) {
  const [possible, setPossible] = useState(true);
  useEffect(() => void canSetShortcuts().then(setPossible), []);
  const [hyperPossible, setHyperPossible] = useState(false);
  useEffect(() => void canSetHyper().then(setHyperPossible), []);
  const { shortcuts } = settings;
  return (
    <>
      <h2>Your shortcuts</h2>
      {(hyperPossible || settings.hyperKey) && (
        <Row
          detail="Hold Caps Lock for Ctrl, Alt, Shift and Super at once, in every program. Shift + Caps Lock does what Caps Lock did."
          title="Hyper key"
        >
          <Switch
            checked={settings.hyperKey}
            label="Hyper key"
            onChange={(hyperKey) => void onChange({ hyperKey })}
          />
        </Row>
      )}
      {settings.hyperKey && (
        <Row detail="What Caps Lock does when you only tap it." title="Quick press">
          <Choice<HyperTap>
            label="Quick press"
            onChange={(hyperTap) => void onChange({ hyperTap })}
            options={[
              ["capitals", "Capitals on or off"],
              ["nothing", "Nothing"],
            ]}
            value={settings.hyperTap}
          />
        </Row>
      )}
      {shortcuts.map((shortcut) => (
        <Row key={shortcut.item} title={shortcut.name}>
          <kbd>{formatHotkey(shortcut.keys)}</kbd>
          <button
            aria-label={`Remove the shortcut of ${shortcut.name}`}
            className="button"
            onClick={() =>
              void onChange({ shortcuts: shortcuts.filter((one) => one !== shortcut) })
            }
            type="button"
          >
            Remove
          </button>
        </Row>
      ))}
      <p className="keys-help">
        {possible
          ? "Open an app or a command with keys of your own, from anywhere. Select it in the search, press Ctrl K and choose “Set a keyboard shortcut”."
          : "This desktop sets shortcuts itself. Select an app or a command in the search, press Ctrl K and choose “Copy command for a shortcut”. Then add it in your desktop’s keyboard settings."}
      </p>
      <h2>In Ntem</h2>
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

export default function Settings(
  props: SettingsProps & NewerVersion & { error: string; onClose: () => void },
) {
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
        {page === "web" && <WebPage {...props} />}
        {page === "extensions" && <ExtensionsPage onError={props.onError} />}
        {page === "keys" && <KeysPage {...props} />}
      </section>
    </div>
  );
}
