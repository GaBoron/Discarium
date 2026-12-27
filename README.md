# Discarium

Windows 本地音乐标签编辑器。启动时读取系统的音乐文件夹，包括重定向到 OneDrive 的目录。仅联机文件需先下载到本机。通过左侧文件夹按钮添加或移除扫描目录，移除目录不会删除歌曲。

- 设置中可切换浅色和深色、简体中文和英文。曲库支持按标题、歌手、专辑、文件名、时长或大小排序，方向和偏好保存在本机。
- 在曲库搜索框输入多个词，按文件名、歌曲名、歌手、专辑等信息组合查找。筛选菜单可查找缺少基础标签、封面或歌词的歌曲。
- 支持编辑 13 个基础字段、内嵌歌词文本及封面。直接导入导出保留原文。「格式转换」可预览并导出或应用到草稿。支持 LRC、Enhanced LRC、SPL、明文 YRC 和 QRC、常用 TTML、SRT 及 TXT。转换会移除额外元数据，纯文本须先打点才能输出带时间轴的格式。缺少结束时间时使用下一行起点或延长 3 秒。
- 在「内嵌歌词」中选择「搜索歌词」，从 AMLL、QQ 音乐、酷狗音乐、网易云音乐、LRCLIB、LunaBeat、Unison、汽水音乐、酷我音乐、Apple Music / lrc.red、PetitLyrics 搜索曲目，选择版本预览歌词后应用到草稿。
- 「制作歌词」在独立窗口打开内置的 AMLL TTML Tool，可编辑逐词时间、翻译、音译和对唱，点击「应用 TTML 到草稿」带回曲库。快捷入口「逐行打点」也在独立窗口打开，点击「完成」应用到草稿。支持粘贴分行文本、播放本地歌曲、逐行打点和撤销。可拖动进度条并选中任意行重打。播放格式取决于 WebView2，无法播放时可手动定位。草稿可直接导出 LRC，点击保存标签并确认后才会写入歌曲。
- 在线匹配支持上述 11 个来源、MusicBrainz 和 Apple Music 香港区、美国区、日本区。默认并行查询全部来源，分批显示并按时长差排序。AMLL 和 LunaBeat 的目录索引在内存中复用 6 小时。主动搜索会把关键词发送给所选平台并加载候选封面。可逐项选择或只补缺失，导入后仍需保存。
- 批量编辑适用于多首歌曲共用的基础字段。空白字段保留原值，写入前可预览受影响的文件，写入后逐首报告失败情况。

## 文件与恢复

建议使用当前用户默认安装目录。程序在可执行文件旁的 `cache` 目录维护不超过 64 MiB 的索引和缩略图，每次扫描重建有效记录。目录设置保存在 `%LOCALAPPDATA%\Discarium\folders.json`。设置页可强制重建缓存。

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

## 内置编辑器

[AMLL TTML Tool](https://github.com/amll-dev/amll-ttml-tool/tree/035e02026385dba29f1271f006775bb5e654389d) 前端及其 WebAssembly 模块位于 vendor/studio，版权归 Steve Xiao 和贡献者所有，遵循 [GPL-3.0](vendor/studio/LICENSE)。Discarium 于 2026-12-27 调整入口、界面主题、构建与桌面文件传递，去除网页统计、独立应用退出提示和 PWA 注册。用 npm run studio 构建开发资源，正式构建随 npm run build 完成。波形和音频工作线程依赖支持跨源隔离的 WebView2。
