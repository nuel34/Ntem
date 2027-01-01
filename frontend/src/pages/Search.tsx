import { useState } from "react";
import { api } from "../api";
import { ConfirmButton, Row, Switch, type SettingsProps } from "../controls";

const EXAMPLES: Array<[string, string]> = [
  ["Something you copied", "clipboard invoice"],
  ["A saved snippet", "snippets sig"],
  ["A file or folder", "file report"],
  ["A web search", "g cats"],
  ["A sum", "24 * 16"],
  ["What is playing", "music spotify"],
  ["Volume", "volume 60%"],
  ["Screen brightness", "brightness 40%"],
];

export default function SearchPage(props: SettingsProps) {
  const [cleared, setCleared] = useState(false);
  return (
    <>
      <Row
        detail="Looks through names and text in your home folder. Hidden folders are left out."
        title="Find files"
      >
        <Switch
          checked={props.settings.searchFiles}
          label="Find files"
          onChange={(searchFiles) => void props.onChange({ searchFiles })}
        />
      </Row>
      <Row
        detail="Things you open often move up the list. Kept on this computer."
        title="Recent items"
      >
        <ConfirmButton
          disabled={cleared}
          onConfirm={() =>
            api.clearRecent().then(
              () => setCleared(true),
              (reason: unknown) => props.onError(String(reason)),
            )
          }
          question="Clear them?"
        >
          {cleared ? "Cleared" : "Clear"}
        </ConfirmButton>
      </Row>
      <h2>What you can type</h2>
      <dl className="keys">
        {EXAMPLES.map(([meaning, example]) => (
          <div key={meaning}>
            <dt>{meaning}</dt>
            <dd>
              <code>{example}</code>
            </dd>
          </div>
        ))}
      </dl>
    </>
  );
}
