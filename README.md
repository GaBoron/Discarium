<p align="center">
  <img src="src-tauri/icons/disc.svg" width="128" height="128" alt="Discarium 图标">
</p>

<h1 align="center">Discarium</h1>

<p align="center">面向 Windows 的本地音乐整理与歌词制作工具。</p>

<p align="center"><a href="https://github.com/GaBoron/Discarium/releases/tag/v0.2.0"><img src="docs/badges/release.svg" alt="v0.2.0"></a> <img src="docs/badges/windows.svg" alt="Windows x64"> <img src="docs/badges/rust.svg" alt="Rust 2024"> <img src="docs/badges/typescript.svg" alt="TypeScript"> <img src="docs/badges/tauri.svg" alt="Tauri 2"> <img src="docs/badges/react.svg" alt="React 19"> <a href="docs/使用说明.md"><img src="docs/badges/guide.svg" alt="使用指南"></a> <a href="docs/开发文档.md"><img src="docs/badges/development.svg" alt="开发文档"></a> <a href="https://github.com/GaBoron/Discarium/issues/new/choose"><img src="docs/badges/issues.svg" alt="问题反馈"></a> <a href="LICENSE"><img src="docs/badges/license.svg" alt="GPL-3.0"></a></p>

Discarium 将曲库管理、音频标签编辑、在线信息匹配、歌词格式转换和逐字打轴整合到一个独立的桌面应用中。它直接处理本地音乐文件，不依赖特定播放器，也不需要将音频上传至服务器。

## 快速开始

1. 在 [GitHub Releases](https://github.com/GaBoron/Discarium/releases/latest) 下载 `Discarium-<版本>.exe`，运行安装程序。当前提供 **Windows x64** 版本，建议使用默认的当前用户安装目录。
2. 首次启动会扫描系统音乐文件夹。进入「音乐文件夹」可添加其他存放音乐的目录。
3. 在「我的音乐」选择歌曲，编辑标签、封面或内嵌歌词；也可使用「在线匹配」查找缺失的信息。
4. 点击「保存标签」，核对变更并确认写入。校验成功后程序自动清理本次临时备份。

已安装用户可在「设置 → 检查更新」获取最新正式版本。下载后需运行安装程序。

## 主要功能

### 曲库与标签

- 递归扫描本地音乐文件夹，搜索、排序和筛选缺失标签、封面或歌词的歌曲。
- 按歌曲、歌手或专辑浏览曲库。支持编辑 13 项基础标签、内嵌歌词、封面和艺术家图片，也可批量修改多首歌曲的共同字段。
- 在本地分析 ReplayGain，预览并写入曲目与专辑增益、峰值，无需重新编码音频。
- 保存前预览差异，写入临时副本并回读验证；替换期间使用临时备份保护原件。

### 在线匹配与歌词

- 并行搜索多个平台的歌曲信息、封面与歌词，结合歌名、多歌手、专辑、时长、录音标识（ISRC / 平台 ID）与版本冲突规则综合排序，并区分录音匹配可信度与已验证歌词质量。
- 选中在线候选时按需补充平台公开的专辑/创作者/流派/语言/音轨等详情；逐项勾选或「只补缺失」应用到草稿，确认保存才会写入文件。
- 支持 LRC、Enhanced LRC、SPL、LYS、TTML 等歌词格式，并可导出 SRT、WebVTT、ASS、SSA 等字幕格式。转换前可预览内容及信息保留情况。

### 歌词制作

- 支持逐行、逐字打点，自动分词、拆词、合并、移动和整体时间偏移。
- 提供波形、频谱、BPM 节拍参考线、起止时间手柄和可自定义快捷键。
- 支持翻译、音译、对唱、背景人声及空拍，打轴结果可生成 TTML。
- 支持撤销、重做和本机打轴快照；可直接导出，也可应用至歌曲的内嵌歌词草稿。

## 在线来源

| 类型 | 支持来源 | 说明 |
| --- | --- | --- |
| 歌词与基础元数据 | AMLL、QQ 音乐、酷狗音乐、网易云音乐、LRCLIB、LunaBeat、Unison、汽水音乐、酷我音乐、Apple Music / lrc.red、PetitLyrics | 支持各平台公开可用的逐字（TTML/YRC/QRC/KRC/LRCX/WSY/lyricsfile）、翻译、音译、纯音乐识别及安全降级后备 |
| 额外元数据来源 | MusicBrainz、Apple Music（香港区、美国区、日本区） | MusicBrainz 支持录音、作品和发行信息补全与 Cover Art Archive 受控封面获取 |

在线查询需连接相应平台。不同来源提供的信息种类不完全一致，实际可用内容取决于匹配结果。网易云音乐、QQ 音乐、酷狗音乐与汽水音乐支持原文与翻译/音译的无损合并保留。

## 文档

| 文档 | 内容 |
| --- | --- |
| [使用指南](docs/使用说明.md) | 曲库与标签、在线匹配、歌词格式、打轴快捷键、文件保存与恢复 |
| [开发文档](docs/开发文档.md) | 技术结构、本地构建、测试及 Windows 安装包 |
| [版本记录](https://github.com/GaBoron/Discarium/releases) | 已发布版本与更新说明 |

支持简体中文与英文、浅色与深色界面。项目基于 Rust、Tauri、React 和 TypeScript 构建。

## 许可

Discarium 主体采用 [GNU General Public License v3.0](LICENSE) 发布。歌词预览的 [运动模块](lyric-motion) 保留 [AGPL-3.0-only](lyric-motion/LICENSE) 许可，移植自 GaBoron 的 [AMLL into SPW](https://github.com/GaBoron/AMLL-into-SPW/tree/ef66cb74e03b8d71fda3ab72fcb127018865e50f/native/core/src/time)，其浮起、长音强调和弹簧算法源自 SteveXMH 及贡献者维护的 [Apple Music-like Lyrics](https://github.com/amll-dev/applemusic-like-lyrics/tree/ca0f41d67882d936c0365ffd99c16841ea2fa39d/packages/core/src/lyric-player)。本项目将 JNI 接口替换为 WebAssembly 接口，并为 WebView 适配画面布局和滚动。
