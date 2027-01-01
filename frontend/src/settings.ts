export type ThemePreference = "system" | "light" | "dark";
export type Layout = "compact" | "normal";
export type WebShortcut = { keyword: string; name: string; url: string };
export type HotkeyModifier = "super" | "ctrl" | "alt" | "shift";
export type ClipboardRetentionDays = 1 | 7 | 30 | null;
export type ClipboardMaxItems = 100 | 500 | 1000 | null;

export type AppSettings = {
  version: number;
  onboardingComplete: boolean;
  hotkey: {
    modifiers: HotkeyModifier[];
    key: string;
  };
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
};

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

export function formatHotkey(hotkey: AppSettings["hotkey"]) {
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
  return [...modifiers, key].join(" + ");
}
