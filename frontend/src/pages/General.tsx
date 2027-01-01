import { AutostartSetting, LayoutSetting, ShortcutSetting, ThemeSetting, type SettingsProps } from "../controls";

export default function GeneralPage(props: SettingsProps) {
  return (
    <>
      <ShortcutSetting {...props} />
      <AutostartSetting onError={props.onError} />
      <LayoutSetting {...props} />
      <ThemeSetting {...props} />
    </>
  );
}
