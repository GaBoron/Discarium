import { RotateCcw } from "lucide-react";
import { duration, file, title, type Track } from "../model";
import { text as tr } from "../shared/locale";
import { Cover, Preference, Tabs } from "../shared/parts";
import { LibraryCover } from "./LibraryCover";

export function GainTrack({
  track,
  loudness,
}: {
  track: Track;
  loudness?: number | null;
}) {
  const name = file(track.path);
  const artist = track.fields.artist || track.fields.album || tr("未知歌手");
  return (
    <div className="gain-track line" data-tip={track.path}>
      {track.cover ? (
        <Cover path={track.path} src={track.cover} />
      ) : (
        <LibraryCover track={track} />
      )}
      <div className="grow">
        <b>{title(track)}</b>
        <div>{artist}</div>
      </div>
      {loudness != null ? (
        <strong>{loudness.toFixed(2)} LUFS</strong>
      ) : (
        <div className="info">
          <strong>{name.split(".").pop()?.toUpperCase()}</strong>
          {duration(track.seconds)}
        </div>
      )}
    </div>
  );
}

export const reference = -18;
export const minTarget = -30;
export const maxTarget = -5;

export function LoudnessControl({
  value,
  change,
  valid,
  disabled,
}: {
  value: string;
  change: (value: string) => void;
  valid: boolean;
  disabled: boolean;
}) {
  const target = valid ? Number(value) : reference;
  const percent = ((target - minTarget) / (maxTarget - minTarget)) * 100;
  const reset = tr("恢复参考响度") + " (−18 LUFS)";
  return (
    <Preference
      label={tr("目标响度")}
      detail={
        <>
          <input
            type="range"
            className="gain-range"
            min={minTarget}
            max={maxTarget}
            step="0.1"
            aria-label={tr("目标响度")}
            aria-valuetext={target + " LUFS"}
            style={{
              background:
                "linear-gradient(to right,var(--blue) " +
                percent +
                "%,var(--active) " +
                percent +
                "%)",
            }}
            value={target}
            disabled={disabled}
            onChange={(e) => change(e.target.value)}
          />
          {!valid && (
            <div id="gain-range" className="gain-error" role="alert">
              {tr("请输入 −30 到 −5 之间的数值")}
            </div>
          )}
        </>
      }
    >
      <button
        disabled={disabled || (valid && target === reference)}
        aria-label={reset}
        onClick={() => change(String(reference))}
      >
        <RotateCcw />
      </button>
      <label className="gain-value line">
        <input
          type="number"
          min={minTarget}
          max={maxTarget}
          step="0.1"
          value={value}
          disabled={disabled}
          aria-label={tr("目标响度")}
          aria-invalid={!valid}
          aria-describedby={valid ? undefined : "gain-range"}
          onChange={(e) => change(e.target.value)}
        />
        LUFS
      </label>
    </Preference>
  );
}

export function GainOptions({
  truePeak,
  setTruePeak,
  skip,
  setSkip,
  album,
  setAlbum,
  sameAlbum,
  disabled,
}: {
  truePeak: boolean;
  setTruePeak: (value: boolean) => void;
  skip: boolean;
  setSkip: (value: boolean) => void;
  album: boolean;
  setAlbum: (value: boolean) => void;
  sameAlbum: boolean;
  disabled: boolean;
}) {
  return (
    <>
      {sameAlbum && (
        <Preference label={tr("分析范围")}>
          <Tabs
            segmented={tr("分析范围")}
            labels={[tr("仅曲目"), tr("曲目和专辑")]}
            active={Number(album)}
            disabled={disabled}
            tips={["", tr("仅计算所选曲目")]}
            onChange={(i) => setAlbum(!!i)}
          />
        </Preference>
      )}
      <Preference label={tr("峰值类型")}>
        <Tabs
          segmented={tr("峰值类型")}
          tips={[tr("取采样点的最大幅度"), tr("包含采样点之间的估算峰值")]}
          labels={[tr("采样峰值"), tr("真实峰值")]}
          active={Number(truePeak)}
          disabled={disabled}
          onChange={(i) => setTruePeak(!!i)}
        />
      </Preference>
      {!album && (
        <Preference label={tr("已有标签")}>
          <Tabs
            segmented={tr("已有标签")}
            tips={["", tr("跳过已有有效增益和峰值的曲目")]}
            labels={[tr("重新分析"), tr("跳过有效项")]}
            active={Number(skip)}
            disabled={disabled}
            onChange={(i) => setSkip(!!i)}
          />
        </Preference>
      )}
    </>
  );
}
