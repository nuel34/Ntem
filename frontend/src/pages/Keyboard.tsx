import { useEffect, useState } from "react";
import { canSetHyper } from "../api";
import { Choice, Row, Switch, type SettingsProps } from "../controls";
import type { HyperTap } from "../settings";

const KEYS: Array<[string, string]> = [
  ["Move through the results", "↑ ↓"],
  ["Open or copy the selected result", "Enter"],
  ["Actions for a result", "Ctrl K"],
  ["Clear the search, then hide Ntem", "Esc"],
  ["Open settings", "Ctrl ,"],
  ["Search the settings", "Ctrl F"],
];

export default function KeyboardPage({ settings, onChange }: SettingsProps) {
  const [hyperPossible, setHyperPossible] = useState(false);
  useEffect(() => void canSetHyper().then(setHyperPossible), []);
  return (
    <>
      {(hyperPossible || settings.hyperKey) && (
        <Row
          detail="Hold Caps Lock for Ctrl, Alt, Shift and Super at once, in every program. Shift + Caps Lock does what Caps Lock did."
          title="Hyper key"
        >
          <Switch
            checked={settings.hyperKey}
            label="Hyper key"
            onChange={(hyperKey) => void onChange({ hyperKey })}
          />
        </Row>
      )}
      {settings.hyperKey && (
        <Row detail="What Caps Lock does when you only tap it." title="Quick press">
          <Choice<HyperTap>
            label="Quick press"
            onChange={(hyperTap) => void onChange({ hyperTap })}
            options={[
              ["capitals", "Capitals on or off"],
              ["nothing", "Nothing"],
            ]}
            value={settings.hyperTap}
          />
        </Row>
      )}
      <h2>Keys in Ntem</h2>
      <dl className="keys">
        {KEYS.map(([meaning, keys]) => (
          <div key={meaning}>
            <dt>{meaning}</dt>
            <dd>
              <kbd>{keys}</kbd>
            </dd>
          </div>
        ))}
      </dl>
    </>
  );
}
