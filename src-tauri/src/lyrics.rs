use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Line {
    pub words: Vec<Word>,
    pub translation: String,
    pub roman: String,
    pub duet: bool,
    pub bg: bool,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: Option<u64>,
    pub end: Option<u64>,
}
#[derive(Serialize)]
pub struct Document {
    pub format: &'static str,
    pub metadata: Vec<(String, String)>,
    pub lines: Vec<Line>,
}
fn single(text: &str, start: Option<u64>, end: Option<u64>) -> Line {
    Line {
        words: vec![Word {
            text: text.into(),
            start,
            end,
        }],
        ..Default::default()
    }
}

static STAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\[<](\d{1,4}:[0-5]\d(?:[.:]\d{1,3})?)[\]>]").unwrap());
static LYS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[([0-8])\]").unwrap());
static RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[(\d+),(\d+)\]").unwrap());
static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((\d+),(\d+)(?:,\d+)?\)").unwrap());
static META: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[[A-Za-z][\w-]*:.*\]$").unwrap());

fn millis(s: &str) -> Result<u64> {
    let s = s.trim().replace(',', ".");
    let mut total = 0.0;
    if let Some(ms) = s.strip_suffix("ms") {
        return Ok(ms.parse()?);
    }
    for v in s.trim_end_matches('s').split(':') {
        total = total * 60.0 + v.parse::<f64>()?;
    }
    ensure!((0.0..=604800.0).contains(&total), "时间超出范围");
    Ok((total * 1000.0).round() as u64)
}

pub fn detect(raw: &str) -> &'static str {
    let raw = raw.trim_start_matches('\u{feff}').trim_start();
    if raw.starts_with("<?xml") || raw.starts_with("<tt") {
        return "TTML";
    }
    if raw.starts_with("WEBVTT") {
        return "WebVTT";
    }
    if raw.lines().any(|line| line.contains(" --> ")) {
        return "SRT";
    }
    for line in raw.lines().map(str::trim) {
        if LYS.is_match(line) && TOKEN.is_match(line) {
            return "LYS";
        }
        if let Some(m) = RANGE.find(line) {
            return if line[m.end()..].starts_with('(') {
                "YRC"
            } else {
                "QRC"
            };
        }
        if let Some(m) = STAMP.find(line) {
            if line[m.end()..].contains('<')
                && STAMP.find_iter(line).any(|m| m.as_str().starts_with('<'))
            {
                return "Enhanced LRC";
            }
            if STAMP
                .find_iter(line)
                .any(|m| m.start() > 0 && !line[..m.start()].ends_with(']'))
            {
                return "SPL";
            }
        }
    }
    if STAMP.is_match(raw) { "LRC" } else { "TXT" }
}

fn timed(line: &str) -> Result<Vec<Line>> {
    let mut stamps = Vec::new();
    for c in STAMP.captures_iter(line) {
        let m = c.get(0).unwrap();
        let mut s = c[1].to_string();
        if s.matches(':').count() == 2 {
            let i = s.rfind(':').unwrap();
            s.replace_range(i..=i, ".");
        }
        stamps.push((m.start(), m.end(), millis(&s)?));
    }
    ensure!(stamps.first().is_some_and(|m| m.0 == 0), "存在未打点的行");
    let mut words = Vec::new();
    let mut repeats = Vec::new();
    for (i, &(_, offset, start)) in stamps.iter().enumerate() {
        let next = stamps.get(i + 1);
        let part = &line[offset..next.map_or(line.len(), |m| m.0)];
        if part.is_empty() {
            if next.is_some() && words.is_empty() && line[offset..].starts_with('[') {
                repeats.push(start);
            }
            continue;
        }
        words.push(Word {
            text: part.into(),
            start: Some(start),
            end: next.map(|m| m.2),
        });
    }
    if words.is_empty() {
        return Ok(vec![]);
    }
    let mut lines = Vec::new();
    for time in repeats {
        lines.push(single(&words[0].text, Some(time), None));
    }
    lines.push(Line {
        words,
        ..Default::default()
    });
    Ok(lines)
}

