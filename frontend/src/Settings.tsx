import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { api, type ResultItem } from "./api";
import type { SettingsProps } from "./controls";
import Icon, { type IconName } from "./Icon";
import { settingsId } from "./items";
import AboutPage from "./pages/About";
import ClipboardPage from "./pages/Clipboard";
import ExtensionsPage, { ExtensionPage, useExtensions } from "./pages/Extensions";
import GeneralPage from "./pages/General";
import KeyboardPage from "./pages/Keyboard";
import ScriptsPage from "./pages/Scripts";
import SearchPage from "./pages/Search";
import ShortcutsPage from "./pages/Shortcuts";
import SnippetsPage from "./pages/Snippets";
import WebSearchPage from "./pages/WebSearch";

/** One of `PAGES`, or `extension:` and the folder name of an extension. */
type Page = string;

const PAGES: Array<[Page, string, IconName]> = [
  ["general", "General", "settings"],
  ["search", "Search", "search"],
  ["shortcuts", "Shortcuts", "app"],
  ["keyboard", "Keyboard", "keyboard"],
  ["clipboard", "Clipboard", "clipboard"],
  ["snippets", "Snippets", "snippet"],
  ["scripts", "Scripts", "terminal"],
  ["web", "Web search", "web"],
  ["about", "About", "info"],
];

/** Every setting by its title, with the page it is on and other words that find it. */
const SETTINGS: Array<[string, Page, string]> = [
  ["Keyboard shortcut", "general", "hotkey open launcher keys"],
  ["Start when you log in", "general", "autostart startup boot"],
  ["Layout", "general", "compact normal size window"],
  ["Theme", "general", "dark light colours appearance"],
  ["Find files", "search", "folders documents"],
  ["Recent items", "search", "history clear often"],
  ["What you can type", "search", "examples help commands"],
  ["Keys in Ntem", "keyboard", "help navigation"],
  ["Keep clipboard history", "clipboard", "copy save"],
  ["Paste right away", "clipboard", "copy enter"],
  ["Delete after", "clipboard", "days history"],
  ["Keep at most", "clipboard", "number items limit"],
  ["Scripts folder", "scripts", "raycast script commands own bash python add"],
  ["Tell me about new versions", "about", "update newer"],
  ["What is new", "about", "changes version"],
  ["Something is wrong", "about", "bug problem report help"],
  ["Source code", "about", "github open"],
];

type Found = { label: string; where: string; page: Page; icon: IconName; title?: string; item?: string };

