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
  hotkeyStatus?: string;
  section?: "general" | "clipboard" | "all";
  clipboardHistoryCount?: number;
  onClearClipboardHistory?: () => void;
};

const modifierOrder: HotkeyModifier[] = ["super", "ctrl", "alt", "shift"];

const HOTKEY_PRESETS: Array<{
  label: string;
  modifiers: HotkeyModifier[];
  key: string;
}> = [
  { label: "Super + Space", modifiers: ["super"], key: "Space" },
  { label: "Ctrl + Space", modifiers: ["ctrl"], key: "Space" },
  { label: "Alt + Space", modifiers: ["alt"], key: "Space" },
];

const THEME_OPTIONS: Array<{
  value: ThemePreference;
  label: string;
  description: string;
}> = [
  { value: "system", label: "System", description: "Follow desktop" },
  { value: "dark", label: "Dark", description: "Low-glare dark" },
  { value: "light", label: "Light", description: "Crisp daylight" },
];

const RETENTION_OPTIONS: Array<{ value: ClipboardRetentionDays; label: string }> = [
  { value: 1, label: "1 day" },
  { value: 7, label: "7 days" },
  { value: 30, label: "30 days" },
  { value: null, label: "Forever" },
];

const LIMIT_OPTIONS: Array<{ value: ClipboardMaxItems; label: string }> = [
  { value: 100, label: "100" },
  { value: 500, label: "500" },
  { value: 1000, label: "1,000" },
  { value: null, label: "Unlimited" },
];

function hotkeyEquals(
  a: AppSettings["hotkey"],
  b: { modifiers: HotkeyModifier[]; key: string },
) {
  return (
    a.key === b.key &&
    a.modifiers.length === b.modifiers.length &&
    a.modifiers.every((mod, idx) => mod === b.modifiers[idx])
  );
}