fn karaoke(line: &str, yrc: bool) -> Result<Line> {
    let voice = LYS.captures(line).map(|c| c[1].parse::<u8>().unwrap());
    let head = RANGE
        .find(line)
        .or_else(|| LYS.find(line))
        .context("无效逐字歌词")?;
    let body = &line[head.end()..];
    let mut words = vec![];
    let mut last = 0;
    let mut tokens = TOKEN.captures_iter(body).peekable();
    while let Some(c) = tokens.next() {
        let m = c.get(0).unwrap();
        let start: u64 = c[1].parse()?;
        let end = start.checked_add(c[2].parse()?).context("时间超出范围")?;
        let text = if yrc {
            &body[m.end()
                ..tokens
                    .peek()
                    .map_or(body.len(), |v| v.get(0).unwrap().start())]
        } else {
            &body[last..m.start()]
        };
        last = m.end();
        words.push(Word {
            text: text.into(),
            start: Some(start),
            end: Some(end),
        });
    }
    ensure!(
        !words.is_empty() && (yrc || last == body.len()),
        "无效逐字歌词"
    );
    Ok(Line {
        words,
        bg: voice.is_some_and(|v| v >= 6),
        duet: voice.is_some_and(|v| v % 3 == 2),
        ..Default::default()
    })
}

fn xml_lines(raw: &str, metadata: &mut Vec<(String, String)>) -> Result<Vec<Line>> {
    let xml = roxmltree::Document::parse(raw)?;
    ensure!(xml.root_element().has_tag_name("tt"), "无效 TTML");
    let attr_local = |node: roxmltree::Node, key: &str| {
        node.attributes()
            .find(|a| a.name() == key)
            .map(|a| a.value().to_owned())
            .unwrap_or_default()
    };
    let is_role = |val: &str, names: &[&str]| {
        let lower = val.to_ascii_lowercase();
        names.iter().any(|n| lower == *n)
    };
    for node in xml.descendants().filter(|n| n.has_tag_name("meta")) {
        if let (Some(key), Some(value)) = (node.attribute("key"), node.attribute("value")) {
            metadata.push((key.into(), value.into()));
        }
    }
    // Collect Apple Music / lrc.red linked <translations> and <transliterations> by `for` key.
    let mut linked_translations = std::collections::HashMap::<String, String>::new();
    let mut linked_romans = std::collections::HashMap::<String, String>::new();
    for node in xml.descendants().filter(|n| n.has_tag_name("text")) {
        let target_key = attr_local(node, "for");
        if target_key.is_empty() {
            continue;
        }
        let value: String = node
            .descendants()
            .filter(|n| n.is_text() || n.has_tag_name("br"))
            .map(|n| if n.is_text() { n.text().unwrap_or_default() } else { "\n" })
            .collect();
        let trimmed = value.trim().to_owned();
        if trimmed.is_empty() {
            continue;
        }
        if node.ancestors().any(|a| a.has_tag_name("translation")) {
            linked_translations.entry(target_key).or_insert(trimmed);
        } else if node.ancestors().any(|a| a.has_tag_name("transliteration")) {
            linked_romans.entry(target_key).or_insert(trimmed);
        }
    }
    let mut lines = vec![];
    for p in xml.descendants().filter(|n| n.has_tag_name("p")) {
        let p_role = attr_local(p, "role");
        if is_role(&p_role, &["x-credit", "translation", "x-translation", "romanization", "transliteration", "x-roman"]) {
            continue;
        }
        let mut cues = [Line::default(), Line::default()];
        for n in p
            .descendants()
            .filter(|n| n.is_text() || n.has_tag_name("br"))
        {
            let text = if n.is_text() {
                n.text().unwrap_or_default()
            } else {
                "\n"
            };
            if text.trim().is_empty() && text.contains('\n') && n.is_text() {
                continue;
            }
            let parents = || {
                n.ancestors()
                    .take_while(|v| *v != p)
                    .filter(|v| v.is_element())
            };
            let bg = is_role(&p_role, &["x-bg", "background"])
                || parents().any(|v| is_role(&attr_local(v, "role"), &["x-bg", "background"]));
            let cue = &mut cues[bg as usize];
            cue.bg = bg;
            cue.duet = attr_local(p, "agent") == "v2";
            if parents().any(|v| is_role(&attr_local(v, "role"), &["x-translation", "translation"])) {
                cue.translation.push_str(text);
                continue;
            }
            if parents().any(|v| {
                is_role(
                    &attr_local(v, "role"),
                    &["x-roman", "romanization", "transliteration", "x-rt", "x-rt-before", "x-rt-after"],
                )
            }) {
                cue.roman.push_str(text);
                continue;
            }
            if text.trim().is_empty()
                && let Some(prev) = cue.words.last_mut()
            {
                prev.text.push_str(text);
                continue;
            }
            let time = |key: &str| {
                parents()
                    .find_map(|v| v.attribute(key))
                    .or_else(|| p.attribute(key))
                    .map(millis)
                    .transpose()
            };
            cue.words.push(Word {
                text: text.into(),
                start: time("begin")?,
                end: time("end")?,
            });
        }
        let p_key = attr_local(p, "key");
        if !p_key.is_empty() {
            if cues[0].translation.is_empty()
                && let Some(tr) = linked_translations.get(&p_key)
            {
                cues[0].translation = tr.clone();
            }
            if cues[0].roman.is_empty()
                && let Some(rm) = linked_romans.get(&p_key)
            {
                cues[0].roman = rm.clone();
            }
        }
        lines.extend(cues.into_iter().filter(|l| !l.words.is_empty()));
    }
    Ok(lines)
}

