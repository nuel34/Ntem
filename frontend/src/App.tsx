import { useCallback, useEffect, useState, type CSSProperties } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, type Palette, type ResultItem } from "./api";
import {
  AutostartSetting,
  ClipboardSwitch,
  LayoutSetting,
  NewVersionSetting,
  ShortcutSetting,
  ThemeSetting,
  type SettingsProps,
} from "./controls";
import Launcher from "./Launcher";
import Settings from "./Settings";
import type { AppSettings, Shortcut } from "./settings";

function Welcome(props: SettingsProps & { error: string; onDone: () => void }) {
  return (
    <div className="welcome">
      <h1>Welcome to Ntem</h1>
      <p>Open apps, find files and get back what you copied, all from the keyboard.</p>
      {props.error && (
        <p className="error" role="alert">
          {props.error}
        </p>
      )}
      <div className="welcome-settings">
        <ShortcutSetting {...props} />
        <AutostartSetting onError={props.onError} />
        <ClipboardSwitch {...props} />
        <LayoutSetting {...props} />
        <ThemeSetting {...props} />
        <NewVersionSetting {...props} />
      </div>
      <div className="actions">
        <button className="button primary" onClick={props.onDone} type="button">
          Start using Ntem
        </button>
      </div>
    </div>
  );
}

/** Black or white, whichever is easier to read on `colour`. */
function readableOn(colour: string) {
  const [red, green, blue] = [1, 3, 5].map((at) => parseInt(colour.slice(at, at + 2), 16));
  return red * 299 + green * 587 + blue * 114 > 140_000 ? "#000000" : "#ffffff";
}

export default function App() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [palette, setPalette] = useState<Palette | null>(null);
  const [newerVersion, setNewerVersion] = useState<string | null>(null);
<<<<<<< HEAD
  /** What a keyboard shortcut has just asked for. */
  const [asked, setAsked] = useState<ResultItem | null>(null);
=======
<<<<<<< HEAD
  /** What a keyboard shortcut has just asked for. */
  const [asked, setAsked] = useState<ResultItem | null>(null);
=======
>>>>>>> origin/main
>>>>>>> origin/main
  const [inSettings, setInSettings] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    // The window keeps its size around the slim bar; a click on the empty part closes it.
    const onMouseDown = (event: MouseEvent) => {
      if (event.target instanceof Element && !event.target.closest("main")) {
        void getCurrentWindow().hide();
      }
    };
    window.addEventListener("mousedown", onMouseDown);
    return () => window.removeEventListener("mousedown", onMouseDown);
  }, []);

  useEffect(() => {
    api.settings().then(setSettings, (reason: unknown) => setError(String(reason)));
    // Read again each time Ntem is shown, as the desktop theme may have changed.
    const readPalette = () => void api.palette().then(setPalette, () => setPalette(null));
    readPalette();
    window.addEventListener("focus", readPalette);
    return () => window.removeEventListener("focus", readPalette);
  }, []);

  // Not before the welcome, where it can be turned off.
  const looksForVersions = settings?.onboardingComplete && settings.tellNewVersions;
  useEffect(() => {
    if (!looksForVersions) return;
    let stopped = false;
    const look = () =>
      void api.newerVersion().then(
        (version) => !stopped && setNewerVersion(version),
        () => {}, // Not worth a message; it is tried again later.
      );
    look();
    window.addEventListener("focus", look);
    return () => {
      stopped = true;
      setNewerVersion(null);
      window.removeEventListener("focus", look);
    };
  }, [looksForVersions]);

  const openSettings = useCallback(() => {
    setError("");
    setInSettings(true);
  }, []);
  // The tray menu has an entry for them.
  useEffect(() => {
    const stop = listen("ntem://settings", openSettings);
    return () => void stop.then((unlisten) => unlisten());
  }, [openSettings]);
  useEffect(() => {
    const stop = listen<ResultItem>("ntem://open", ({ payload }) => {
      setInSettings(false);
      setAsked(payload);
    });
    return () => void stop.then((unlisten) => unlisten());
  }, []);
  const closeSettings = useCallback(() => setInSettings(false), []);

  async function change(changes: Partial<AppSettings>) {
    if (!settings) return false;
    const next = { ...settings, ...changes };
    setSettings(next);
    try {
      await api.saveSettings(next);
      setError("");
      return true;
    } catch (reason) {
      setSettings(settings);
      setError(`Could not save that change. ${String(reason)}`);
      return false;
    }
  }

  /** Fails when the desktop or another shortcut has the keys already. */
  async function changeShortcuts(shortcuts: Shortcut[]) {
    if (!settings) return;
    const next = { ...settings, shortcuts };
    await api.saveSettings(next);
    setSettings(next);
  }

  const theme = settings?.theme ?? "system";
  const colours = theme === "system" ? palette : null;
  const style = colours
    ? ({
        "--bg": colours.background,
        "--fg": colours.foreground,
        "--accent": colours.accent,
        "--on-accent": readableOn(colours.accent),
        colorScheme: colours.dark ? "dark" : "light",
      } as CSSProperties)
    : undefined;
  const shared = {
    error,
    onChange: change,
    onError: setError,
  };

  return (
    <main data-theme={theme} style={style}>
      {!settings ? (
        error && (
          <p className="error" role="alert">
            Could not load your settings: {error}
          </p>
        )
      ) : !settings.onboardingComplete ? (
        <Welcome
          {...shared}
          onDone={() => void change({ onboardingComplete: true })}
          settings={settings}
        />
      ) : inSettings ? (
        <Settings
          {...shared}
          newerVersion={newerVersion}
          onClose={closeSettings}
          settings={settings}
        />
      ) : (
        <Launcher
<<<<<<< HEAD
=======
<<<<<<< HEAD
>>>>>>> origin/main
          asked={asked}
          newerVersion={newerVersion}
          onAsked={() => setAsked(null)}
          onChange={change}
          onShortcuts={changeShortcuts}
<<<<<<< HEAD
=======
=======
          newerVersion={newerVersion}
          onChange={change}
>>>>>>> origin/main
>>>>>>> origin/main
          onOpenSettings={openSettings}
          settings={settings}
        />
      )}
    </main>
  );
}