export default function Preferences({
  settings,
  onChange,
  hotkeyStatus,
  section = "all",
  clipboardHistoryCount = 0,
  onClearClipboardHistory,
}: Props) {
  const [recording, setRecording] = useState(false);
  const [captureMessage, setCaptureMessage] = useState("");

  function captureHotkey(event: KeyboardEvent<HTMLButtonElement>) {
    if (!recording) return;
    event.preventDefault();
    event.stopPropagation();

    if (event.key === "Escape") {
      setRecording(false);
      setCaptureMessage("");
      return;
    }

    if (["Meta", "Super", "Control", "Alt", "Shift", "OS", "Hyper"].includes(event.key)) {
      setCaptureMessage("Press a modifier and a supported key together.");
      return;
    }

    if (!isSupportedHotkeyKey(event.code)) {
      setCaptureMessage("Unsupported key. Try Space, a letter, number, or F1–F12.");
      return;
    }

    const modifiers = modifierOrder.filter((modifier) => {
      switch (modifier) {
        case "super":
          return (
            event.metaKey ||
            event.getModifierState("Super") ||
            event.getModifierState("Meta") ||
            event.nativeEvent.getModifierState("OS")
          );
        case "ctrl":
          return event.ctrlKey || event.getModifierState("Control");
        case "alt":
          return event.altKey || event.getModifierState("Alt");
        case "shift":
          return event.shiftKey || event.getModifierState("Shift");
      }
    });

    if (modifiers.length === 0) {
      setCaptureMessage("Include at least one modifier (Super, Ctrl, Alt, or Shift).");
      return;
    }

    onChange({
      ...settings,
      hotkey: { modifiers, key: event.code },
    });
    setRecording(false);
    setCaptureMessage("");
  }

  const showGeneral = section === "all" || section === "general";
  const showClipboard = section === "clipboard";

  return (
    <div className="preferences">
      {showGeneral && (
        <>
          <section className="pref-card">
            <div className="pref-card-header">
              <div>
                <h2 className="preference-label">Launcher shortcut</h2>
                <p className="preference-description">
                  Toggle Vela from anywhere. Choose a preset or click to record your own.
                </p>
              </div>
              <span
                className={`status-pill status-${hotkeyStatus ?? "initializing"}`}
                title="Linux global hotkey listener status"
              >
                {hotkeyStatus === "portal_active"
                  ? "XDG Portal active"
                  : hotkeyStatus === "active"
                    ? "Listener active"
                    : hotkeyStatus === "permission_denied"
                      ? "Needs /dev/input access"
                      : hotkeyStatus === "no_devices"
                        ? "No input devices"
                        : "Checking..."}
              </span>
            </div>

            <div className="hotkey-row">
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
                <span className="hotkey-capture-value">
                  {recording ? "Press shortcut keys..." : formatHotkey(settings.hotkey)}
                </span>
                <span className="hotkey-capture-hint">
                  {recording ? "Esc to cancel" : "Click to record"}
                </span>
              </button>

              <div className="preset-group" role="group" aria-label="Shortcut presets">
                {HOTKEY_PRESETS.map((preset) => {
                  const active = hotkeyEquals(settings.hotkey, preset);
                  return (
                    <button
                      key={preset.label}
                      className={`pill-button${active ? " active" : ""}`}
                      onClick={() => {
                        setRecording(false);
                        setCaptureMessage("");
                        onChange({
                          ...settings,
                          hotkey: { modifiers: preset.modifiers, key: preset.key },
                        });
                      }}
                      type="button"
                    >
                      {preset.label}
                    </button>
                  );
                })}
              </div>
            </div>

            {captureMessage && (
              <p className="capture-message" role="status">
                {captureMessage}
              </p>
            )}

            {hotkeyStatus === "permission_denied" && (
              <div className="warning-banner" role="status">
                <strong>Global shortcuts blocked:</strong> Vela cannot read{" "}
                <code>/dev/input/event*</code>. Run{" "}
                <code>sudo usermod -aG input $USER</code> and log back in, or bind Vela in
                your desktop shortcut settings.
              </div>
            )}
          </section>

          <section className="pref-card">
            <div className="pref-card-header">
              <div>
                <h2 className="preference-label">Appearance</h2>
                <p className="preference-description">
                  Follow your Linux desktop theme or pick a fixed look.
                </p>
              </div>
            </div>

            <div className="theme-grid" role="radiogroup" aria-label="Appearance theme">
              {THEME_OPTIONS.map((option) => {
                const active = settings.theme === option.value;
                return (
                  <button
                    key={option.value}
                    aria-checked={active}
                    className={`theme-card${active ? " active" : ""}`}
                    onClick={() => onChange({ ...settings, theme: option.value })}
                    role="radio"
                    type="button"
                  >
                    <span className={`theme-swatch swatch-${option.value}`} aria-hidden="true">
                      <span className="swatch-bar" />
                      <span className="swatch-line" />
                    </span>
                    <span className="theme-card-title">{option.label}</span>
                    <span className="theme-card-desc">{option.description}</span>
                  </button>
                );
              })}
            </div>
          </section>
        </>
      )}

      {showClipboard && (
        <section aria-label="Clipboard history settings" className="pref-card">
          <div className="pref-card-header">
            <div>
              <h2 className="preference-label">Clipboard history</h2>
              <p className="preference-description">
                Store copied text, rich text, images, and file paths locally. Type{" "}
                <code>clipboard</code> in Vela to search them.
              </p>
            </div>
            <label className="switch-label">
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
              <span>{settings.clipboardHistory.captureEnabled ? "Enabled" : "Paused"}</span>
            </label>
          </div>

          <div className="pref-split">
            <div className="pref-field">
              <span className="field-label">Keep history for</span>
              <div className="pill-group" role="group" aria-label="Keep history for">
                {RETENTION_OPTIONS.map((option) => {
                  const active = settings.clipboardHistory.retentionDays === option.value;
                  return (
                    <button
                      key={option.label}
                      className={`pill-button${active ? " active" : ""}`}
                      onClick={() =>
                        onChange({
                          ...settings,
                          clipboardHistory: {
                            ...settings.clipboardHistory,
                            retentionDays: option.value,
                          },
                        })
                      }
                      type="button"
                    >
                      {option.label}
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="pref-field">
              <span className="field-label">Maximum items</span>
              <div className="pill-group" role="group" aria-label="Maximum history items">
                {LIMIT_OPTIONS.map((option) => {
                  const active = settings.clipboardHistory.maxItems === option.value;
                  return (
                    <button
                      key={option.label}
                      className={`pill-button${active ? " active" : ""}`}
                      onClick={() =>
                        onChange({
                          ...settings,
                          clipboardHistory: {
                            ...settings.clipboardHistory,
                            maxItems: option.value,
                          },
                        })
                      }
                      type="button"
                    >
                      {option.label}
                    </button>
                  );
                })}
              </div>
            </div>
          </div>

          <div className="clipboard-footer">
            <span className="preference-description">
              {clipboardHistoryCount === 0
                ? "No saved clipboard entries."
                : `${clipboardHistoryCount} saved ${clipboardHistoryCount === 1 ? "entry" : "entries"} stored locally.`}
            </span>
            <button
              className="secondary-button danger-button clear-history-button"
              disabled={clipboardHistoryCount === 0}
              onClick={() => onClearClipboardHistory?.()}
              type="button"
            >
              Clear history
            </button>
          </div>
        </section>
      )}
    </div>
  );
}
