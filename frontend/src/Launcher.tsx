import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, canManagePackages, canPaste, canSetShortcuts, type PackagePlan, type PackageProgress, type ResultItem } from "./api";
import Icon, { type IconName } from "./Icon";
import { COMMAND_ICONS, commandId, ResultIcon, settingsId } from "./items";
import ScriptScreen from "./ScriptScreen";
import { formatHotkey, readHotkey, type AppSettings, type Shortcut } from "./settings";


/** Commands that close everything, so they ask for a second Enter. */
const NEEDS_CONFIRMATION: Record<string, string> = {
  "system.reboot": "Press Enter again to restart",
  "system.shutdown": "Press Enter again to shut down",
};

/** What to ask before an item runs, for what is hard to undo. */
function questionFor(item: ResultItem) {
  if ("Wifi" in item.kind && item.kind.Wifi.state === "connected") {
    return "Press Enter again to disconnect";
  }
  if ("Script" in item.kind) {
    // One with something to fill in asks after that.
    const { confirm, arguments: fields } = item.kind.Script;
    return confirm && fields.length === 0 ? "Press Enter again to run it" : undefined;
  }
  return NEEDS_CONFIRMATION[commandId(item)];
}

type Description = { icon: IconName; label: string; action: string };

function describe({ kind }: ResultItem): Description {
  if ("Application" in kind) return { icon: "app", label: "App", action: "Open" };
  if ("File" in kind) {
    return kind.File.folder
      ? { icon: "folder", label: "Folder", action: "Open" }
      : { icon: "file", label: "File", action: "Open" };
  }
  if ("Wifi" in kind) {
    const connected = kind.Wifi.state === "connected";
    return { icon: "wifi", label: "Wi-Fi", action: connected ? "Disconnect" : "Connect" };
  }
  if ("Bluetooth" in kind) {
    const { connected } = kind.Bluetooth;
    return { icon: "bluetooth", label: "Device", action: connected ? "Disconnect" : "Connect" };
  }
  if ("Switch" in kind) {
    return { icon: "power", label: "Switch", action: kind.Switch.on ? "Turn on" : "Turn off" };
  }
  if ("Window" in kind) return { icon: "windows", label: "Window", action: "Switch" };
  if ("Package" in kind) {
    const { task, source } = kind.Package;
    if (task === "update") return { icon: "update", label: "", action: "Update" };
    if (task === "updateSome") return { icon: "package", label: source, action: "Update" };
    return task === "remove"
      ? { icon: "package", label: "Installed", action: "Uninstall" }
      : { icon: "package", label: source, action: "Install" };
  }
  if ("Detail" in kind) return { icon: "info", label: "", action: "Copy" };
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
  if ("Script" in kind) return { icon: "terminal", label: "Script", action: "Run" };
  if ("Player" in kind) {
    return { icon: "music", label: "", action: kind.Player.state === "playing" ? "Pause" : "Play" };
  }
  const id = kind.Command.id;
  if (id.startsWith("type:")) return { icon: "keyboard", label: "Keyword", action: "Use" };
  const own = id.startsWith("ntem.");
  return {
    icon: COMMAND_ICONS[id.split(":")[0]] ?? "app",
    label: own ? "Ntem" : id.startsWith("media.") ? "Music" : "System",
    action: id === "ntem.files-on" ? "Turn on" : id === "ntem.quit" ? "Quit" : own ? "Open" : "Run",
  };
}

/** Screens of their own, apart from apps and commands. */
/** Stands for all packages of a system like Arch. Single ones start with one "@". */
const SYSTEM = "@@system";

/** What ticking an update stands for. */
function tickName(item: ResultItem) {
  if (!("Package" in item.kind)) return "";
  return item.kind.Package.task === "updateSome" ? item.kind.Package.name : "";
}

/** What is about to change, as there is no terminal to show it. */
function Change({ item, plan, listed }: { item: ResultItem; plan: PackagePlan; listed: ResultItem[] }) {
  if (!("Package" in item.kind)) return null;
  const { task, name } = item.kind.Package;
  const waits = (source: string) =>
    listed.some(({ kind }) => "Package" in kind && kind.Package.source === source);
  const names = task === "updateSome" ? name.split(" ") : [];
  const takesSystem = names.includes(SYSTEM);
  const takesPart = !takesSystem && names.some((one) => one.startsWith("@"));
  const takesAur = names.some((one) => !one.startsWith("@")) && waits("AUR");
  const skipsSystem = !takesSystem && !takesPart && takesAur && waits("System");
  const others = plan.alsoRemoved;
  const notes = [
    task === "installAur" &&
      "Anyone can add packages to the AUR, and nobody checks them all. Below is what this one runs to be built and installed. Install it only if you trust that.",
    others.length > 0 &&
      `This also removes ${others.slice(0, 12).join(", ")}${
        others.length > 12 ? ` and ${others.length - 12} more` : ""
      }.`,
    takesPart &&
      "Updating only part of this system can stop apps from working. If that happens, update the rest as well.",
    skipsSystem &&
      "The system has updates too. If one of these stops working, update the system as well.",
    (takesAur || ((task === "update" || plan.withAur) && waits("AUR"))) &&
      "AUR packages are built with their makers' newest scripts, which Ntem does not show for updates.",
    plan.withAur && waits("AUR") && "Omarchy updates your AUR packages along with the system.",
    plan.download && `Downloads ${plan.download < 1e5 ? "less than 0.1" : (plan.download / 1e6).toFixed(plan.download < 1e7 ? 1 : 0)} MB.`,
    ((!takesSystem && takesAur) || (task === "update" && waits("AUR")) || (plan.withAur && waits("AUR"))) &&
      "The size of AUR packages can't be told beforehand.",
    plan.needsTerminal
      ? "This opens in a terminal, where your system asks for your password. Ntem never sees it."
      : "Your system asks for your password in a window of its own, so Ntem never sees it. The rest runs in the background, and Ntem tells you when it is done.",
  ];
  const title = `${describe(item).action} ${item.title}`;
  return (
    <div className="tips">
      <h2 className="group">{title}</h2>
      {notes.map((note) => note && <p className="change-note" key={note}>{note}</p>)}
      {plan.build && (
        <>
          {plan.build.others.length > 0 && (
            <p className="change-note">It also uses {plan.build.others.join(", ")}, and may need other AUR packages.</p>
          )}
          <button
            onClick={() => void api.openAurPage(name)}
            onMouseDown={(event) => event.preventDefault()}
            type="button"
          >
            Open its page on the AUR
          </button>
          {plan.build.scripts.map((script) => (
            <section key={script.name}>
              <h2 className="group">{script.name}</h2>
              <pre className="build-script">{script.text}</pre>
            </section>
          ))}
        </>
      )}
    </div>
  );
}

