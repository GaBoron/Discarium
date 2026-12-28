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

#[allow(dead_code)]
#[path = "../src-tauri/src/codecs.rs"]
mod codecs;

#[test]
fn ttml_linked_translations_and_transliterations() -> anyhow::Result<()> {
    let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="http://music.apple.com/lyric-ttml-internal">
<head><metadata><iTunesMetadata xmlns="http://music.apple.com/lyric-ttml-internal">
<translations><translation><text for="L1">你好</text></translation></translations>
<transliterations><transliteration><text for="L1">konnichiwa</text></transliteration></transliterations>
</iTunesMetadata></metadata></head>
<body><div><p begin="00:01.000" end="00:03.000" itunes:key="L1"><span begin="00:01.000" end="00:02.000">こん</span><span begin="00:02.000" end="00:03.000">にちは</span></p></div></body></tt>"#;
    let doc = parse(ttml)?;
    assert_eq!(doc.lines.len(), 1);
    assert_eq!(doc.lines[0].translation, "你好");
    assert_eq!(doc.lines[0].roman, "konnichiwa");
    assert_eq!(doc.lines[0].words.len(), 2);

    let ns_single = r#"<?xml version='1.0' encoding='UTF-8'?><tt:tt xmlns:tt='http://www.w3.org/ns/ttml' xmlns:ttm='http://www.w3.org/ns/ttml#metadata'><tt:body><tt:div><tt:p begin='00:01.000' end='00:03.000'><tt:span begin='00:01.000' end='00:02.000'>A </tt:span><tt:span begin='00:02.000' end='00:03.000'>B</tt:span><tt:span ttm:role='x-translation'>甲乙</tt:span></tt:p></tt:div></tt:body></tt:tt>"#;
    let ns_doc = parse(ns_single)?;
    assert_eq!(ns_doc.format, "TTML");
    assert_eq!(ns_doc.lines[0].words.len(), 2);
    assert_eq!(ns_doc.lines[0].translation, "甲乙");
    Ok(())
}

#[test]
fn synthetic_krc_qrc_kuwo_lyricsfile_petit_codecs() -> anyhow::Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    assert_eq!(codecs::md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");

    // KRC synthetic decrypt + [language] translation/romanization
    let lang_json = r#"{"content":[{"type":1,"lyricContent":[["你好世界"]]},{"type":0,"lyricContent":[["ni hao"]]}]}"#;
    let lang_b64 = STANDARD.encode(lang_json.as_bytes());
    let krc_plain = format!("[language:{lang_b64}]\n[1000,2000]<0,500,0>Hel<500,1500,0>lo");
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(krc_plain.as_bytes())?;
    let mut xored = enc.finish()?;
    let key = [
        0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e,
        0x69,
    ];
    for (i, b) in xored.iter_mut().enumerate() {
        *b ^= key[i % 16];
    }
    let mut krc_payload = b"krc1".to_vec();
    krc_payload.extend_from_slice(&xored);
    let krc_lines = codecs::parse_krc(&codecs::decode_krc_base64(&STANDARD.encode(krc_payload))?)?;
    assert_eq!(krc_lines[0].words.len(), 2);
    assert_eq!(krc_lines[0].translation, "你好世界");
    assert_eq!(krc_lines[0].roman, "ni hao");

    // Kuwo LRCX synthetic decrypt + octal key + monotonicity
    let lrcx = "[kuwo:25]\n[00:01.000]<500,-500>Hi <1600,400>there";
    let kuwo_xored: Vec<u8> = lrcx
        .as_bytes()
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ b"yeelion"[i % 7])
        .collect();
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(STANDARD.encode(kuwo_xored).as_bytes())?;
    let mut kuwo_raw = b"tp=content\r\n\r\n".to_vec();
    kuwo_raw.extend_from_slice(&enc.finish()?);
    let kuwo_lines = codecs::parse_kuwo_lrcx(&codecs::decode_kuwo_lrcx(&kuwo_raw)?)?;
    assert_eq!(kuwo_lines[0].words.len(), 2);
    assert_eq!(kuwo_lines[0].words[1].end, Some(2100));

    // PetitLyrics binary DRM rejection + WSY XML parsing
    assert!(codecs::decode_petitlyrics_bytes(&STANDARD.encode(b"MHDROBJT\x00\x01")).is_err());
    let wsy = r#"<wsy><line><word starttime="1000" endtime="1500"><wordstring>A</wordstring></word><word starttime="1500" endtime="2200"><wordstring>B</wordstring></word></line></wsy>"#;
    let wsy_lines = codecs::parse_petitlyrics_wsy(wsy)?;
    assert_eq!(wsy_lines[0].words.len(), 2);

    // LRCLIB Lyricsfile YAML word-sync & instrumental
    let yaml = "metadata:\n  instrumental: false\nlines:\n  - text: \"Hello world\"\n    start_ms: 1000\n    end_ms: 2500\n    words:\n      - text: \"Hello \"\n        start_ms: 1000\n        end_ms: 1600\n      - text: \"world\"\n        start_ms: 1600\n        end_ms: 2500\n";
    let lf = codecs::parse_lyricsfile(yaml)?;
    assert!(!lf.instrumental);
    assert_eq!(codecs::classify_granularity(&lf.lines), "word");
    assert!(codecs::parse_lyricsfile("metadata:\n  instrumental: true\n")?.instrumental);
    assert!(codecs::is_instrumental_lines(&parse("[00:00.00]纯音乐，请欣赏")?.lines));
    Ok(())
}
