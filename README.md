# Discarium

Windows x64 用户可从 [GitHub Releases](https://github.com/GaBoron/Discarium/releases/latest) 下载 `Discarium-0.1.0.exe`，运行安装程序后即可使用。后续版本可在「设置」中点击「检查更新」。

Windows 本地音乐标签编辑器。启动时读取系统的音乐文件夹，包括重定向到 OneDrive 的目录。仅联机文件需先下载到本机。通过左侧文件夹按钮添加或移除扫描目录，移除目录不会删除歌曲。

- 设置中可切换浅色和深色、简体中文和英文。曲库支持按标题、歌手、专辑、文件名、时长或大小排序，方向和偏好保存在本机。
- 在曲库搜索框输入多个词，按文件名、歌曲名、歌手、专辑等信息组合查找。筛选菜单可查找缺少基础标签、封面或歌词的歌曲。
- 支持编辑 13 个基础字段、内嵌歌词文本及封面。「导出」和「格式转换」均可选择并预览 LRC、Enhanced LRC、SPL、Lyricify Syllable（LYS）、TTML、SRT、WebVTT、ASS、SSA 或 TXT。ASS 和 SSA 仅导出，明文 YRC、QRC 仅导入。原格式直接导出保留原文，转换会移除额外元数据。纯文本须先打点才能输出带时间轴的格式。缺少结束时间时使用下一行起点或延长 3 秒。
- 在「内嵌歌词」中选择「搜索歌词」，从 AMLL、QQ 音乐、酷狗音乐、网易云音乐、LRCLIB、LunaBeat、Unison、汽水音乐、酷我音乐、Apple Music / lrc.red、PetitLyrics 搜索曲目，选择版本预览歌词后应用到草稿。
- 「制作歌词」保留左侧导航，在主窗口右侧打开工作区。整行作为一个词即可逐行打点，也可拆分字词单独计时。点击「应用 TTML 到草稿」返回原曲目。播放格式取决于 WebView2，无法播放时可手动定位。草稿可直接导出 LRC，点击保存标签并确认后才会写入歌曲。
- 在线匹配支持上述 11 个来源、MusicBrainz 和 Apple Music 香港区、美国区、日本区。默认并行查询全部来源，分批显示并按时长差排序。AMLL 和 LunaBeat 的目录索引在内存中复用 6 小时。主动搜索会把关键词发送给所选平台并加载候选封面。可逐项选择或只补缺失，导入后仍需保存。
- 批量编辑适用于多首歌曲共用的基础字段。空白字段保留原值，写入前可预览受影响的文件，写入后逐首报告失败情况。

## 打轴

在左栏选择歌词行，双击行或词跳到对应时间。可用「分词」拆开当前行，或合并回整行。空格播放或暂停，D 标记当前字词并前进，F 标记刚打点的字词结束。重新选择字词后，F 调整所选词的结束时间。左右方向键微调 50 毫秒，按住 Shift 调整 1 秒。可在时间轴拖动所选词的起止手柄，也可直接输入毫秒值。Ctrl+Z 撤销，Ctrl+Y 重做。上下键换行，L 循环。顶部滑杆按钮可修改快捷键。歌曲名、歌手和专辑在「基本标签」中编辑。

「带标记的纯文本」可按交错行或分栏导入。默认用 `\` 分词，用 `|` 分隔原文、翻译和音译。行首 `<` 表示背景人声，`>` 表示对唱，可组合使用。启用空拍后，分词末尾每个 `^` 占一个打点位置，导出时省略空拍，TTML 保留间隔。字词工具可按光标位置拆词、合并相邻词或在保留时间点的情况下移动文字。行工具可换行、合并同声部行、移动、复制或清除计时。

「打轴历史」可手动保存和恢复未完成的工程，恢复操作可以撤销。本机跨歌曲共保留最近 12 份快照，每首歌只显示自己的记录。打点补偿以毫秒计，负值提前。输入 BPM 后，在播放位置对齐首拍可显示节拍参考线。

本地音频小于 128 MiB 且不超过 30 分钟时尝试绘制波形和频谱。解码不可用时保留时间刻度和手动定位。打轴应用会按可编辑的歌词字段重新生成 TTML，额外的 XML 扩展不会保留。

## 文件与恢复

建议使用当前用户默认安装目录。程序在可执行文件旁的 `cache` 目录维护不超过 64 MiB 的索引和缩略图，每次扫描重建有效记录。目录设置保存在 `%LOCALAPPDATA%\Discarium\folders.json`。音乐文件夹页可强制重建缓存。

写入前会编辑同目录临时副本并回读检查修改项，文件已发生变化或格式不支持时会中止。成功替换前保留形如 `歌曲.flac.大小-修改时间.discarium.bak` 的原件。可复制对应备份并将副本重命名为 `歌曲.flac` 恢复。备份可能占用较多空间，云盘也可能同步这些文件。备份由用户管理，不随索引清理。

## 开发

使用 Windows x64、Rust MSVC 工具链、Visual Studio C++ 构建工具、WebView2 和 Node.js 24。运行 `npm ci` 后，通过 `npm run dev` 调试，或用 `npm run package` 生成安装程序，输出至 `src-tauri/target/release/bundle/nsis/`。

Rust 的 `library` 模块管理目录和索引，`tags` 负责音频读写与备份，`online` 负责平台查询。前端在 `ui/model.ts` 定义调用接口和筛选规则，列表、编辑器、在线匹配、批量编辑分别维护。通用控件与动画在 `parts.tsx` 和 `coverMotion.ts`，样式在 `style.css`。

## 验证

用 `node --test test/model.mjs` 检查筛选和草稿差异。音频测试依赖 PATH 中的 FFmpeg，使用尚不存在的临时目录，保留生成的静音样例供检查。网络测试会请求各平台的公开元数据。

```powershell
$env:DISCARIUM_TEST_DIR = Join-Path $env:TEMP "discarium-$([guid]::NewGuid())"
cargo test --manifest-path src-tauri/Cargo.toml --release --test library roundtrip -- --ignored
cargo test --manifest-path src-tauri/Cargo.toml --release --test library metadata_search -- --ignored
```
