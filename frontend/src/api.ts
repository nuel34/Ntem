import { invoke } from "@tauri-apps/api/core";
import type { AppSettings } from "./settings";

export type ResultKind =
  | {
      Application: {
        exec: string;
        icon: string | null;
        terminal: boolean;
        keywords: string[];
        id: string;
        actions: Array<{ name: string; exec: string }>;
        window_class: string | null;
      };
    }
  | { File: { path: string; folder: boolean } }
  | { Command: { id: string } }
  | { Emoji: { text: string } }
  | { Detail: { text: string } }
  | {
      Wifi: {
        id: string | null;
        state: "connected" | "saved" | "open" | "secured" | "enterprise";
      };
    }
  | { Bluetooth: { path: string; connected: boolean } }
  | { Switch: { device: "wifi" | "bluetooth"; on: boolean } }
  | { Window: { id: string; icon: string | null } }
  | { Calculation: { expression: string; value: number; names: [string, string] } }
  | {
      SystemControl: {
        action: { control: "Brightness" | "Volume"; percentage: number };
      };
    }
  | { ClipboardHistory: { id: number } }
  | { Web: { url: string } }
  | {
      Package: {
        name: string;
        task: PackageTask;
        /** Where it comes from, such as "Debian". */
        source: string;
      };
    }
  | {
      Extension: {
        id: string;
        action: { open: string } | { copy: string } | { run: string[] };
      };
    }
  | { Snippet: { id: number; keyword: string; content: string } }
  | {
      Script: {
        id: string;
        mode: ScriptMode;
        /** An emoji, or the full path of a picture. */
        icon: string | null;
        /** Whether to ask before it runs. */
        confirm: boolean;
        arguments: ScriptArgument[];
      };
    }
  | { Player: { id: string; name: string; state: "playing" | "paused" | "stopped" } };

export type ScriptMode = "fullOutput" | "compact" | "silent" | "inline" | "terminal";

/** Something to fill in before a script runs. */
export type ScriptArgument = {
  type: "text" | "password" | "dropdown";
  placeholder: string;
  optional: boolean;
  /** What a dropdown offers. */
  data: Array<{ title: string; value: string }>;
};

export type Scripts = {
  scripts: Array<{ id: string; title: string; package: string; mode: ScriptMode; icon: string | null }>;
  /** Files that could not be used, with the reason. */
  problems: Array<[string, string]>;
};

/** What a script whose output is shown has printed so far. */
export type ScriptOutput = { run: number; text: string; running: boolean; failed: boolean };

export type ResultItem = {
  title: string;
  subtitle: string | null;
  kind: ResultKind;
};

export type Snippet = {
  id: number;
  title: string;
  keyword: string;
  content: string;
  updatedAt: number;
};

export type Palette = {
  background: string;
  foreground: string;
  accent: string;
  dark: boolean;
};

export type Extensions = {
  extensions: Array<{
    id: string;
    name: string;
    keyword: string;
    description: string;
    /** Its version in Ntem's own list, if it was installed from there. */
    listed_version: number | null;
  }>;
  problems: Array<[string, string]>;
};

/** An extension that can be installed from Ntem's own list. */
export type ListedExtension = {
  id: string;
  name: string;
  keyword: string;
  description: string;
  author: string;
  version: number;
  command: string[];
  /** Programs it needs that are not on this computer. */
  missing: string[];
};

export type HotkeyStatus =
  | "initializing"
  | "portal_active"
  | "active"
  | "permission_denied"
  | "no_devices";

