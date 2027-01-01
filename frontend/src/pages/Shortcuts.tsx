import { useEffect, useState, type KeyboardEvent } from "react";
import { api, canSetShortcuts, type ResultItem } from "../api";
import { Switch, type SettingsProps } from "../controls";
import { COMMAND_ICONS, commandId, ResultIcon, settingsId } from "../items";
import { formatHotkey, readHotkey } from "../settings";

type Filter = "all" | "commands" | "apps" | "changed";

const FILTERS: Array<[Filter, string]> = [
  ["all", "All"],
  ["commands", "Commands"],
  ["apps", "Apps"],
  ["changed", "Changed"],
];

function AliasField(props: { name: string; value: string; onSave: (alias: string) => Promise<boolean> }) {
  const [text, setText] = useState(props.value);
  useEffect(() => setText(props.value), [props.value]);

  async function save() {
    const alias = text.trim().toLowerCase();
    if (alias === props.value || !(await props.onSave(alias))) setText(props.value);
  }
  return (
    <input
      aria-label={`Alias of ${props.name}`}
      className="alias-field"
      maxLength={30}
      onBlur={() => void save()}
      onChange={(event) => setText(event.target.value)}
      onKeyDown={(event) => {
        if (event.key === "Enter") event.currentTarget.blur();
        if (event.key === "Escape" && text !== props.value) {
          event.preventDefault();
          setText(props.value);
        }
      }}
      placeholder="Add alias"
      spellCheck={false}
      value={text}
    />
  );
}

export default function ShortcutsPage(props: SettingsProps & { items: ResultItem[]; at: string }) {
  const { settings, onChange, onError, items } = props;
  const [query, setQuery] = useState(props.at);
  const [filter, setFilter] = useState<Filter>("all");
  const [recording, setRecording] = useState("");
  const [possible, setPossible] = useState(true);
  useEffect(() => void canSetShortcuts().then(setPossible), []);
  useEffect(() => {
    setQuery(props.at);
    setFilter("all");
  }, [props.at]);

  const { aliases, hidden, shortcuts } = settings;
  const keysOf = (id: string) => shortcuts.find((shortcut) => shortcut.item === id);
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const shown = items.filter((item) => {
    const id = settingsId(item);
    if (!id) return false;
    const isApp = "Application" in item.kind;
    if (filter === "commands" && isApp) return false;
    if (filter === "apps" && !isApp) return false;
    if (filter === "changed" && !aliases[id] && !keysOf(id) && !hidden.includes(id)) return false;
    const text = `${item.title} ${aliases[id] ?? ""}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
  // Shortcuts of apps that are gone can only be removed.
  const known = new Set(items.map(settingsId));
  const lost =
    items.length > 0 && filter !== "commands" && words.length === 0
      ? shortcuts.filter((shortcut) => !known.has(shortcut.item))
      : [];

  const removeKeys = (id: string) =>
    void onChange({ shortcuts: shortcuts.filter((shortcut) => shortcut.item !== id) });

  function record(event: KeyboardEvent, item: ResultItem) {
    const id = settingsId(item);
    if (recording !== id) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat) return;
    if (event.key === "Escape") return setRecording("");
    if (event.key === "Backspace" && !event.ctrlKey && !event.altKey && !event.metaKey) {
      setRecording("");
      if (keysOf(id)) removeKeys(id);
      return;
    }
    const keys = readHotkey(event.nativeEvent, settings.hyperKey);
    if (!keys) return;
    if (typeof keys === "string") return onError(keys);
    setRecording("");
    void onChange({
      shortcuts: [
        ...shortcuts.filter((shortcut) => shortcut.item !== id),
        { keys, item: id, name: item.title },
      ],
    });
  }

  return (
    <>
      <p className="intro">
        {possible
          ? "An alias is a short name to type in Ntem. Keys open something from anywhere."
          : "An alias is a short name to type in Ntem. This desktop sets keys itself: copy the command, and add it in your desktop’s keyboard settings."}
      </p>
      <div className="items-bar">
        <input
          aria-label="Search apps and commands"
          autoFocus={props.at !== ""}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Search apps and commands"
          spellCheck={false}
          value={query}
        />
        <div aria-label="Show" className="choice" role="group">
          {FILTERS.map(([id, label]) => (
            <button aria-pressed={filter === id} key={id} onClick={() => setFilter(id)} type="button">
              {label}
            </button>
          ))}
        </div>
      </div>
      <div className="items">
        {lost.map((shortcut) => (
          <div className="item" key={shortcut.item}>
            <span className="item-name">{shortcut.name} (no longer there)</span>
            <button className="button" onClick={() => removeKeys(shortcut.item)} type="button">
              Remove {formatHotkey(shortcut.keys)}
            </button>
          </div>
        ))}
        {shown.map((item) => {
          const id = settingsId(item);
          const keys = keysOf(id);
          const off = hidden.includes(id);
          return (
            <div className={off ? "item off" : "item"} key={id}>
              <ResultIcon fallback={COMMAND_ICONS[commandId(item)] ?? "app"} item={item} />
              <span className="item-name">{item.title}</span>
              <AliasField
                name={item.title}
                onSave={(alias) => {
                  const { [id]: _, ...others } = aliases;
                  return onChange({ aliases: alias ? { ...others, [id]: alias } : others });
                }}
                value={aliases[id] ?? ""}
              />
              {possible ? (
                <button
                  aria-label={`Keys for ${item.title}`}
                  className={`item-keys${recording === id ? " recording" : keys ? "" : " unset"}`}
                  onBlur={() => setRecording("")}
                  onClick={() => {
                    onError("");
                    setRecording(id);
                  }}
                  onKeyDown={(event) => record(event, item)}
                  title={keys ? "Press Backspace to remove them" : undefined}
                  type="button"
                >
                  {recording === id ? "Press the keys" : keys ? formatHotkey(keys.keys) : "Add keys"}
                </button>
              ) : (
                <button
                  className="item-keys"
                  onClick={() =>
                    void api
                      .shortcutCommand(id)
                      .then(api.copy)
                      .catch((reason: unknown) => onError(String(reason)))
                  }
                  type="button"
                >
                  Copy command
                </button>
              )}
              {id === "ntem.settings" ? (
                <span className="item-always" />
              ) : (
                <Switch
                  checked={!off}
                  label={`Show ${item.title} in the search`}
                  onChange={(show) =>
                    void onChange({
                      hidden: show ? hidden.filter((one) => one !== id) : [...hidden, id],
                    })
                  }
                />
              )}
            </div>
          );
        })}
        {items.length > 0 && shown.length === 0 && lost.length === 0 && (
          <p className="intro">Nothing matches.</p>
        )}
      </div>
    </>
  );
}
