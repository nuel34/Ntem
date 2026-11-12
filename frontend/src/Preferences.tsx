import { useState, type KeyboardEvent } from "react";
import {
  formatHotkey,
  isSupportedHotkeyKey,
  type AppSettings,
  type ClipboardMaxItems,
  type ClipboardRetentionDays,
  type HotkeyModifier,
  type ThemePreference,
} from "./settings";

type Props = {
  settings: AppSettings;
  onChange: (settings: AppSettings) => void;
  showClipboardSettings?: boolean;
  clipboardHistoryCount?: number;
  onClearClipboardHistory?: () => void;
};

const modifierOrder: HotkeyModifier[] = ["super", "ctrl", "alt", "shift"];

export default function Preferences({
  settings,
  onChange,
  showClipboardSettings = false,
  clipboardHistoryCount = 0,
  onClearClipboardHistory,
}: Props) {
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

  function changeClipboardRetention(value: string) {
    let retentionDays: ClipboardRetentionDays;
    switch (value) {
      case "1":
        retentionDays = 1;
        break;
      case "7":
        retentionDays = 7;
        break;
      case "30":
        retentionDays = 30;
        break;
      case "forever":
        retentionDays = null;
        break;
      default:
        return;
    }

    onChange({
      ...settings,
      clipboardHistory: { ...settings.clipboardHistory, retentionDays },
    });
  }

  function changeClipboardLimit(value: string) {
    let maxItems: ClipboardMaxItems;
    switch (value) {
      case "100":
        maxItems = 100;
        break;
      case "500":
        maxItems = 500;
        break;
      case "1000":
        maxItems = 1000;
        break;
      case "unlimited":
        maxItems = null;
        break;
      default:
        return;
    }

    onChange({
      ...settings,
      clipboardHistory: { ...settings.clipboardHistory, maxItems },
    });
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

      {showClipboardSettings && (
        <section aria-label="Clipboard history settings" className="clipboard-preferences">
          <h2>Clipboard history</h2>
          <label className="clipboard-toggle">
            <input
              checked={settings.clipboardHistory.captureEnabled}
              onChange={(event) =>
                onChange({
                  ...settings,
                  clipboardHistory: {
                    ...settings.clipboardHistory,
                    captureEnabled: event.target.checked,
                  },
                })
              }
              type="checkbox"
            />
            <span>Capture copied items</span>
          </label>
          <label className="preference" htmlFor="clipboard-retention">
            <span className="preference-label">Keep history for</span>
            <select
              id="clipboard-retention"
              onChange={(event) => changeClipboardRetention(event.target.value)}
              value={settings.clipboardHistory.retentionDays ?? "forever"}
            >
              <option value="1">1 day</option>
              <option value="7">7 days</option>
              <option value="30">30 days</option>
              <option value="forever">Keep forever</option>
            </select>
          </label>
          <label className="preference" htmlFor="clipboard-limit">
            <span className="preference-label">Maximum history items</span>
            <select
              id="clipboard-limit"
              onChange={(event) => changeClipboardLimit(event.target.value)}
              value={settings.clipboardHistory.maxItems ?? "unlimited"}
            >
              <option value="100">100 items</option>
              <option value="500">500 items</option>
              <option value="1000">1,000 items</option>
              <option value="unlimited">Unlimited</option>
            </select>
          </label>
          <p className="preference-description">
            Text, rich text, images, and file references are stored locally and may contain
            sensitive information. Save settings to pause capture before copying private items.
          </p>
          <button
            className="secondary-button clear-history-button"
            disabled={clipboardHistoryCount === 0}
            onClick={() => onClearClipboardHistory?.()}
            type="button"
          >
            Clear history ({clipboardHistoryCount})
          </button>
        </section>
      )}
    </div>
  );
}
