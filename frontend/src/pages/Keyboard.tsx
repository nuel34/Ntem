const KEYS: Array<[string, string]> = [
  ["Move through the results", "↑ ↓"],
  ["Open or copy the selected result", "Enter"],
  ["Actions for a result", "Ctrl K"],
  ["Clear the search, then hide Ntem", "Esc"],
  ["Open settings", "Ctrl ,"],
  ["Search the settings", "Ctrl F"],
];

export default function KeyboardPage() {
  return (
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
  );
}
