use super::*;
use std::process::Command;

#[test]
fn skip_requires_a_complete_finite_pair() {
    let mut fields = Fields::from([("trackGain".into(), "-3.20 dB".into())]);
    assert!(!valid(&fields));
    for peak in ["0", "NaN", "-1", "inf", "1.1 dB"] {
        fields.insert("trackPeak".into(), peak.into());
        assert!(!valid(&fields));
    }
    fields.insert("trackPeak".into(), "1.1".into());
    assert!(valid(&fields));
    fields.insert("trackGain".into(), "NaN dB".into());
    assert!(!valid(&fields));
}

fn tone(path: &Path, amplitude: f32) -> Result<Source> {
    let success = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("aevalsrc={amplitude}*sin(2*PI*1000*t):s=48000:d=2"))
        .args([
            "-metadata",
            "title=Test",
            "-metadata",
            "REPLAYGAIN_REFERENCE_LOUDNESS=89.0 dB",
        ])
        .arg(path)
        .status()?;
    ensure!(success.success(), "ffmpeg");
    Ok(Source {
        path: path.to_owned(),
        stamp: tags::stamp(path)?,
    })
}

#[test]
#[ignore = "requires FFmpeg"]
fn formats_roundtrip() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for ext in ["flac", "mp3", "m4a", "ogg", "wav", "aiff"] {
        let source = tone(&dir.path().join(format!("tone.{ext}")), 0.5)?;
        let rows = analyze(
            std::slice::from_ref(&source),
            false,
            false,
            false,
            || false,
            |_| Ok(()),
        )?
        .rows;
        let row = &rows[0];
        assert!(row.error.is_none(), "{ext}: {:?}", row.error);
        assert!((row.loudness.unwrap() + 9.0).abs() < 0.6, "{ext}");
        let patch = Fields::from([
            ("trackGain".into(), "-8.99 dB".into()),
            ("trackPeak".into(), "0.500000".into()),
            ("albumGain".into(), "+1.20 dB".into()),
            ("albumPeak".into(), "1.002000".into()),
        ]);
        let saved = tags::edit_with_photos(&source.path, &patch, None, &[]).with_context(|| ext)?;
        assert_eq!(saved.fields["title"], "Test");
        let mut actual = tags::gain_fields(&source.path)?;
        if matches!(ext, "flac" | "ogg" | "mp3") {
            assert_eq!(
                actual.remove("reference").as_deref(),
                Some("89.0 dB"),
                "{ext}"
            );
        }
        assert_eq!(actual, patch);
        let stale = analyze(&[source], false, false, true, || false, |_| Ok(()))?;
        assert!(stale.rows[0].error.is_some());
    }
    Ok(())
}

#[test]
#[ignore = "requires FFmpeg"]
fn album_gate_and_cancel() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut sources = [
        tone(&dir.path().join("loud.flac"), 0.5)?,
        tone(&dir.path().join("quiet.flac"), 0.005)?,
    ];
    let run = || analyze(&sources, true, true, true, || false, |_| Ok(()));
    let result = run()?;
    let (loudness, peak) = result.album.unwrap();
    // The second track is 40 dB lower and falls below the relative gate.
    assert!((loudness + 9.0).abs() < 0.1);
    assert!((peak - 0.5).abs() < 0.01);
    assert!(analyze(&sources, true, false, false, || true, |_| Ok(())).is_err());
    sources[1].stamp.clear();
    assert!(
        analyze(&sources, true, false, false, || false, |_| Ok(()))?
            .album
            .is_none()
    );
    Ok(())
}

#[test]
#[ignore = "requires FFmpeg"]
fn intersample_peak_exceeds_sample_peak() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("phase.wav");
    // Quarter-rate sine shifted by 45 degrees: every sample misses the crest.
    let status = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.8*sin(2*PI*12000*t+PI/4):s=48000:d=1",
        ])
        .arg(&path)
        .status()?;
    ensure!(status.success(), "ffmpeg");
    let (_, sample) = measure(&path, false, &|| false)?;
    let (_, interpolated) = measure(&path, true, &|| false)?;
    assert!((sample - 0.8 / 2f64.sqrt()).abs() < 0.001);
    assert!(interpolated > 0.75);
    Ok(())
}