export const api = {
  settings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke("save_settings", { settings }),
  hotkeyStatus: () => invoke<HotkeyStatus>("get_hotkey_status"),
  palette: () => invoke<Palette | null>("desktop_palette"),
  autostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => invoke("set_autostart", { enabled }),
  clipboardCount: () => invoke<number>("clipboard_history_count"),
  clearClipboard: () => invoke("clear_clipboard_history"),
  deleteClipboardItem: (id: number) => invoke("delete_clipboard_item", { id }),
  showInFolder: (path: string) => invoke("show_in_folder", { path }),
  clearRecent: () => invoke("clear_recent_items"),
  extensions: () => invoke<Extensions>("list_extensions"),
  openExtensionsFolder: () => invoke("open_extensions_folder"),
  scripts: () => invoke<Scripts>("list_scripts"),
  openScriptsFolder: () => invoke("open_scripts_folder"),
  /** Gives the line to show, for scripts that show one. */
  runScript: (id: string, values: string[]) =>
    invoke<string | null>("run_script", { id, values }),
  /** Its output comes as `ntem://script`, with the number given here. */
  showScript: (id: string, values: string[], run: number) =>
    invoke("show_script", { id, values, run }),
  stopScript: (run: number) => invoke("stop_script", { run }),
  searchMusic: (query: string) => invoke<ResultItem[]>("search_music", { query }),
  controlPlayer: (player: string, what: "toggle" | "next" | "previous" | "show") =>
    invoke("control_player", { player, what }),
  extensionList: () => invoke<ListedExtension[]>("fetch_extension_list"),
  installExtension: (id: string) => invoke("install_extension", { id }),
  removeExtension: (id: string) => invoke("remove_extension", { id }),
  openExtensionCode: (id: string) => invoke("open_extension_code", { id }),
  /** The version that is out, if it is newer than this one. */
  newerVersion: () => invoke<string | null>("newer_version"),
  /** Every command and app. */
  items: () => invoke<ResultItem[]>("list_items"),
  version: () => invoke<string>("version"),
  openProjectPage: (page: "code" | "changes" | "problems") =>
    invoke("open_project_page", { page }),
  openDownloadPage: () => invoke("open_download_page"),
  /** What to run for an item in the keyboard settings of a desktop. */
  shortcutCommand: (item: string) => invoke<string>("shortcut_command", { item }),
  copy: (text: string) => invoke("copy_to_clipboard", { text }),
  snippets: () => invoke<Snippet[]>("list_snippets"),
  saveSnippet: (snippet: {
    id: number | null;
    title: string;
    keyword: string;
    content: string;
  }) => invoke<Snippet>("save_snippet", snippet),
  deleteSnippet: (id: number) => invoke("delete_snippet", { id }),
  search: (query: string) => invoke<ResultItem[]>("search_results", { query }),
  searchAbout: (query: string) => invoke<ResultItem[]>("search_about", { query }),
  searchEmoji: (query: string) => invoke<ResultItem[]>("search_emoji", { query }),
  searchPackages: (query: string) =>
    invoke<ResultItem[]>("search_packages", { query, installed: false }),
  searchInstalled: (query: string) =>
    invoke<ResultItem[]>("search_packages", { query, installed: true }),
  searchUpdates: (query: string) => invoke<ResultItem[]>("search_updates", { query }),
  searchAur: (query: string) => invoke<ResultItem[]>("search_aur", { query }),
  planPackage: (task: PackageTask, name: string) =>
    invoke<PackagePlan>("plan_package", { task, name }),
  openAurPage: (name: string) => invoke("open_aur_page", { name }),
  changePackage: (task: PackageTask, name: string) =>
    /** Tells whether a terminal was opened for it. */
    invoke<boolean>("change_package", { task, name }),
  packageOfApp: (id: string) => invoke<string>("package_of_app", { id }),
  searchWindows: (query: string) => invoke<ResultItem[]>("search_windows", { query }),
  searchWifi: (query: string) => invoke<ResultItem[]>("search_wifi", { query }),
  searchBluetooth: (query: string) => invoke<ResultItem[]>("search_bluetooth", { query }),
  rescanWifi: () => invoke("rescan_wifi"),
  connectWifi: (name: string, id: string | null, password: string | null) =>
    invoke("connect_wifi", { name, id, password }),
  disconnectWifi: (id: string) => invoke("disconnect_wifi", { id }),
  forgetWifi: (id: string) => invoke("forget_wifi", { id }),
  connectBluetooth: (path: string, connect: boolean) =>
    invoke("connect_bluetooth", { path, connect }),
  turnRadio: (device: string, on: boolean) => invoke("turn_radio", { device, on }),
  searchFiles: (query: string) => invoke<ResultItem[]>("search_files", { query }),
  searchContents: (query: string) =>
    invoke<{ items: ResultItem[]; complete: boolean }>("search_file_contents", { query }),
  /** `action` is the place of one of an app's `actions`; `paste` also pastes what is copied. */
  launch: (item: ResultItem, how: { action?: number; paste?: boolean } = {}) =>
    invoke("launch_result", { item, ...how }),
  quit: () => invoke("quit"),
};

const icons = new Map<string, Promise<string | null>>();

export type PackageTask = "install" | "installAur" | "installOmarchy" | "remove" | "update" | "updateSome";

/** What there is to know before a change to the software. */
export interface PackagePlan {
  alsoRemoved: string[];
  /** In bytes, where that can be told. */
  download: number | null;
  /** Updating the system takes the AUR along, whether it was chosen or not. */
  withAur: boolean;
  /** What a package of the AUR runs on this computer, to be read first. */
  build: { scripts: { name: string; text: string }[]; others: string[] } | null;
  /** The terminal then asks for the password, else a window of the system. */
  needsTerminal: boolean;
}

/** How a change to the software is going. */
export interface PackageProgress {
  message: string;
  running: boolean;
  failed: boolean;
}

/** What this system allows stays the same, so it is asked once. */
function askOnce(command: string) {
  let answer: Promise<boolean> | undefined;
  return () => (answer ??= invoke<boolean>(command).catch(() => false));
}

/** Whether Ntem can paste on this desktop. */
export const canPaste = askOnce("can_paste");
/** Whether Ntem can set keyboard shortcuts on this desktop. */
export const canSetShortcuts = askOnce("can_set_shortcuts");
/** Whether Ntem knows the package manager of this system. */
export const canManagePackages = askOnce("can_manage_packages");

/** An app's icon, asked for once and then remembered. */
export function appIcon(name: string) {
  let icon = icons.get(name);
  if (!icon) {
    icon = invoke<string | null>("app_icon", { name }).catch(() => null);
    icons.set(name, icon);
  }
  return icon;
}