export default function Settings(
  props: SettingsProps & {
    error: string;
    newerVersion: string | null;
    /** The name of an app or command to start at, if it is not empty. */
    at: string;
    onClose: () => void;
  },
) {
  const [page, setPage] = useState<Page>(props.at ? "shortcuts" : "general");
  /** What the list of apps and commands is searched for when it opens. */
  const [item, setItem] = useState(props.at);
  /** The title to scroll to on the page, which changes with every visit. */
  const [target, setTarget] = useState<{ title: string } | null>(null);
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<ResultItem[]>([]);
  const extensions = useExtensions(props.onError);
  const sectionRef = useRef<HTMLElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    api.items().then(setItems, (reason: unknown) => props.onError(String(reason)));
    // Tab then goes straight to the first setting.
    if (!props.at) sectionRef.current?.focus();
  }, []);
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      if (event.ctrlKey && event.key === "f") {
        event.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      } else if (event.key === "Escape") {
        event.preventDefault();
        props.onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [props.onClose]);

  // Some settings show up a moment after their page does.
  useEffect(() => {
    if (!target) return;
    let timer = 0;
    let tries = 0;
    const look = () => {
      const titles = sectionRef.current?.querySelectorAll("h2, h3") ?? [];
      const title = [...titles].find((one) => one.textContent === target.title);
      if (!title) {
        if (++tries < 10) timer = window.setTimeout(look, 50);
        return;
      }
      const row = title.closest(".row") ?? title;
      row.scrollIntoView({ block: "center" });
      row.classList.add("found");
      timer = window.setTimeout(() => row.classList.remove("found"), 1500);
    };
    look();
    return () => window.clearTimeout(timer);
  }, [target]);

  const installed = extensions.installed;
  const current = installed.find((extension) => `extension:${extension.id}` === page);
  useEffect(() => {
    // It was removed.
    if (extensions.ready && page.startsWith("extension:") && !current) setPage("extensions");
  }, [extensions.ready, page, current]);

  function open(next: Page, at?: { title?: string; item?: string }) {
    props.onError("");
    setQuery("");
    setPage(next);
    setItem(at?.item ?? "");
    setTarget(at?.title ? { title: at.title } : null);
    sectionRef.current?.scrollTo(0, 0);
  }

  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const matches = (text: string) => words.every((word) => text.toLowerCase().includes(word));
  const found: Found[] = [];
  if (words.length > 0) {
    for (const [id, label, icon] of [...PAGES, ["extensions", "Add extensions", "extension"] as const]) {
      if (matches(label)) found.push({ label, where: "Page", page: id, icon });
    }
    for (const [title, id, more] of SETTINGS) {
      const [, where, icon] = PAGES.find(([one]) => one === id)!;
      if (matches(`${title} ${more}`)) found.push({ label: title, where, page: id, icon, title });
    }
    for (const { id, name, keyword } of installed) {
      if (matches(`${name} ${keyword}`)) {
        found.push({ label: name, where: "Extension", page: `extension:${id}`, icon: "extension" });
      }
    }
    for (const one of items) {
      if (found.length >= 30) break;
      const id = settingsId(one);
      if (id && matches(`${one.title} ${props.settings.aliases[id] ?? ""}`)) {
        found.push({ label: one.title, where: "Alias and keys", page: "shortcuts", icon: "app", item: one.title });
      }
    }
  }
  const openFound = (one: Found) => {
    open(one.page, one);
    sectionRef.current?.focus();
  };

  const link = (id: Page, label: string, icon: IconName, off = false) => (
    <button
      aria-current={id === page ? "page" : undefined}
      className={off ? "off" : undefined}
      key={id}
      onClick={() => open(id)}
      type="button"
    >
      <Icon name={icon} /> <span className="one-line">{label}</span>
    </button>
  );
  const heading =
    current?.name ?? (page === "extensions" ? "Add extensions" : PAGES.find(([id]) => id === page)?.[1]);

  return (
    <div className="settings">
      <nav aria-label="Settings">
        <div className="nav-top">
          <button aria-label="Back to search" onClick={props.onClose} title="Back (Esc)" type="button">
            <Icon name="back" />
          </button>
          <input
            aria-label="Search the settings"
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event: ReactKeyboardEvent) => {
              if (event.key === "Enter" && found[0]) openFound(found[0]);
              if (event.key === "Escape" && query) {
                event.preventDefault();
                setQuery("");
              }
            }}
            placeholder="Search settings"
            ref={searchRef}
            spellCheck={false}
            value={query}
          />
        </div>
        <div className="nav-list">
          {words.length > 0 ? (
            <>
              {found.map((one) => (
                <button
                  className="nav-found"
                  key={`${one.page} ${one.where} ${one.label}`}
                  onClick={() => openFound(one)}
                  type="button"
                >
                  <Icon name={one.icon} />
                  <span>
                    <span className="one-line">{one.label}</span>
                    <small>{one.where}</small>
                  </span>
                </button>
              ))}
              {found.length === 0 && <p>Nothing matches.</p>}
            </>
          ) : (
            <>
              {PAGES.slice(0, -1).map(([id, label, icon]) => link(id, label, icon))}
              <h2>Extensions</h2>
              {installed.map(({ id, name }) =>
                link(`extension:${id}`, name, "extension", props.settings.extensionsOff.includes(id)),
              )}
              {link("extensions", "Add extensions", "install")}
              <h2>Ntem</h2>
              {link(...PAGES[PAGES.length - 1])}
            </>
          )}
        </div>
      </nav>
      <section className={page === "shortcuts" ? "fills" : undefined} ref={sectionRef} tabIndex={-1}>
        <h1>{heading}</h1>
        {props.error && (
          <p className="error" role="alert">
            {props.error}
          </p>
        )}
        {page === "general" && <GeneralPage {...props} />}
        {page === "search" && <SearchPage {...props} />}
        {page === "shortcuts" && <ShortcutsPage {...props} at={item} items={items} />}
        {page === "keyboard" && <KeyboardPage />}
        {page === "clipboard" && <ClipboardPage {...props} />}
        {page === "snippets" && <SnippetsPage onError={props.onError} />}
        {page === "scripts" && <ScriptsPage onError={props.onError} />}
        {page === "web" && <WebSearchPage {...props} />}
        {page === "about" && <AboutPage {...props} />}
        {page === "extensions" && <ExtensionsPage onError={props.onError} state={extensions} />}
        {current && (
          <ExtensionPage {...props} id={current.id} key={current.id} state={extensions} />
        )}
      </section>
    </div>
  );
}
