import { useEffect, useState } from "react";
import { appIcon, type ResultItem } from "./api";
import Icon, { type IconName } from "./Icon";

export const COMMAND_ICONS: Record<string, IconName> = {
  "ntem.files": "folder",
  "ntem.files-on": "folder",
  "ntem.wifi": "wifi",
  "ntem.bluetooth": "bluetooth",
  "ntem.packages": "install",
  "ntem.uninstall": "uninstall",
  "ntem.updates": "update",
  "ntem.aur": "package",
  "ntem.windows": "windows",
  "ntem.about": "info",
  "ntem.emoji": "smile",
  "ntem.clipboard": "clipboard",
  "ntem.snippets": "snippet",
  "ntem.settings": "settings",
  "ntem.quit": "power",
  "system.lock": "lock",
  "system.sleep": "moon",
  "system.reboot": "restart",
  "system.shutdown": "power",
};

/** The ID of an app or a command, which can have keys, an alias and a switch. */
export function settingsId(item: ResultItem) {
  if ("Application" in item.kind) return item.kind.Application.id;
  const id = commandId(item);
  // The others are not commands of their own, but ways to go on typing.
  return /^(ntem|system)\.[a-z]+$/.test(id) ? id : "";
}

export const commandId = (item?: ResultItem) =>
  item && "Command" in item.kind ? item.kind.Command.id : "";

export function ResultIcon({ item, fallback }: { item: ResultItem; fallback: IconName }) {
  const name =
    "Application" in item.kind
      ? item.kind.Application.icon
      : "Window" in item.kind
        ? item.kind.Window.icon
        : null;
  const [source, setSource] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setSource(null);
    if (name) {
      void appIcon(name).then((icon) => {
        if (!cancelled) setSource(icon);
      });
    }
    return () => {
      cancelled = true;
    };
  }, [name]);

  return (
    <span className="result-icon">
      {"Emoji" in item.kind ? (
        <span className="emoji">{item.kind.Emoji.text}</span>
      ) : source ? (
        <img alt="" onError={() => setSource(null)} src={source} />
      ) : (
        <Icon name={fallback} />
      )}
    </span>
  );
}
