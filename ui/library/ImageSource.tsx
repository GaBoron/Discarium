import { Picker } from "../shared/Picker";
import { text as tr } from "../shared/locale";
import { portraitSources as sources } from "../lookup/sources";
export function ImageSource({
  source,
  disabled,
  change,
}: {
  source: string;
  disabled: boolean;
  change: (source: string) => void;
}) {
  return (
    <Picker
      label={tr("来源")}
      disabled={disabled}
      options={sources.map(tr)}
      value={tr(source)}
      onChange={(label) => change(sources.find((s) => tr(s) === label)!)}
    />
  );
}
