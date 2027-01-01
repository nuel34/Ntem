import { useEffect, useState, type KeyboardEvent, type ReactNode } from "react";
import { api, type HotkeyStatus } from "./api";
import {
  formatHotkey,
  isSupportedHotkeyKey,
  type AppSettings,
  type HotkeyModifier,
  type Layout,
  type ThemePreference,
} from "./settings";

export type SettingsProps = {
  settings: AppSettings;
  /** Saves the change; false means it was refused and undone. */
  onChange: (change: Partial<AppSettings>) => Promise<boolean>;
  onError: (message: string) => void;
};

export function Row(props: { title: string; detail?: ReactNode; children: ReactNode }) {
  return (
    <div className="row">
      <div>
        <h3>{props.title}</h3>
        {props.detail && <p>{props.detail}</p>}
      </div>
      <div className="row-control">{props.children}</div>
    </div>
  );
}

export function Switch(props: {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <button
      aria-checked={props.checked}
      aria-label={props.label}
      className="switch"
      onClick={() => props.onChange(!props.checked)}
      role="switch"
      type="button"
    />
  );
}

export function Choice<T>(props: {
  label: string;
  value: T;
  options: Array<[T, string]>;
  onChange: (value: T) => void;
}) {
  return (
    <div aria-label={props.label} className="choice" role="group">
      {props.options.map(([value, label]) => (
        <button
          aria-pressed={value === props.value}
          key={label}
          onClick={() => props.onChange(value)}
          type="button"
        >
          {label}
        </button>
      ))}
    </div>
  );
}

/** Asks for a second click, then goes back to normal if none comes. */
export function ConfirmButton(props: {
  children: string;
  question: string;
  disabled?: boolean;
  onConfirm: () => void;
}) {
  const [asking, setAsking] = useState(false);
  useEffect(() => {
    if (!asking) return;
    const timer = window.setTimeout(() => setAsking(false), 4000);
    return () => window.clearTimeout(timer);
  }, [asking]);

  return (
    <button
      className={asking ? "button danger" : "button"}
      disabled={props.disabled}
      onBlur={() => setAsking(false)}
      onClick={() => {
        if (asking) props.onConfirm();
        setAsking(!asking);
      }}
      type="button"
    >
      {asking ? props.question : props.children}
    </button>
  );
}

function CopyCommand({ command, onError }: { command: string; onError: (m: string) => void }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 2000);
    return () => window.clearTimeout(timer);
  }, [copied]);

  return (
    <div className="command">
      <code>{command}</code>
      <button
        className="button"
        onClick={() =>
          api.copy(command).then(
            () => setCopied(true),
            (reason: unknown) => onError(String(reason)),
          )
        }
        type="button"
      >
        {copied ? "Copied" : "Copy"}
      </button>
    </div>
  );
}

const MODIFIER_KEYS = ["Meta", "Super", "Control", "Alt", "Shift", "OS", "Hyper"];

function ShortcutRecorder({ settings, onChange }: SettingsProps) {
  const [recording, setRecording] = useState(false);
  const [message, setMessage] = useState("");

  function capture(event: KeyboardEvent<HTMLButtonElement>) {
    if (!recording) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") {
      setRecording(false);
      setMessage("");
      return;
    }
    if (MODIFIER_KEYS.includes(event.key)) return;
    if (!isSupportedHotkeyKey(event.code)) {
      setMessage("That key can't be used. Try Space, a letter, a number or F1 to F12.");
      return;
    }
    const held = (...names: string[]) =>
      names.some((name) => event.nativeEvent.getModifierState(name));
    const pressed: Array<[HotkeyModifier, boolean]> = [
      ["super", event.metaKey || held("Super", "Meta", "OS")],
      ["ctrl", event.ctrlKey],
      ["alt", event.altKey],
      ["shift", event.shiftKey],
    ];
    const modifiers = pressed.filter(([, on]) => on).map(([name]) => name);
    if (modifiers.length === 0) {
      setMessage("Hold Super, Ctrl, Alt or Shift as well.");
      return;
    }
    void onChange({ hotkey: { modifiers, key: event.code } });
    setRecording(false);
    setMessage("");
  }

  return (
    <Row
      detail={message || "Shows or hides Ntem from anywhere."}
      title="Keyboard shortcut"
    >
      <button
        className={recording ? "button recording" : "button"}
        onBlur={() => setRecording(false)}
        onClick={() => {
          setMessage("");
          setRecording(true);
        }}
        onKeyDown={capture}
        type="button"
      >
        {recording ? "Press the keys" : formatHotkey(settings.hotkey)}
      </button>
    </Row>
  );
}

