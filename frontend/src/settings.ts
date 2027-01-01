export type ThemePreference = "system" | "light" | "dark";
export type Layout = "compact" | "normal";
export type WebShortcut = { keyword: string; name: string; url: string };
export type HotkeyModifier = "super" | "ctrl" | "alt" | "shift";
export type ClipboardRetentionDays = 1 | 7 | 30 | null;
export type ClipboardMaxItems = 100 | 500 | 1000 | null;

export type Hotkey = { modifiers: HotkeyModifier[]; key: string };
/** `item` is the ID of an app or a command. */
export type Shortcut = { keys: Hotkey; item: string; name: string };

export type AppSettings = {
  version: number;
  onboardingComplete: boolean;
  hotkey: Hotkey;
  theme: ThemePreference;
  clipboardHistory: {
    captureEnabled: boolean;
    retentionDays: ClipboardRetentionDays;
    maxItems: ClipboardMaxItems;
  };
  searchFiles: boolean;
  /** Paste copied items, emoji and snippets at once, not only copy them. */
  pasteDirectly: boolean;
  /** Ask GitHub once a day whether a newer Ntem is out. */
  tellNewVersions: boolean;
  layout: Layout;
  webShortcuts: WebShortcut[];
  /** The commands of apps that always come first, in order. */
  pinnedApps: string[];
  /** Keys that open an app or a command from anywhere. */
  shortcuts: Shortcut[];
  /** Holding Caps Lock is Ctrl, Alt, Shift and Super at once. */
  hyperKey: boolean;
  /** What a quick press of the Hyper key does. */
  hyperTap: HyperTap;
  /** Short names for apps and commands, by their ID. */
  aliases: Record<string, string>;
  /** The IDs of apps and commands that are left out of the results. */
  hidden: string[];
  /** The folder names of extensions that are turned off. */
  extensionsOff: string[];
};

export type HyperTap = "capitals" | "nothing";

const supportedKeys = new Set([
  "Space",
  "Enter",
  "Escape",
  "Tab",
  "Backspace",
  "Delete",
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  ...Array.from({ length: 26 }, (_, index) =>
    `Key${String.fromCharCode(65 + index)}`,
  ),
  ...Array.from({ length: 10 }, (_, index) => `Digit${index}`),
  ...Array.from({ length: 12 }, (_, index) => `F${index + 1}`),
]);

export function isSupportedHotkeyKey(key: string) {
  return supportedKeys.has(key);
}

const MODIFIER_KEYS = ["Meta", "Super", "Control", "Alt", "Shift", "OS", "Hyper"];

// On Linux, WebKit does not always tell whether Super is held, so that is kept here.
const SUPER_KEYS = ["Meta", "Super", "OS"];
let superHeld = false;
for (const type of ["keydown", "keyup"] as const) {
  window.addEventListener(
    type,
    ({ key, code }) => {
      if (SUPER_KEYS.includes(key) || /^(Meta|OS)(Left|Right)$/.test(code)) {
        superHeld = type === "keydown";
      }
    },
    true,
  );
}
window.addEventListener("blur", () => {
  superHeld = false;
});

/** The keys being pressed, or what is wrong with them; null while only holding Ctrl and such. */
export function readHotkey(event: KeyboardEvent, hyperKey: boolean): Hotkey | string | null {
  if (MODIFIER_KEYS.includes(event.key)) return null;
  if (!isSupportedHotkeyKey(event.code)) {
    return "That key can't be used. Try Space, a letter, a number or F1 to F12.";
  }
  const held = (...names: string[]) => names.some((name) => event.getModifierState(name));
  const pressed: Array<[HotkeyModifier, boolean]> = [
    // Nothing shows that Super is among the keys of a Hyper key.
    ["super", (hyperKey && event.ctrlKey && event.altKey && event.shiftKey) || superHeld || event.metaKey || held("Super", "Meta", "OS")],
    ["ctrl", event.ctrlKey],
    ["alt", event.altKey],
    ["shift", event.shiftKey],
  ];
  const modifiers = pressed.filter(([, on]) => on).map(([name]) => name);
  if (modifiers.length === 0) return "Hold Super, Ctrl, Alt or Shift as well.";
  return { modifiers, key: event.code };
}

export function formatHotkey(hotkey: Hotkey) {
  const modifierNames: Record<HotkeyModifier, string> = {
    super: "Super",
    ctrl: "Ctrl",
    alt: "Alt",
    shift: "Shift",
  };
  const modifiers = hotkey.modifiers.map((modifier) => modifierNames[modifier]);
  const key = hotkey.key.startsWith("Key")
    ? hotkey.key.slice(3)
    : hotkey.key.startsWith("Digit")
      ? hotkey.key.slice(5)
      : hotkey.key.replace("Arrow", "Arrow ");
  if (modifiers.length === 4) return `Hyper + ${key}`;
  return [...modifiers, key].join(" + ");
}
