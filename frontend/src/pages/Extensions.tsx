import { useEffect, useState } from "react";
import { api, type Extensions, type ListedExtension } from "../api";
import { ConfirmButton, Row, Switch, type SettingsProps } from "../controls";

/** What is installed, and what can be. Kept by the settings window, as the sidebar shows it too. */
export function useExtensions(onError: (message: string) => void) {
  const [loaded, setLoaded] = useState<Extensions | null>(null);
  const [list, setList] = useState<ListedExtension[] | null>(null);
  const [listError, setListError] = useState("");
  const [busy, setBusy] = useState("");

  const load = () => api.extensions().then(setLoaded, (reason: unknown) => onError(String(reason)));
  useEffect(() => {
    void load();
    // New folders are picked up when the window gets the focus back.
    const timer = window.setInterval(() => void load(), 1500);
    return () => window.clearInterval(timer);
  }, []);

  const loadList = () => {
    setListError("");
    void api.extensionList().then(setList, (reason: unknown) => setListError(String(reason)));
  };
  const change = async (id: string, action: (id: string) => Promise<unknown>) => {
    setBusy(id);
    try {
      await action(id);
      await load();
      onError("");
    } catch (reason) {
      onError(String(reason));
    } finally {
      setBusy("");
    }
  };
  return {
    installed: loaded?.extensions ?? [],
    problems: loaded?.problems ?? [],
    ready: loaded !== null,
    list,
    listError,
    loadList,
    busy,
    install: (id: string) => change(id, api.installExtension),
    remove: (id: string) => change(id, api.removeExtension),
  };
}

export type ExtensionsState = ReturnType<typeof useExtensions>;

/** Asks for the list only once a page needs it. */
function useList(state: ExtensionsState) {
  useEffect(() => {
    if (!state.list) state.loadList();
  }, []);
}

function CodeButton({ id, onError }: { id: string; onError: (message: string) => void }) {
  return (
    <button
      className="button"
      onClick={() =>
        api.openExtensionCode(id).catch((reason: unknown) => onError(String(reason)))
      }
      type="button"
    >
      See code
    </button>
  );
}

export function ExtensionPage(props: SettingsProps & { state: ExtensionsState; id: string }) {
  const { state, id, settings } = props;
  useList(state);
  const extension = state.installed.find((one) => one.id === id);
  if (!extension) return null;
  const version = extension.listed_version;
  const listed = state.list?.find((one) => one.id === id);
  const { extensionsOff } = settings;
  return (
    <>
      <p className="intro">{extension.description}</p>
      <Row
        detail={
          <>
            Type <code>{extension.keyword}</code> in Ntem to use it.
          </>
        }
        title="Turned on"
      >
        <Switch
          checked={!extensionsOff.includes(id)}
          label="Turned on"
          onChange={(on) =>
            void props.onChange({
              extensionsOff: on ? extensionsOff.filter((one) => one !== id) : [...extensionsOff, id],
            })
          }
        />
      </Row>
      {version === null ? (
        <Row detail="Ntem never changes or removes it." title="Your own extension">
          <FolderButton onError={props.onError} />
        </Row>
      ) : (
        <>
          {listed && listed.version > version && (
            <Row detail="From Ntem's list of extensions." title="There is a newer version">
              <button
                className="button primary"
                disabled={state.busy !== ""}
                onClick={() => void state.install(id)}
                type="button"
              >
                {state.busy === id ? "Updating…" : "Update"}
              </button>
            </Row>
          )}
          <Row
            detail={listed ? `Made by ${listed.author}.` : "From Ntem's list of extensions."}
            title={`Version ${version}`}
          >
            <CodeButton id={id} onError={props.onError} />
            <ConfirmButton
              disabled={state.busy !== ""}
              onConfirm={() => void state.remove(id)}
              question="Remove it?"
            >
              Remove
            </ConfirmButton>
          </Row>
        </>
      )}
      {listed && listed.missing.length > 0 && (
        <p className="error">Needs {listed.missing.join(", ")}, which you don't have.</p>
      )}
    </>
  );
}

function FolderButton({ onError }: { onError: (message: string) => void }) {
  return (
    <button
      className="button"
      onClick={() =>
        api.openExtensionsFolder().catch((reason: unknown) => onError(String(reason)))
      }
      type="button"
    >
      Open folder
    </button>
  );
}

export default function ExtensionsPage(props: {
  state: ExtensionsState;
  onError: (message: string) => void;
}) {
  const { state, onError } = props;
  useList(state);
  const installed = new Set(state.installed.map((extension) => extension.id));
  const others = state.ready && state.list?.filter((extension) => !installed.has(extension.id));
  return (
    <>
      <p className="intro">
        Small programs that add their own results. They have the same access as any app you run, so
        only add ones you trust.
      </p>
      {state.problems.map(([id, reason]) => (
        <div className="row" key={id}>
          <div>
            <h3>{id}</h3>
            <p className="error">{reason}</p>
          </div>
        </div>
      ))}
      {state.listError && (
        <div className="row">
          <div>
            <p className="error">{state.listError}</p>
          </div>
          <button className="button" onClick={state.loadList} type="button">
            Try again
          </button>
        </div>
      )}
      {!state.list && !state.listError && <p className="intro">Getting the list…</p>}
      {others && others.length === 0 && (
        <p className="intro">You have every extension in the list.</p>
      )}
      {others &&
        others.map((extension) => (
          <div className="row" key={extension.id}>
            <div>
              <h3>
                {extension.name} <code>{extension.keyword}</code>
              </h3>
              <p>{extension.description}</p>
              <p>
                By {extension.author}. Runs <code>{extension.command.join(" ")}</code>
              </p>
              {extension.missing.length > 0 && (
                <p className="error">Needs {extension.missing.join(", ")}, which you don't have</p>
              )}
            </div>
            <div className="row-control">
              <CodeButton id={extension.id} onError={onError} />
              <button
                className="button"
                disabled={state.busy !== ""}
                onClick={() => void state.install(extension.id)}
                type="button"
              >
                {state.busy === extension.id ? "Installing…" : "Install"}
              </button>
            </div>
          </div>
        ))}
      <Row detail="Put one you made in the extensions folder." title="Your own">
        <FolderButton onError={onError} />
      </Row>
    </>
  );
}