export function ShortcutSetting(props: SettingsProps) {
  const [status, setStatus] = useState<HotkeyStatus>("initializing");
  useEffect(() => {
    let cancelled = false;
    const check = () =>
      void api
        .hotkeyStatus()
        .then((next) => {
          if (!cancelled) setStatus(next);
        })
        .catch(() => {});
    check();
    const timer = window.setInterval(check, 2000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, []);

  if (status !== "permission_denied" && status !== "no_devices") {
    return <ShortcutRecorder {...props} />;
  }
  return (
    <div className="row stacked">
      <div>
        <h3>Keyboard shortcut</h3>
        <p>
          Your desktop handles the shortcut for Ntem. In its keyboard settings, choose any keys
          and have them run this command:
        </p>
      </div>
      <CopyCommand command="ntem --toggle" onError={props.onError} />
    </div>
  );
}

export function LayoutSetting({ settings, onChange }: SettingsProps) {
  return (
    <Row
      detail={
        settings.layout === "compact"
          ? "A slim bar that grows as you type."
          : "The full window, with recent items."
      }
      title="Layout"
    >
      <Choice<Layout>
        label="Layout"
        onChange={(layout) => void onChange({ layout })}
        options={[
          ["compact", "Compact"],
          ["normal", "Normal"],
        ]}
        value={settings.layout}
      />
    </Row>
  );
}

export function ThemeSetting({ settings, onChange }: SettingsProps) {
  return (
    <Row title="Theme">
      <Choice<ThemePreference>
        label="Theme"
        onChange={(theme) => void onChange({ theme })}
        options={[
          ["system", "Match desktop"],
          ["dark", "Dark"],
          ["light", "Light"],
        ]}
        value={settings.theme}
      />
    </Row>
  );
}

export function AutostartSetting({ onError }: { onError: (message: string) => void }) {
  const [enabled, setEnabled] = useState(false);
  useEffect(() => {
    api.autostart().then(setEnabled, (reason: unknown) => onError(String(reason)));
  }, []);

  return (
    <Row detail="Waits in the background, so it opens at once." title="Start when you log in">
      <Switch
        checked={enabled}
        label="Start when you log in"
        onChange={(next) =>
          api.setAutostart(next).then(
            () => setEnabled(next),
            (reason: unknown) => onError(String(reason)),
          )
        }
      />
    </Row>
  );
}

export function NewVersionSetting({
  settings,
  newerVersion,
  onChange,
  onError,
}: SettingsProps & { newerVersion?: string | null }) {
  return (
    <Row
      detail="Asks GitHub at most once a day. Nothing is downloaded."
      title={newerVersion ? `Ntem ${newerVersion} is out` : "Tell me about new versions"}
    >
      {newerVersion && (
        <button
          className="button"
          onClick={() =>
            api.openDownloadPage().catch((reason: unknown) => onError(String(reason)))
          }
          type="button"
        >
          Download page
        </button>
      )}
      <Switch
        checked={settings.tellNewVersions}
        label="Tell me about new versions"
        onChange={(tellNewVersions) => void onChange({ tellNewVersions })}
      />
    </Row>
  );
}

export function ClipboardSwitch({ settings, onChange }: SettingsProps) {
  const history = settings.clipboardHistory;
  return (
    <Row
      detail="Saves what you copy on this computer. Skips what a password manager marks as secret, but not passwords copied from elsewhere."
      title="Keep clipboard history"
    >
      <Switch
        checked={history.captureEnabled}
        label="Keep clipboard history"
        onChange={(captureEnabled) =>
          void onChange({ clipboardHistory: { ...history, captureEnabled } })
        }
      />
    </Row>
  );
}
