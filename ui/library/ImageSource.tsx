import { Picker } from "../shared/Picker";
import { text as tr } from "../shared/locale";

const sources = ["网易云音乐", "QQ音乐"];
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
    <div className="line image-source">
      <b>{tr("来源")}</b>
      <Picker
        label={tr("来源")}
        disabled={disabled}
        options={sources.map(tr)}
        value={tr(source)}
        onChange={(label) => change(sources.find((s) => tr(s) === label)!)}
      />
    </div>
  );
}
