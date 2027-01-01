import { useEffect, useState } from "react";
import { api } from "../api";
import { NewVersionSetting, Row, type SettingsProps } from "../controls";

const PAGES = [
  ["changes", "What is new", "What changed in each version."],
  ["problems", "Something is wrong", "Tell about a problem, or ask for something new."],
  ["code", "Source code", "Ntem is free and open. Anyone can read and change it."],
] as const;

export default function AboutPage(props: SettingsProps & { newerVersion: string | null }) {
  const [version, setVersion] = useState("");
  useEffect(() => {
    api.version().then(setVersion, (reason: unknown) => props.onError(String(reason)));
  }, []);
  return (
    <>
      <p className="intro">Version {version}</p>
      <NewVersionSetting {...props} />
      {PAGES.map(([page, title, detail]) => (
        <Row detail={detail} key={page} title={title}>
          <button
            className="button"
            onClick={() =>
              api.openProjectPage(page).catch((reason: unknown) => props.onError(String(reason)))
            }
            type="button"
          >
            Open page
          </button>
        </Row>
      ))}
    </>
  );
}