type View = "root" | "files" | "packages" | "uninstall" | "updates" | "windows" | "music" | "emoji" | "wifi" | "bluetooth" | "about";

const VIEWS: Record<
  Exclude<View, "root">,
  {
    /** What opens it when typed in the main search. */
    typed?: RegExp;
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
  packages: {
    typed: /^(?:install|pkg)\s(.*)$/i,
    placeholder: "Search software to install",
    empty: "Type the name of an app, or what it should do.",
    search: api.searchPackages,
  },
  uninstall: {
    typed: /^uninstall\s(.*)$/i,
    placeholder: "Search software to uninstall",
    empty: "",
    search: api.searchInstalled,
  },
  updates: {
    typed: /^updates?\s(.*)$/i,
    placeholder: "Search software to update",
    empty: "Everything is up to date.",
    search: api.searchUpdates,
  },
  windows: {
    typed: /^windows?\s(.*)$/i,
    placeholder: "Switch to an open window",
    empty: "No other windows are open.",
    search: api.searchWindows,
  },
  music: {
    typed: /^music\s(.*)$/i,
    placeholder: "Search what is playing",
    empty: "Nothing is playing. Start something in a music app or a browser.",
    search: api.searchMusic,
  },
  emoji: {
    typed: /^emojis?\s(.*)$/i,
    placeholder: "Search emoji",
    empty: "",
    search: api.searchEmoji,
  },
  wifi: {
    typed: /^wi-?fi\s(.*)$/i,
    placeholder: "Search Wi-Fi networks",
    empty: "",
    search: api.searchWifi,
  },
  bluetooth: {
    typed: /^(?:bluetooth|bt)\s(.*)$/i,
    placeholder: "Search paired Bluetooth devices",
    empty: "",
    search: api.searchBluetooth,
  },
  about: {
    placeholder: "Search details of this system",
    empty: "",
    search: api.searchAbout,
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

/** What Enter copies in order to be pasted somewhere. */
const isForPasting = ({ kind }: ResultItem) =>
  "ClipboardHistory" in kind || "Emoji" in kind || "Snippet" in kind;

/** Whether two lists mean the same thing by these, though its text may have changed. */
function isSame(left: ResultItem, right?: ResultItem) {
  if (!right) return false;
  if ("Player" in left.kind) {
    return "Player" in right.kind && left.kind.Player.id === right.kind.Player.id;
  }
  const id = settingsId(left);
  return id ? id === settingsId(right) : left.title === right.title;
}

const pathOf = ({ kind }: ResultItem) => ("File" in kind ? kind.File.path : "");

type Action = {
  label: string;
  keys?: string;
  icon: IconName;
  /** Asked before it runs, for what cannot be undone. */
  question?: string;
  /** Goes on in the panel, so the results stay as they are. */
  goesOn?: boolean;
  /** Starts a new group in the panel. */
  starts?: boolean;
  /** Hides Ntem afterwards; otherwise the results are read again. */
  closes?: boolean;
  run: () => Promise<unknown>;
};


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

/**
 * Tells whether the mouse really moved. Scrolling with the keyboard slides the
 * rows below a resting mouse, which counts as a move too, and would select
 * whatever row ends up there.
 */
function useMouseMoved() {
  const last = useRef<{ x: number; y: number } | null>(null);
  useEffect(() => {
    // The mouse may be anywhere when it comes back, without pointing at a row.
    const forget = () => (last.current = null);
    document.documentElement.addEventListener("mouseleave", forget);
    window.addEventListener("blur", forget);
    return () => {
      document.documentElement.removeEventListener("mouseleave", forget);
      window.removeEventListener("blur", forget);
    };
  }, []);
  return ({ screenX: x, screenY: y }: { screenX: number; screenY: number }) => {
    const before = last.current;
    last.current = { x, y };
    return before !== null && (before.x !== x || before.y !== y);
  };
}

export default function Launcher({
  settings,
  newerVersion,
  asked,
  onAsked,
  onChange,
  onShortcuts,
  onOpenSettings,
}: {
  settings: AppSettings;
  newerVersion: string | null;
  /** What a keyboard shortcut has just asked for. */
  asked: ResultItem | null;
  onAsked: () => void;
  onChange: (change: Partial<AppSettings>) => Promise<boolean>;
  /** Fails when the keys are taken. */
  onShortcuts: (shortcuts: Shortcut[]) => Promise<void>;
  /** Opens the settings, at the app or command with this name if there is one. */
  onOpenSettings: (name?: string) => void;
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
  const [actionQuery, setActionQuery] = useState("");
  const shownActions = (actions ?? []).filter(({ label }) =>
    actionQuery
      .toLowerCase()
      .split(/\s+/)
      .every((word) => label.toLowerCase().includes(word)),
  );
  // The item that the next keys pressed will open.
  const [recording, setRecording] = useState<ResultItem | null>(null);
  const [setsShortcuts, setSetsShortcuts] = useState(false);
  useEffect(() => void canSetShortcuts().then(setSetsShortcuts), []);
  // What is being done right now, such as connecting.
  const [busy, setBusy] = useState("");
  // What the last script said.
  const [notice, setNotice] = useState("");
  // The script that has the screen to itself, to fill something in or to read.
  const [script, setScript] = useState<ResultItem | null>(null);
  const keepsPlace = useRef(false);
  const [scanning, setScanning] = useState(false);
  // The network whose password is being typed.
  const [joining, setJoining] = useState<string | null>(null);
  const [password, setPassword] = useState("");
  // The change to the software that waits for a yes.
  const [change, setChange] = useState<{ item: ResultItem; plan: PackagePlan } | null>(null);
  const [progress, setProgress] = useState<PackageProgress | null>(null);
  const [passwordShown, setPasswordShown] = useState(false);
  const collapsed = compact && view === "root" && !query.trim() && !browsing;
  const upToDate = found?.query === query && found.view === view;
  const latestBusy = useRef("");
  latestBusy.current = busy;
  const [pasteWorks, setPasteWorks] = useState(false);
  useEffect(() => void canPaste().then(setPasteWorks), []);
  const pastes = pasteWorks && settings.pasteDirectly;
  const [managesPackages, setManagesPackages] = useState(false);
  useEffect(() => void canManagePackages().then(setManagesPackages), []);
  useEffect(() => {
    const stop = listen<PackageProgress>("ntem://packages", ({ payload }) => {
      setProgress(payload.running ? payload : null);
      setTicked([]);
      if (payload.failed) setError(payload.message);
      // What is installed has changed.
      if (!payload.running) setShown((count) => count + 1);
    });
    return () => void stop.then((unlisten) => unlisten());
  }, []);
  // Scripts that show a line have run again.
  useEffect(() => {
    const stop = listen("ntem://refresh", () => {
      keepsPlace.current = true;
      setShown((count) => count + 1);
    });
    return () => void stop.then((unlisten) => unlisten());
  }, []);
  const inputRef = useRef<HTMLInputElement>(null);
  const panelRef = useRef<HTMLInputElement>(null);
  const panelOpen = actions !== null || recording !== null;
  // The keyboard goes to the panel, and back to the search once it closes.
  useEffect(() => (panelRef.current ?? inputRef.current)?.focus(), [panelOpen, script]);
  const listRef = useRef<HTMLDivElement>(null);
  const panelListRef = useRef<HTMLDivElement>(null);
  // Finding updates takes seconds, in which the last list has no place here.
  const findsUpdates = view === "updates" && found?.view !== "updates";
  const items = findsUpdates ? [] : found?.items ?? [];
  // The updates chosen one by one.
  const [ticked, setTicked] = useState<string[]>([]);
  // All packages of the system, also while a search shows only some of them.
  const systemNames = useRef<string[]>([]);
  if (found?.view === "updates" && !found.query.trim()) {
    systemNames.current = found.items.map(tickName).filter((one) => one[0] === "@" && one !== SYSTEM);
  }
  const current = items[selected];
  const mouseMoved = useMouseMoved();
  // For lists that refresh by themselves, to stay on the same item.
  const latest = useRef({ found, current });
  latest.current = { found, current };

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
            const before = latest.current;
            const refreshed =
              (keepsPlace.current || ["wifi", "bluetooth", "updates", "music"].includes(view)) &&
              before.found?.view === view &&
              before.found.query === query;
            keepsPlace.current = false;
            const place = refreshed ? next.findIndex((item) => isSame(item, before.current)) : -1;
            setFound({ view, query, items: next, contentsAt: next.length });
            setSelected(Math.max(place, 0));
            if (place < 0) {
              setConfirming(false);
              setActions(null);
            }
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

  // The list shows at once; networks that came into reach follow.
  useEffect(() => {
    if (view !== "wifi") return;
    let cancelled = false;
    setScanning(true);
    api
      .rescanWifi()
      .catch(() => undefined)
      .then(() => {
        if (cancelled) return;
        setScanning(false);
        setShown((count) => count + 1);
      });
    return () => {
      cancelled = true;
      setScanning(false);
    };
  }, [view]);

  useEffect(() => {
    for (const list of [listRef.current, panelListRef.current]) {
      list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    }
  }, [selected, selectedAction, found?.query, found?.view]);

  useEffect(() => {
    const focus = () => (panelRef.current ?? inputRef.current)?.focus();
    focus();
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen("ntem://focus-search", () => {
      setActions(null);
      setRecording(null);
      inputRef.current?.focus();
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
    setRecording(null);
    setError("");
    setNotice("");
    setConfirming(false);
    inputRef.current?.focus();
  }

  function openView(next: View, text: string) {
    setView(next);
    setTicked([]);
    changeQuery(text);
  }

  function stopJoining() {
    setJoining(null);
    setChange(null);
    setPassword("");
    setPasswordShown(false);
  }

  /** Changes a connection and stays here to show how it went. */
  async function changeConnection(message: string, change: () => Promise<unknown>) {
    setBusy(message);
    setError("");
    setConfirming(false);
    try {
      await change();
      return true;
    } catch (reason) {
      setError(String(reason));
      return false;
    } finally {
      setBusy("");
      setShown((count) => count + 1);
    }
  }

  async function useConnection({ title, kind }: ResultItem) {
    if (latestBusy.current) return;
    if ("Switch" in kind) {
      const { device, on } = kind.Switch;
      await changeConnection(on ? "Turning on…" : "Turning off…", () => api.turnRadio(device, on));
    } else if ("Bluetooth" in kind) {
      const { path, connected } = kind.Bluetooth;
      await changeConnection(`${connected ? "Disconnecting" : "Connecting to"} ${title}…`, () =>
        api.connectBluetooth(path, !connected),
      );
    } else if ("Wifi" in kind) {
      const { id, state } = kind.Wifi;
      if (state === "connected") {
        if (id) await changeConnection(`Leaving ${title}…`, () => api.disconnectWifi(id));
      } else if (state === "secured") {
        setError("");
        setJoining(title);
      } else if (state === "enterprise") {
        setError("Join this one in your network settings once. After that it works from here.");
      } else {
        await changeConnection(`Connecting to ${title}…`, () => api.connectWifi(title, id, null));
      }
    }
  }

  /** Runs a script that has all it needs. */
  async function runScript(item: ResultItem, values: string[]) {
    if (!("Script" in item.kind)) return;
    const { id, mode } = item.kind.Script;
    const leaves = mode === "silent" || mode === "terminal";
    setError("");
    setConfirming(false);
    // This may take long, and something else can be done meanwhile.
    if (!leaves) setNotice(`Running “${item.title}”…`);
    try {
      const line = await api.runScript(id, values);
      if (leaves) {
        reset();
        await getCurrentWindow().hide();
      } else {
        setNotice(line ?? "");
        keepsPlace.current = true;
        setShown((count) => count + 1);
      }
    } catch (reason) {
      setNotice("");
      setError(String(reason));
    }
  }

  /** Tells a player what to do, and stays here to show it. */
  async function controlPlayer(id: string, what: "toggle" | "next" | "previous") {
    setError("");
    try {
      await api.controlPlayer(id, what);
    } catch (reason) {
      setError(String(reason));
    }
    setShown((count) => count + 1);
  }

  /** Shows what the AUR has in place of the packages listed now. */
  async function searchAur(text: string) {
    if (latestBusy.current) return;
    const asked = latest.current.found;
    setBusy("Asking the AUR…");
    setError("");
    try {
      const next = await api.searchAur(text);
      // Something else may have been typed by now.
      if (latest.current.found !== asked || !asked) return;
      setFound({ ...asked, items: next, contentsAt: next.length });
      setSelected(0);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy("");
    }
  }

  /** Shows what a change to the software would do, before it is made. */
  async function planChange(item: ResultItem) {
    if (latestBusy.current || !("Package" in item.kind)) return;
    const { task, name } = item.kind.Package;
    const asked = latest.current.found;
    setBusy("Looking at what would change…");
    setError("");
    try {
      const plan = await api.planPackage(task, name);
      if (latest.current.found === asked) setChange({ item, plan });
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy("");
    }
  }

  async function makeChange() {
    if (!change || busy || !("Package" in change.item.kind)) return;
    const { task, name } = change.item.kind.Package;
    setBusy(change.plan.needsTerminal ? "Starting…" : "Waiting for your permission…");
    setError("");
    try {
      const inTerminal = await api.changePackage(task, name);
      stopJoining();
      if (inTerminal) {
        reset();
        await getCurrentWindow().hide();
      }
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy("");
    }
  }

  async function join() {
    if (!joining || !password || busy) return;
    const joined = await changeConnection(`Connecting to ${joining}…`, () =>
      api.connectWifi(joining, null, password),
    );
    if (joined) stopJoining();
    else setPassword("");
  }

  /** Back to the main search, with nothing typed. */
  function reset() {
    stopJoining();
    setScript(null);
    setView("root");
    setTicked([]);
    changeQuery("");
    setBrowsing(false);
  }

  function select(index: number) {
    if (index === selected) return;
    setSelected(index);
    setConfirming(false);
    setError("");
  }

  const activate = useCallback(
    async (item: ResultItem) => {
      if ("Package" in item.kind) return await planChange(item);
      if ("Wifi" in item.kind || "Bluetooth" in item.kind || "Switch" in item.kind) {
        return useConnection(item);
      }
      if ("Player" in item.kind) return controlPlayer(item.kind.Player.id, "toggle");
      if ("Script" in item.kind) {
        const { mode, arguments: fields } = item.kind.Script;
        if (mode !== "fullOutput" && fields.length === 0) return runScript(item, []);
        setConfirming(false);
        return setScript(item);
      }
      const id = commandId(item);
      if (id === "ntem.wifi") return openView("wifi", "");
      if (id === "ntem.bluetooth") return openView("bluetooth", "");
      if (id === "ntem.settings") return onOpenSettings();
      if (id === "ntem.quit") return void api.quit();
      if (id === "ntem.files") return openView("files", "");
      if (id === "ntem.packages") return openView("packages", "");
      if (id === "ntem.uninstall") return openView("uninstall", "");
      if (id === "ntem.updates") return openView("updates", "");
      if (id.startsWith("ntem.packages:")) {
        return openView("packages", id.slice("ntem.packages:".length));
      }
      if (id.startsWith("ntem.aur:")) return searchAur(id.slice("ntem.aur:".length));
      if (id === "ntem.windows") return openView("windows", "");
      if (id === "ntem.music") return openView("music", "");
      if (id === "ntem.about") return openView("about", "");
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
        await api.launch(item, { paste: pastes && isForPasting(item) });
        reset();
        await getCurrentWindow().hide();
      } catch (reason) {
        setError(String(reason));
      }
    },
    [onChange, onOpenSettings, pastes],
  );

  // An app or command whose shortcut was pressed.
  useEffect(() => {
    if (!asked) return;
    onAsked();
    reset();
    // It then asks, as it would have after typing its name.
    // A script says something below the list, which the slim bar has none of.
    if (questionFor(asked) || "Script" in asked.kind) changeQuery(asked.title);
    if (!questionFor(asked)) void activate(asked);
  }, [asked]);

  /** What Enter does, in a word or two. */
  function enterLabel(item: ResultItem) {
    if (view === "updates") return ticked.length > 0 ? "Update ticked" : "Update all";
    return pastes && isForPasting(item) ? "Paste" : describe(item).action;
  }

  function shortcutActions(item: ResultItem): Action[] {
    const id = settingsId(item);
    if (!id) return [];
    const alias: Action = {
      label: settings.aliases[id] ? `Change the alias “${settings.aliases[id]}”` : "Set an alias",
      icon: "settings",
      goesOn: true,
      run: async () => onOpenSettings(item.title),
    };
    if (!setsShortcuts) {
      return [
        {
          label: "Copy command for a shortcut",
          icon: "keyboard",
          starts: true,
          closes: true,
          run: async () => api.copy(await api.shortcutCommand(id)),
        },
        alias,
      ];
    }
    const { shortcuts } = settings;
    const shortcut = shortcuts.find((one) => one.item === id);
    return [
      {
        label: shortcut ? "Change the keyboard shortcut" : "Set a keyboard shortcut",
        keys: shortcut && formatHotkey(shortcut.keys),
        icon: "keyboard",
        starts: true,
        goesOn: true,
        run: async () => setRecording(item),
      },
      ...(shortcut
        ? [
            {
              label: "Remove the keyboard shortcut",
              icon: "delete" as const,
              run: () => onShortcuts(shortcuts.filter((one) => one !== shortcut)),
            },
          ]
        : []),
      alias,
    ];
  }

  /** Takes the keys being pressed as the shortcut of `recording`. */
  async function record(event: React.KeyboardEvent, item: ResultItem) {
    event.preventDefault();
    if (event.repeat || busy) return;
    if (event.key === "Escape") {
      setRecording(null);
      setError("");
      return;
    }
    const keys = readHotkey(event.nativeEvent);
    if (!keys) return;
    if (typeof keys === "string") return setError(keys);
    const id = settingsId(item);
    setBusy("Setting the shortcut…");
    setError("");
    try {
      await onShortcuts([
        ...settings.shortcuts.filter((one) => one.item !== id),
        { keys, item: id, name: item.title },
      ]);
      setRecording(null);
    } catch (reason) {
      setError(`${String(reason)}. Try other keys.`);
    } finally {
      setBusy("");
    }
  }

  /** Everything that can be done with a result, what Enter does first. */
  function actionsFor(item: ResultItem): Action[] {
    const { icon } = describe(item);
    const own = view === "updates" || isInstalledAlready(item);
    return [
      {
        label: enterLabel(item),
        keys: "Enter",
        icon,
        question: own ? undefined : questionFor(item),
        run: async () => (own ? choose(item) : activate(item)),
      },
      ...moreActions(item),
      ...shortcutActions(item),
    ];
  }

  /** What else can be done with a result, besides what Enter does. */
  function moreActions(item: ResultItem): Action[] {
    const { kind } = item;
    if ("Application" in kind) {
      const { exec, id, actions: ways } = kind.Application;
      const { pinnedApps } = settings;
      const pinned = pinnedApps.includes(exec);
      return [
        ...ways.map(({ name }, index): Action => ({
          label: name,
          icon: "app",
          closes: true,
          run: () => api.launch(item, { action: index }),
        })),
        {
          label: pinned ? "Unpin" : "Pin to the top",
          icon: "pin",
          starts: true,
          run: () =>
            onChange({
              pinnedApps: pinned
                ? pinnedApps.filter((pin) => pin !== exec)
                : [...pinnedApps, exec],
            }),
        },
        ...(managesPackages
          ? [
              {
                label: "Uninstall",
                icon: "uninstall" as const,
                run: async () => openView("uninstall", await api.packageOfApp(id)),
              },
            ]
          : []),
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
    if ("Player" in kind) {
      const { id, name } = kind.Player;
      return [
        { label: "Next track", icon: "next", run: () => api.controlPlayer(id, "next") },
        { label: "Previous track", icon: "previous", run: () => api.controlPlayer(id, "previous") },
        {
          label: `Show ${name}`,
          icon: "windows",
          starts: true,
          closes: true,
          run: () => api.controlPlayer(id, "show"),
        },
      ];
    }
    if ("Script" in kind) {
      return [
        {
          label: "Open the scripts folder",
          icon: "folder",
          closes: true,
          run: api.openScriptsFolder,
        },
      ];
    }
    if ("Wifi" in kind && kind.Wifi.id) {
      const { id } = kind.Wifi;
      return [
        {
          label: "Forget this network",
          icon: "delete",
          question: "Press Enter again to forget it and its password",
          run: () => api.forgetWifi(id),
        },
      ];
    }
    // The one of the two that Enter does not do.
    const other: Action[] =
      pasteWorks && isForPasting(item)
        ? [
            {
              label: pastes ? "Copy without pasting" : "Paste",
              icon: "clipboard",
              closes: true,
              run: () => api.launch(item, { paste: !pastes }),
            },
          ]
        : [];
    if ("ClipboardHistory" in kind) {
      const { id } = kind.ClipboardHistory;
      return [
        ...other,
        {
          label: "Delete from history",
          icon: "delete",
          question: "Press Enter again to delete it",
          run: () => api.deleteClipboardItem(id),
        },
      ];
    }
    return other;
  }

  function openActions() {
    if (!current || !upToDate || change) return;
    if (collapsed) setBrowsing(true);
    setActions(actionsFor(current));
    setActionQuery("");
    setSelectedAction(0);
    setConfirming(false);
  }

  function closePanel() {
    setActions(null);
    setRecording(null);
    setConfirming(false);
    setError("");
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
      } else if (!action.goesOn) {
        setShown((count) => count + 1);
      }
    } catch (reason) {
      setError(String(reason));
    }
  }

  /** Ticks an update, or takes the tick away. */
  function tick(name: string) {
    const ofSystem = (one: string) => one.startsWith("@") && one !== SYSTEM;
    const others = ticked.filter((one) => !one.startsWith("@"));
    if (name === SYSTEM) {
      return setTicked(ticked.includes(SYSTEM) ? others : [...others, SYSTEM]);
    }
    if (!ofSystem(name)) {
      return setTicked(
        ticked.includes(name) ? ticked.filter((one) => one !== name) : [...ticked, name],
      );
    }
    // "System" is ticked exactly when all of its packages are.
    const all = systemNames.current;
    const before = ticked.includes(SYSTEM) ? all : ticked.filter(ofSystem);
    const now = before.includes(name) ? before.filter((one) => one !== name) : [...before, name];
    setTicked([...others, ...(all.every((one) => now.includes(one)) ? [SYSTEM] : now)]);
  }

  function isTicked(name: string) {
    return ticked.includes(name) || (name.startsWith("@") && ticked.includes(SYSTEM));
  }

  /** Installing and uninstalling each have a list of their own. */
  function isInstalledAlready(item: ResultItem) {
    return view === "packages" && "Package" in item.kind && item.kind.Package.task === "remove";
  }

  /** Updates what is ticked, or everything. */
  function update() {
    const some = ticked.length > 0;
    const title = !some
      ? "everything"
      : ticked.map((name) => (name === SYSTEM ? "the system" : name.replace("@", ""))).join(", ");
    void planChange({
      title,
      subtitle: null,
      kind: {
        Package: { name: ticked.join(" "), task: some ? "updateSome" : "update", source: "" },
      },
    });
  }

  function choose(item: ResultItem) {
    if (view === "updates") return update();
    if (isInstalledAlready(item)) {
      setError(`${item.title} is installed already. To remove it, type “uninstall ${item.title}”.`);
      return;
    }
    if (questionFor(item) && !confirming) {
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
        if (questionFor(next[0])) setConfirming(true);
        else await activate(next[0]);
      }
    } catch (reason) {
      setError(String(reason));
    }
  }

  function onKeyDown(event: React.KeyboardEvent) {
    if (event.nativeEvent.isComposing) return;
    if (recording) return void record(event, recording);
    const opensActions = event.ctrlKey && !event.altKey && event.key.toLowerCase() === "k";
    if (opensActions || (event.key === "Tab" && !event.shiftKey && !collapsed)) {
      event.preventDefault();
      if (event.repeat) return;
      if (actions) closePanel();
      else openActions();
      return;
    }
    if (actions && ["ArrowDown", "ArrowUp", "Enter", "Escape"].includes(event.key)) {
      event.preventDefault();
      if (event.key === "Enter") {
        const action = shownActions[selectedAction];
        if (action && !event.repeat) void runAction(action);
      } else if (event.key === "Escape") {
        if (confirming) setConfirming(false);
        else if (actionQuery) setActionQuery("");
        else closePanel();
      } else if (shownActions.length > 0) {
        const step = event.key === "ArrowDown" ? 1 : -1;
        setSelectedAction((selectedAction + step + shownActions.length) % shownActions.length);
        setConfirming(false);
      }
      return;
    }
    if (actions) {
      if (event.key === "Backspace" && !actionQuery && !event.repeat) closePanel();
      return;
    }
    const move = (step: number) => {
      event.preventDefault();
      if (collapsed) setBrowsing(true);
      else if (items.length > 0) select((selected + step + items.length) % items.length);
    };
    if (event.key === " " && view === "updates") {
      event.preventDefault();
      const name = current && tickName(current);
      if (name && !event.repeat) tick(name);
    } else if (event.key === "ArrowDown") move(1);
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

  const shortcutOf = (item: ResultItem) => {
    const id = settingsId(item);
    const shortcut = id && settings.shortcuts.find((one) => one.item === id);
    return shortcut ? formatHotkey(shortcut.keys) : "";
  };

  const files = found?.view === "files";
  const home = (found?.view ?? "root") === "root" && !found?.query.trim();
  const heading = (item: ResultItem, index: number) => {
    if (files) {
      if (!("File" in item.kind)) return "";
      if (index >= found.contentsAt) return "Inside files";
      return found.query.trim() ? "Names" : "Recent files";
    }
    if (found?.view === "packages" || found?.view === "uninstall") {
      if (found.query.trim()) return "";
      return found.view === "uninstall" ? "Installed" : "Set up by Omarchy";
    }
    if (found?.view === "updates") {
      if (!("Package" in item.kind)) return "";
      const { source } = item.kind.Package;
      return source;
    }
    if (home) {
      if (commandId(item).startsWith("ntem.")) return "Ntem";
      if ("Script" in item.kind && item.kind.Script.mode === "inline") return "Scripts";
      const pinned =
        "Application" in item.kind && settings.pinnedApps.includes(item.kind.Application.exec);
      return pinned ? "Pinned" : "Recent";
    }
    return "Calculation" in item.kind ? "Calculator" : "";
  };
  const passwordLabel = change ? "Press Enter to go on" : `Password for ${joining}`;
  const searchesClipboard = view === "root" && /^clipboard\b/i.test(query.trim());

  if (script) {
    return (
      <ScriptScreen
        item={script}
        onClose={() => setScript(null)}
        onLeave={async () => {
          reset();
          await getCurrentWindow().hide();
        }}
        onRun={(values) => {
          setScript(null);
          void runScript(script, values);
        }}
      />
    );
  }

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
        {joining !== null || change ? (
          <input
            key="password"
            ref={inputRef}
            aria-label={passwordLabel}
            autoComplete="off"
            autoFocus
            onChange={(event) => {
              setPassword(event.target.value);
              setError("");
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                if (!event.repeat) void (change ? makeChange() : join());
              } else if (event.key === "Escape" && !busy) {
                event.preventDefault();
                setError("");
                stopJoining();
              } else if (change && listRef.current) {
                const page = listRef.current.clientHeight - 40;
                const steps: Record<string, number> = { ArrowDown: 60, ArrowUp: -60, PageDown: page, PageUp: -page };
                if (!steps[event.key]) return;
                event.preventDefault();
                listRef.current.scrollBy({ top: steps[event.key] });
              }
            }}
            placeholder={passwordLabel}
            readOnly={busy !== "" || change !== null}
            spellCheck={false}
            type={passwordShown || change ? "text" : "password"}
            value={password}
          />
        ) : (
          <input
            key="search"
            autoFocus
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
                if (["packages", "uninstall", "updates"].includes(name) && !managesPackages) continue;
                const match = view === "root" && typed?.exec(text);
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
            readOnly={busy !== ""}
            role="combobox"
            spellCheck={false}
            value={query}
          />
        )}
        {collapsed && (
          <button
            aria-label="Settings"
            className="search-settings"
            onClick={() => onOpenSettings()}
            title="Settings (Ctrl+,)"
            type="button"
          >
            <Icon name="settings" />
          </button>
        )}
      </div>

      <div className="results" hidden={collapsed} id="results" ref={listRef} role="listbox">
        {change && <Change {...change} listed={items} />}
        {(change ? [] : items).map((item, index) => {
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
                  const name = view === "updates" && tickName(item);
                  if (name) {
                    select(index);
                    tick(name);
                  } else if (index === selected) choose(item);
                  else {
                    select(index);
                    if (!questionFor(item)) void activate(item);
                    else setConfirming(true);
                  }
                }}
                onMouseDown={(event) => event.preventDefault()}
                onMouseMove={(event) => mouseMoved(event) && select(index)}
                role="option"
              >
                {"Calculation" in item.kind ? (
                  <Calculation {...item.kind.Calculation} answer={item.title} note={item.subtitle} />
                ) : (
                  <>
                    {tickName(item) ? (
                      <span
                        aria-label={isTicked(tickName(item)) ? "Ticked" : "Not ticked"}
                        className={isTicked(tickName(item)) ? "tick on" : "tick"}
                        role="img"
                      />
                    ) : (
                      <ResultIcon fallback={icon} item={item} />
                    )}
                    <span className="result-title">{item.title}</span>
                    <span className="result-subtitle">{item.subtitle}</span>
                    {settings.aliases[settingsId(item)] && (
                      <code className="alias">{settings.aliases[settingsId(item)]}</code>
                    )}
                    {shortcutOf(item) && <kbd>{shortcutOf(item)}</kbd>}
                    <span className="result-label">{label}</span>
                  </>
                )}
              </div>
            </div>
          );
        })}

        {!change && !findsUpdates && home && found && !items.some((item, index) => ["Recent", "Pinned"].includes(heading(item, index))) && (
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

        {found && !findsUpdates && !home && !error && items.length === 0 && reading !== "busy" && (
          <p className="empty">
            {searchesClipboard
              ? "Nothing copied yet that matches."
              : found.view !== "root" && !found.query.trim()
              ? VIEWS[found.view].empty
              : `No matches for “${found?.query.trim()}”.`}
          </p>
        )}
      </div>

      {current && panelOpen && !change && (
        <>
          <div
            className="panel-outside"
            onMouseDown={(event) => {
              event.preventDefault();
              closePanel();
            }}
          />
          <div aria-label={`Actions for ${current.title}`} className="panel" role="dialog">
            <h2 className="group">{(recording ?? current).title}</h2>
            {recording ? (
              <div className="panel-keys">
                <p>{busy || "Press the keys"}</p>
                <span className={error ? "error" : ""} role="status">
                  {error ||
                    "Hold Super, Ctrl or Alt and press a key. If something else happens, your desktop uses those keys already."}
                </span>
              </div>
            ) : (
              <div className="panel-list" id="actions" ref={panelListRef} role="listbox">
                {shownActions.length === 0 && <p className="empty">No action like that.</p>}
                {shownActions.map((action, index) => (
                  <div
                    aria-selected={index === selectedAction}
                    className={action.starts && index > 0 ? "action starts" : "action"}
                    id={`action-${index}`}
                    key={action.label + index}
                    onClick={() => {
                      setSelectedAction(index);
                      void runAction(action);
                    }}
                    onMouseDown={(event) => event.preventDefault()}
                    onMouseMove={(event) => {
                      if (!mouseMoved(event) || index === selectedAction) return;
                      setSelectedAction(index);
                      setConfirming(false);
                    }}
                    role="option"
                  >
                    <Icon name={action.icon} />
                    {confirming && index === selectedAction ? (
                      <span className="action-question" role="status">
                        {action.question}
                      </span>
                    ) : (
                      <span className="action-label">{action.label}</span>
                    )}
                    {action.keys && <kbd>{action.keys}</kbd>}
                  </div>
                ))}
              </div>
            )}
            <input
              aria-activedescendant={recording ? undefined : `action-${selectedAction}`}
              aria-label={recording ? `Keys to open ${recording.title}` : "Search actions"}
              autoComplete="off"
              onChange={(event) => {
                setActionQuery(event.target.value);
                setSelectedAction(0);
                setConfirming(false);
                setError("");
              }}
              onKeyDown={onKeyDown}
              placeholder={recording ? "Esc to stop" : "Search actions"}
              readOnly={recording !== null}
              ref={panelRef}
              spellCheck={false}
              value={recording ? "" : actionQuery}
            />
          </div>
        </>
      )}

      <footer className="bar" hidden={collapsed}>
        <span className={error ? "bar-message error" : "bar-message"} role="status">
          {error ||
            (confirming &&
              !actions &&
              questionFor(current)) ||
            busy ||
            notice ||
            (scanning && "Looking for networks…") ||
            (!change && progress?.message) ||
            (findsUpdates && !error && "Looking for updates…") ||
            (reading === "busy" && "Looking inside files…") ||
            (reading === "partial" && "Not every file was read. Type more to narrow it down.") ||
            ""}
        </span>
        {joining !== null || change ? (
          !busy && (
            <>
              {!change && <button
                className="hint"
                onClick={() => {
                  setPasswordShown(!passwordShown);
                  inputRef.current?.focus();
                }}
                type="button"
              >
                {passwordShown ? "Hide password" : "Show password"}
              </button>}
              <span className="hint">
                {change ? describe(change.item).action : "Join"} <kbd>Enter</kbd>
              </span>
            </>
          )
        ) : (
          current &&
          !(confirming && !actions) && (
            <>
              {view === "updates" && tickName(current) && (
                <span className="hint">
                  {isTicked(tickName(current)) ? "Untick" : "Tick"} <kbd>Space</kbd>
                </span>
              )}
              {!isInstalledAlready(current) && <span className="hint">
                {enterLabel(current)} <kbd>Enter</kbd>
              </span>}
              <button
                className="hint"
                onClick={openActions}
                type="button"
              >
                Actions <kbd>Ctrl K</kbd>
              </button>
            </>
          )
        )}
        {newerVersion && view === "root" && !change && !confirming && (
          <button
            className="hint news"
            onClick={() =>
              api.openDownloadPage().then(
                () => getCurrentWindow().hide(),
                (reason: unknown) => setError(String(reason)),
              )
            }
            title="Open the download page"
            type="button"
          >
            Ntem {newerVersion} is out
          </button>
        )}
        <button className="hint" onClick={() => onOpenSettings()} type="button">
          Settings <kbd>Ctrl ,</kbd>
        </button>
      </footer>
    </>
  );
}
