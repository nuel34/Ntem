import { useEffect, useState } from "react";
import { api, type ScriptMode, type Scripts } from "../api";
import { Row } from "../controls";
import { ResultIcon } from "../items";

const MODES: Record<ScriptMode, string> = {
  fullOutput: "Shows all it prints",
  compact: "Shows its last line",
  silent: "Tells its last line in a notification",
  inline: "Shows a line that is kept up to date",
  terminal: "Runs in a terminal",
};

export default function ScriptsPage({ onError }: { onError: (message: string) => void }) {
  const [loaded, setLoaded] = useState<Scripts | null>(null);
  useEffect(() => {
    const load = () => void api.scripts().then(setLoaded, (reason: unknown) => onError(String(reason)));
    load();
    // New files are picked up when the window gets the focus back.
    const timer = window.setInterval(load, 1500);
    return () => window.clearInterval(timer);
  }, []);

  return (
    <>
      <p className="intro">
        Put small scripts of your own in a folder, and they show up in the search. Script commands
        made for Raycast work too, unless they need a Mac. Scripts can do anything you can, so only
        add ones you trust.
      </p>
      <Row detail="New and changed files are picked up by themselves." title="Scripts folder">
        <button
          className="button"
          onClick={() => api.openScriptsFolder().catch((reason: unknown) => onError(String(reason)))}
          type="button"
        >
          Open folder
        </button>
      </Row>
      {loaded?.problems.map(([name, reason]) => (
        <div className="row" key={name}>
          <div>
            <h3>{name}</h3>
            <p className="error">{reason}</p>
          </div>
        </div>
      ))}
      {loaded?.scripts.map((script) => (
        <div className="row script" key={script.id}>
          <ResultIcon
            fallback="terminal"
            item={{
              title: script.title,
              subtitle: null,
              kind: { Script: { ...script, confirm: false, arguments: [] } },
            }}
          />
          <div>
            <h3>{script.title}</h3>
            <p>
              {[script.package, MODES[script.mode]].filter(Boolean).join("  ·  ")}
            </p>
          </div>
        </div>
      ))}
      {loaded && loaded.scripts.length === 0 && loaded.problems.length === 0 && (
        <p className="intro">There are none yet.</p>
      )}
    </>
  );
}
