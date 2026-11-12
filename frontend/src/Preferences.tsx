import { useState, type KeyboardEvent } from "react";
import {
  formatHotkey,
  isSupportedHotkeyKey,
  type AppSettings,
  type HotkeyModifier,
  type ThemePreference,
} from "./settings";

type Props = {
  settings: AppSettings;
  onChange: (settings: AppSettings) => void;
};

const modifierOrder: HotkeyModifier[] = ["super", "ctrl", "alt", "shift"];

export default function Preferences({ settings, onChange }: Props) {
  const [recording, setRecording] = useState(false);
  const [captureMessage, setCaptureMessage] = useState("");

  function captureHotkey(event: KeyboardEvent<HTMLButtonElement>) {
    if (!recording) return;
    event.preventDefault();

    if (event.key === "Escape") {
      setRecording(false);
      setCaptureMessage("");
      return;
    }

    if (["Meta", "Control", "Alt", "Shift"].includes(event.key)) {
      setCaptureMessage("Press a modifier and a supported key together.");
      return;
    }

    if (!isSupportedHotkeyKey(event.code)) {
      setCaptureMessage("That key is not supported. Try a letter, number, or function key.");
      return;
    }

    const modifiers = modifierOrder.filter((modifier) => {
      switch (modifier) {
        case "super":
          return event.metaKey;
        case "ctrl":
          return event.ctrlKey;
        case "alt":
          return event.altKey;
        case "shift":
          return event.shiftKey;
      }
    });

    if (modifiers.length === 0) {
      setCaptureMessage("A launcher shortcut must include at least one modifier.");
      return;
    }

    onChange({
      ...settings,
      hotkey: { modifiers, key: event.code },
    });
    setRecording(false);
    setCaptureMessage("");
  }

  function changeTheme(theme: ThemePreference) {
    onChange({ ...settings, theme });
  }

  function handleThemeChange(value: string) {
    if (value === "system" || value === "light" || value === "dark") {
      changeTheme(value);
    }
  }

  return (
    <div className="preferences">
      <label className="preference">
        <span className="preference-label">Launcher hotkey</span>
        <span className="preference-description">
          Use a modifier such as Super, Ctrl, Alt, or Shift.
        </span>
        <button
          className={`hotkey-capture${recording ? " recording" : ""}`}
          onBlur={() => {
            if (recording) setRecording(false);
          }}
          onClick={() => {
            setCaptureMessage("");
            setRecording(true);
          }}
          onKeyDown={captureHotkey}
          type="button"
        >
          {recording ? "Press your shortcut..." : formatHotkey(settings.hotkey)}
        </button>
        {captureMessage && (
          <span className="capture-message" role="status">
            {captureMessage}
          </span>
        )}
      </label>

      <label className="preference" htmlFor="theme">
        <span className="preference-label">Appearance</span>
        <span className="preference-description">
          Follow your desktop theme or choose one for Vela.
        </span>
        <select
          id="theme"
          onChange={(event) => handleThemeChange(event.target.value)}
          value={settings.theme}
        >
          <option value="system">Match system</option>
          <option value="dark">Dark</option>
          <option value="light">Light</option>
        </select>
      </label>
    </div>
  );
}