fn subtitles(raw: &str) -> Result<Vec<Line>> {
    let raw = raw.replace("\r\n", "\n");
    let mut lines = vec![];
    for block in raw.split("\n\n").map(str::trim).filter(|s| !s.is_empty()) {
        let mut rows = block.lines();
        let first = rows.next().unwrap();
        let range = if first.contains("-->") {
            first
        } else {
            rows.next().context("无效 SRT")?
        };
        let (start, end) = range.split_once("-->").context("无效 SRT")?;
        lines.push(single(
            &rows.collect::<Vec<_>>().join("\n"),
            Some(millis(start)?),
            Some(millis(end)?),
        ));
    }
    Ok(lines)
}

// Match separate provider tracks by timestamp. Keep simultaneous voices distinct
// and use TTML so the translation stays attached when the studio opens it.
pub fn with_translation(original: &str, translated: &str) -> String {
    fn merge(original: &str, translated: &str) -> Option<String> {
        let mut translations = std::collections::HashMap::new();
        for row in translated.lines() {
            for line in timed(row.trim()).unwrap_or_default() {
                let word = &line.words[0];
                if !word.text.trim().is_empty() {
                    translations.insert(word.start?, word.text.trim().to_owned());
                }
            }
        }
        if translations.is_empty() {
            return None;
        }
        let mut doc = parse(original).ok()?;
        if doc.format != "LRC" {
            return None;
        }
        let mut matched = false;
        for line in &mut doc.lines {
            let word = &line.words[0];
            if let Some(text) = translations.remove(&word.start?) {
                if text != word.text.trim() {
                    line.translation = text;
                    matched = true;
                }
            }
        }
        if !matched {
            return None;
        }
        render(&doc.lines, "TTML").ok()
    }
    merge(original, translated).unwrap_or_else(|| original.to_owned())
}

pub fn parse(raw: &str) -> Result<Document> {
    let raw = raw.trim_start_matches('\u{feff}').trim();
    let format = detect(raw);
    let mut metadata = vec![];
    let mut lines = match format {
        "TTML" => xml_lines(raw, &mut metadata)?,
        "SRT" => subtitles(raw)?,
        "WebVTT" => {
            let mut rows = subtitles(raw.split_once('\n').context("无效 SRT")?.1.trim())?;
            for row in &mut rows {
                let text = &mut row.words[0].text;
                *text = text
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&");
            }
            rows
        }
        _ => {
            let mut rows = vec![];
            for row in raw.lines().map(str::trim).filter(|v| !v.is_empty()) {
                if format != "TXT" && META.is_match(row) {
                    continue;
                }
                match format {
                    "TXT" => rows.push(single(row, None, None)),
                    "QRC" | "YRC" | "LYS" => rows.push(karaoke(row, format == "YRC")?),
                    _ => rows.extend(timed(row)?),
                }
            }
            rows
        }
    };
    ensure!(!lines.is_empty(), "请先添加歌词行");
    if format == "LRC" {
        lines.sort_by_key(|l| l.words[0].start)
    }
    Ok(Document {
        format,
        lines,
        metadata,
    })
}

