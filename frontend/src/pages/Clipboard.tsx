import { useEffect, useState } from "react";
import { api, canPaste } from "../api";
import { Choice, ClipboardSwitch, ConfirmButton, Row, Switch, type SettingsProps } from "../controls";
import type { ClipboardMaxItems, ClipboardRetentionDays } from "../settings";

export default function ClipboardPage(props: SettingsProps) {
  const history = props.settings.clipboardHistory;
  const [count, setCount] = useState(0);
  const [pastes, setPastes] = useState(false);
  useEffect(() => void canPaste().then(setPastes), []);
  useEffect(() => {
    api.clipboardCount().then(setCount, (reason: unknown) => props.onError(String(reason)));
  }, [history]);

  return (
    <>
      <ClipboardSwitch {...props} />
      {pastes && (
        <Row
          detail="Enter puts a copied item, emoji or snippet where you were typing. When off, it only copies it."
          title="Paste right away"
        >
          <Switch
            checked={props.settings.pasteDirectly}
            label="Paste right away"
            onChange={(pasteDirectly) => void props.onChange({ pasteDirectly })}
          />
        </Row>
      )}
      <Row title="Delete after">
        <Choice<ClipboardRetentionDays>
          label="Delete after"
          onChange={(retentionDays) =>
            void props.onChange({ clipboardHistory: { ...history, retentionDays } })
          }
          options={[
            [1, "1 day"],
            [7, "7 days"],
            [30, "30 days"],
            [null, "Never"],
          ]}
          value={history.retentionDays}
        />
      </Row>
      <Row title="Keep at most">
        <Choice<ClipboardMaxItems>
          label="Keep at most"
          onChange={(maxItems) =>
            void props.onChange({ clipboardHistory: { ...history, maxItems } })
          }
          options={[
            [100, "100"],
            [500, "500"],
            [1000, "1,000"],
            [null, "No limit"],
          ]}
          value={history.maxItems}
        />
      </Row>
      <Row
        detail={
          <>
            Type <code>clipboard</code> in the search box to find them.
          </>
        }
        title={count === 1 ? "1 item saved" : `${count.toLocaleString()} items saved`}
      >
        <ConfirmButton
          disabled={count === 0}
          onConfirm={() =>
            api.clearClipboard().then(
              () => setCount(0),
              (reason: unknown) => props.onError(String(reason)),
            )
          }
          question="Delete them all?"
        >
          Delete all
        </ConfirmButton>
      </Row>
    </>
  );
}
