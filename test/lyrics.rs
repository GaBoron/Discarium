#[path = "../src-tauri/src/lyrics.rs"]
mod lyrics;
use lyrics::{parse, render};

#[test]
fn word_roundtrip() -> anyhow::Result<()> {
    let doc = parse("[00:01.250]<00:01.250>A & <00:02.050>B<00:03.000>")?;
    for target in ["TTML", "YRC", "QRC", "Enhanced LRC", "SPL", "LYS"] {
        let raw = render(&doc.lines, target)?;
        let decoded = parse(&raw)?;
        assert_eq!(decoded.format, target, "{raw}");
        let words = &decoded.lines[0].words;
        assert_eq!(words.len(), 2, "{raw}");
        assert_eq!(words[0].text, "A & ");
        assert_eq!(words[1].start, Some(2050));
        assert_eq!(words[1].end, Some(3000));
    }
    Ok(())
}
#[test]
fn conversion_boundaries() -> anyhow::Result<()> {
    let lrc = parse("[ar:artist]\n[00:01][00:05.00]One\n[00:03.500]Two")?;
    let raw = render(&lrc.lines, "SRT")?;
    assert_eq!(lyrics::extension(lyrics::detect(&raw)), "srt");
    let srt = parse(&raw)?;
    assert_eq!(srt.lines.len(), 3);
    assert_eq!(srt.lines[0].words[0].end, Some(3500));
    assert_eq!(render(&srt.lines, "TXT")?, "One\nTwo\nOne");
    assert!(render(&parse("Untimed")?.lines, "LRC").is_err());
    assert!(parse("[00:01.00]First\nUntimed").is_err());
    assert!(render(&parse("[1000,50](1000,0,0)A")?.lines, "TTML").is_err());
    Ok(())
}
#[test]
fn voices_and_secondary_text() -> anyhow::Result<()> {
    let mut doc = parse("[00:01.00]A & B")?;
    doc.lines[0].duet = true;
    doc.lines[0].bg = true;
    doc.lines[0].translation = "Test <1>".into();
    doc.lines[0].roman = "Test".into();
    let raw = render(&doc.lines, "TTML")?;
    let next = parse(&raw)?;
    let cue = &next.lines[0];
    assert!(cue.duet && cue.bg);
    assert_eq!(cue.translation, "Test <1>");
    assert_eq!(cue.roman, "Test");
    assert_eq!(cue.words[0].text, "A & B");
    Ok(())
}

#[test]
fn subtitle_and_voice_exports() -> anyhow::Result<()> {
    let mut doc = parse("[00:59.997]A & B")?;
    let line = &mut doc.lines[0];
    line.bg = true;
    line.duet = true;
    line.translation = "T".into();
    let lys = render(&doc.lines, "LYS")?;
    assert_eq!(lys, "[8]A & B(59997,3000)");
    let row = &parse(&lys)?.lines[0];
    assert!(row.duet && row.bg);
    let vtt = render(&doc.lines, "WebVTT")?;
    assert!(vtt.starts_with("WEBVTT\n\n00:00:59.997 --> 00:01:02.997\nA &amp; B\nT"));
    assert_eq!(parse(&vtt)?.lines[0].words[0].text, "A & B\nT");
    for target in ["ASS", "SSA"] {
        let raw = render(&doc.lines, target)?;
        assert!(raw.contains(",0:01:00.00,0:01:03.00,Default,,0,0,0,,A & B\\NT"));
    }
    Ok(())
}

#[test]
fn metadata_roundtrip() -> anyhow::Result<()> {
    let tags = vec![
        ("artists".into(), "A & \"B\"".into()),
        ("artists".into(), "C".into()),
        ("musicName".into(), "<Test>".into()),
    ];
    let raw = lyrics::render_with_metadata(&parse("[00:01]A")?.lines, "TTML", &tags)?;
    assert_eq!(parse(&raw)?.metadata, tags);
    Ok(())
}