fn stamp(t: u64) -> String {
    format!("{:02}:{:02}.{:03}", t / 60000, t / 1000 % 60, t % 1000)
}
fn clock(t: u64) -> String {
    format!("{:02}:{}", t / 3600000, stamp(t % 3600000))
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn paragraph(line: &Line, start: u64, end: u64, body: &str) -> String {
    let agent = if line.duet { "v2" } else { "v1" };
    let mut text = body.to_owned();
    for (role, value) in [
        ("x-translation", &line.translation),
        ("x-roman", &line.roman),
    ] {
        if !value.is_empty() {
            text.push_str(&format!(
                r#"<span ttm:role="{role}">{}</span>"#,
                escape(value)
            ));
        }
    }
    if line.bg {
        text = format!(r#"<span ttm:role="x-bg">{text}</span>"#);
    }
    format!(
        r#"<p begin="{}" end="{}" ttm:agent="{agent}">{text}</p>"#,
        clock(start),
        clock(end)
    )
}
fn ass_clock(t: u64) -> String {
    let cs = (t + 5) / 10;
    format!(
        "{}:{:02}:{:02}.{:02}",
        cs / 360000,
        cs / 6000 % 60,
        cs / 100 % 60,
        cs % 100
    )
}

pub fn render(lines: &[Line], target: &str) -> Result<String> {
    render_with_metadata(lines, target, &[])
}
pub fn render_with_metadata(
    lines: &[Line],
    target: &str,
    metadata: &[(String, String)],
) -> Result<String> {
    ensure!(
        !lines.is_empty() && lines.iter().all(|l| !l.words.is_empty()),
        "请先添加歌词行"
    );
    let mut out = vec![];
    for (i, line) in lines.iter().enumerate() {
        let text: String = line.words.iter().map(|w| w.text.as_str()).collect();
        if target == "TXT" {
            out.push(text);
            for s in [&line.translation, &line.roman] {
                if !s.is_empty() {
                    out.push(s.clone())
                }
            }
            continue;
        }
        let start = line.words[0].start.context("存在未打点的行")?;
        ensure!(start <= 604800000, "时间超出范围");
        let next = lines.get(i + 1).and_then(|l| l.words[0].start);
        let last = &line.words[line.words.len() - 1];
        let last_start = last.start.unwrap_or(start);
        let end = last
            .end
            .or(next.filter(|t| *t > last_start))
            .unwrap_or(last_start.saturating_add(3000));
        ensure!(end > start && end <= 604800000, "请检查起止时间");
        if matches!(target, "SRT" | "WebVTT" | "ASS" | "SSA") {
            let mut rows = vec![text];
            for s in [&line.translation, &line.roman] {
                if !s.is_empty() {
                    rows.push(s.clone())
                }
            }
            if target == "WebVTT" {
                out.push(format!(
                    "{} --> {}\n{}\n",
                    clock(start),
                    clock(end),
                    escape(&rows.join("\n"))
                ));
                continue;
            }
            if matches!(target, "ASS" | "SSA") {
                let layer = if target == "ASS" { "0" } else { "Marked=0" };
                let value = rows
                    .join("\n")
                    .replace('\r', "")
                    .replace('\\', "＼")
                    .replace('{', "｛")
                    .replace('}', "｝")
                    .replace('\n', "\\N");
                out.push(format!(
                    "Dialogue: {layer},{},{},Default,,0,0,0,,{value}",
                    ass_clock(start),
                    ass_clock(end.max(start + 10))
                ));
                continue;
            }
            out.push(format!(
                "{}\n{} --> {}\n{}\n",
                i + 1,
                clock(start).replace('.', ","),
                clock(end).replace('.', ","),
                rows.join("\n")
            ));
            continue;
        }
        if target == "LRC" {
            for s in [&text, &line.translation, &line.roman] {
                if !s.is_empty() {
                    out.push(format!("[{}]{}", stamp(start), s.replace('\n', " ")));
                }
            }
            continue;
        }
        let mut body = String::new();
        for (j, w) in line.words.iter().enumerate() {
            let a = w.start.context("存在未打点的行")?;
            let b = w
                .end
                .or_else(|| line.words.get(j + 1).and_then(|w| w.start))
                .unwrap_or(end);
            ensure!(
                a >= start && a < b && b <= end && (j == 0 || line.words[j - 1].start <= w.start),
                "请检查起止时间"
            );
            let value = w.text.replace('\n', " ");
            body.push_str(&match target {
                "TTML" => format!(
                    r#"<span begin="{}" end="{}">{}</span>"#,
                    clock(a),
                    clock(b),
                    escape(&value)
                ),
                "SPL" => format!("[{}]{value}", stamp(a)),
                "Enhanced LRC" => format!("<{}>{value}", stamp(a)),
                "YRC" => format!("({a},{},0){value}", b - a),
                "QRC" | "LYS" => format!("{value}({a},{})", b - a),
                _ => bail!("未知格式"),
            });
        }
        out.push(match target {
            "LYS" => format!(
                "[{}]{body}",
                4 + 3 * u8::from(line.bg) + u8::from(line.duet)
            ),
            "TTML" => paragraph(line, start, end, &body),
            "SPL" => format!("{body}[{}]", stamp(end)),
            "Enhanced LRC" => format!("[{}]{body}<{}>", stamp(start), stamp(end)),
            _ => format!("[{start},{}]{body}", end - start),
        });
    }
    let body = out.join("\n");
    if target == "WebVTT" {
        return Ok(format!("WEBVTT\n\n{body}"));
    }
    if matches!(target, "ASS" | "SSA") {
        let (version, layer, styles) = if target == "ASS" {
            (
                "v4.00+",
                "Layer",
                "[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,20,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,12,1",
            )
        } else {
            (
                "v4.00",
                "Marked",
                "[V4 Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, TertiaryColour, BackColour, Bold, Italic, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, AlphaLevel, Encoding\nStyle: Default,Arial,20,16777215,255,0,0,0,0,1,2,0,2,10,10,12,0,1",
            )
        };
        return Ok(format!(
            "[Script Info]\nScriptType: {version}\n\n{styles}\n\n[Events]\nFormat: {layer}, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n{body}"
        ));
    }
    if target != "TTML" {
        return Ok(body);
    }
    let attr = |s: &str| {
        escape(s)
            .replace('"', "&quot;")
            .replace('\n', "&#10;")
            .replace('\r', "&#13;")
            .replace('\t', "&#9;")
    };
    let tags: String = metadata
        .iter()
        .filter(|(k, v)| !k.trim().is_empty() && !v.is_empty())
        .map(|(key, value)| {
            format!(
                r#"<amll:meta key="{}" value="{}"/>"#,
                attr(key),
                attr(value)
            )
        })
        .collect();
    Ok(format!(
        r#"<tt xmlns:amll="http://www.example.com/ns/amll" xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata">
<head><metadata>{tags}<ttm:agent xml:id="v1" type="person"/><ttm:agent xml:id="v2" type="person"/></metadata></head>
<body><div>
{body}
</div></body></tt>"#
    ))
}

pub fn extension(format: &str) -> &'static str {
    match format {
        "TTML" => "ttml",
        "TXT" => "txt",
        "SRT" => "srt",
        "WebVTT" => "vtt",
        "ASS" => "ass",
        "SSA" => "ssa",
        "LYS" => "lys",
        "QRC" => "qrc",
        "YRC" => "yrc",
        "SPL" => "spl",
        _ => "lrc",
    }
}
