//! Fingerprint encoded media without decoding or buffering whole tracks.
//! Parse boundaries from the container, never search for magic strings inside samples.
use anyhow::{Context, Result, bail, ensure};
use lofty::file::FileType;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};

struct Stream {
    file: BufReader<File>,
    end: u64,
    hash: Sha256,
}

pub(super) fn fingerprint(path: &Path, kind: FileType) -> Result<[u8; 32]> {
    let file = File::open(path)?;
    let mut stream = Stream {
        end: file.metadata()?.len(),
        file: BufReader::with_capacity(65536, file),
        hash: Sha256::new(),
    };
    match kind {
        FileType::Mpeg => stream.mpeg()?,
        FileType::Wav | FileType::Aiff => stream.iff(kind == FileType::Wav)?,
        FileType::Flac => stream.flac()?,
        FileType::Mp4 => stream.mp4()?,
        FileType::Vorbis | FileType::Opus => stream.ogg()?,
        FileType::Ape | FileType::WavPack => stream.ape()?,
        _ => bail!("无法验证此格式的音频内容"),
    }
    Ok(stream.hash.finalize().into())
}

impl Stream {
    fn read<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut buf = [0; N];
        self.file.read_exact(&mut buf)?;
        Ok(buf)
    }

    fn remaining(&mut self) -> Result<u64> {
        self.end
            .checked_sub(self.file.stream_position()?)
            .context("文件边界错误")
    }

    fn skip(&mut self, len: u64) -> Result<()> {
        ensure!(len <= self.remaining()?, "标签长度越界");
        self.file.seek_relative(len.try_into()?)?;
        Ok(())
    }

    fn include(&mut self, mut len: u64) -> Result<()> {
        ensure!(len <= self.remaining()?, "音频长度越界");
        let mut buf = [0; 16384];
        while len > 0 {
            let count = len.min(buf.len() as u64) as usize;
            self.file.read_exact(&mut buf[..count])?;
            self.hash.update(&buf[..count]);
            len -= count as u64;
        }
        Ok(())
    }

    fn rest(&mut self) -> Result<()> {
        let len = self.remaining()?;
        ensure!(len > 0, "缺少音频数据");
        self.include(len)
    }

    // Include trailing APE, ID3v1 and Lyrics3 verbatim: only the leading
    // ID3v2 may be rewritten in MPEG files.
    fn mpeg(&mut self) -> Result<()> {
        let header = self.read::<10>()?;
        if &header[..3] == b"ID3" {
            self.id3(header, None)?;
        } else {
            self.file.rewind()?;
        }
        let sync = self.read::<2>()?;
        ensure!(
            sync[0] == 0xff && sync[1] & 0xe0 == 0xe0,
            "重复标签或无效 MPEG 帧"
        );
        self.hash.update(sync);
        self.rest()
    }

    fn id3(&mut self, header: [u8; 10], chunk: Option<u64>) -> Result<()> {
        ensure!(
            &header[..3] == b"ID3" && matches!(header[3], 3 | 4),
            "只支持编辑 ID3v2.3/4"
        );
        ensure!(header[5] == 0, "无法验证扩展 ID3 标签");
        let len = synchsafe(&header[6..])?;
        let size = chunk.unwrap_or(len + 10);
        ensure!(len + 10 <= size, "ID3 长度超过容器");
        self.id3_frames(header[3], len)?;
        self.padding(size - len - 10)
    }

    // Lofty can coalesce duplicate frames during parsing. Reject ambiguous
    // scalar duplicates and non-padding junk before it can be discarded.
    fn id3_frames(&mut self, version: u8, mut left: u64) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        while left >= 10 {
            let frame = self.read::<10>()?;
            left -= 10;
            if frame == [0; 10] {
                break;
            }
            let id = &frame[..4];
            ensure!(
                id.iter()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                    && frame[8..] == [0, 0],
                "异常或带标志的 ID3 帧"
            );
            if id[0] == b'T' && id != b"TXXX" {
                ensure!(
                    seen.insert([frame[0], frame[1], frame[2], frame[3]]),
                    "重复 ID3 文本帧"
                );
            }
            let size = if version == 4 {
                synchsafe(&frame[4..8])?
            } else {
                u32::from_be_bytes(frame[4..8].try_into()?) as u64
            };
            ensure!(size > 0 && size <= left, "ID3 帧越界");
            self.skip(size)?;
            left -= size;
        }
        self.padding(left)
    }

    fn padding(&mut self, mut left: u64) -> Result<()> {
        while left > 0 {
            let mut padding = [0; 4096];
            let n = left.min(4096) as usize;
            self.file.read_exact(&mut padding[..n])?;
            ensure!(padding[..n].iter().all(|&b| b == 0), "ID3 填充区含未知数据");
            left -= n as u64;
        }
        Ok(())
    }

    fn iff(&mut self, wav: bool) -> Result<()> {
        let number = |bytes| {
            if wav {
                u32::from_le_bytes(bytes)
            } else {
                u32::from_be_bytes(bytes)
            }
        };
        let magic = self.read::<4>()?;
        ensure!(
            magic == *if wav { b"RIFF" } else { b"FORM" },
            "未知 IFF 容器"
        );
        ensure!(number(self.read()?) as u64 + 8 == self.end, "IFF 长度异常");
        self.include(4)?;
        let mut media = false;
        let mut id3 = false;
        while self.remaining()? > 0 {
            let id = self.read::<4>()?;
            let len = number(self.read()?) as u64;
            if id.eq_ignore_ascii_case(b"id3 ") {
                ensure!(!id3, "重复 ID3 块");
                id3 = true;
                ensure!(len >= 10, "ID3 块过短");
                let header = self.read()?;
                self.id3(header, Some(len))?;
            } else {
                media |= id == *if wav { b"data" } else { b"SSND" } && len > 0;
                self.hash.update(id);
                self.hash.update(len.to_le_bytes());
                self.include(len)?;
            }
            self.skip(len % 2)?;
        }
        ensure!(media, "缺少音频块");
        Ok(())
    }

    fn flac(&mut self) -> Result<()> {
        ensure!(self.read::<4>()? == *b"fLaC", "不支持含前置标签的 FLAC");
        let mut comments = false;
        loop {
            let [flags, a, b, c] = self.read::<4>()?;
            let len = u32::from_be_bytes([0, a, b, c]) as u64;
            match flags & 127 {
                1 | 6 => self.skip(len)?,
                4 => {
                    ensure!(!comments, "重复 FLAC 注释块");
                    comments = true;
                    self.skip(len)?;
                }
                kind => {
                    self.hash.update([kind, a, b, c]);
                    self.include(len)?;
                }
            }
            if flags & 128 != 0 {
                break;
            }
        }
        self.rest()
    }

    fn mp4(&mut self) -> Result<()> {
        let mut media = false;
        let mut movie = false;
        while self.remaining()? > 0 {
            let available = self.remaining()?;
            let size = u32::from_be_bytes(self.read()?);
            let id = self.read::<4>()?;
            let (size, header) = match size {
                0 => (available, 8),
                1 => (u64::from_be_bytes(self.read()?), 16),
                n => (n as u64, 8),
            };
            ensure!(size >= header && size <= available, "MP4 块长度异常");
            let len = size - header;
            match &id {
                b"moov" => {
                    ensure!(!movie, "重复 MP4 moov");
                    movie = true;
                    self.skip(len)?;
                }
                b"free" | b"skip" => self.skip(len)?,
                b"moof" => bail!("不支持分片 MP4"),
                _ => {
                    media |= &id == b"mdat" && len > 0;
                    self.hash.update(id);
                    self.hash.update(len.to_le_bytes());
                    self.include(len)?;
                }
            }
        }
        ensure!(media && movie, "缺少 MP4 音频或索引");
        Ok(())
    }

    // Re-pagination changes page boundaries and sequence numbers. Compare
    // packets (including identification and setup), excluding only comment #1.
    fn ogg(&mut self) -> Result<()> {
        let mut serial = None;
        let mut packets = 0u64;
        let mut continued = false;
        let mut eos = false;
        let mut page = vec![0; 255 * 255];
        let mut laces = [0; 255];
        while self.remaining()? > 0 {
            let header = self.read::<27>()?;
            ensure!(&header[..5] == b"OggS\0" && !eos, "异常或串联 Ogg 流");
            let stream = u32::from_le_bytes(header[14..18].try_into()?);
            ensure!(*serial.get_or_insert(stream) == stream, "不支持复用 Ogg 流");
            ensure!(continued == (header[5] & 1 != 0), "Ogg 包不连续");
            let segments = &mut laces[..header[26] as usize];
            self.file.read_exact(segments)?;
            let size = segments.iter().map(|&n| n as usize).sum::<usize>();
            self.file.read_exact(&mut page[..size])?;
            let mut offset = 0;
            for &n in segments.iter() {
                let end = offset + n as usize;
                if packets != 1 {
                    self.hash.update([n]);
                    self.hash.update(&page[offset..end]);
                }
                offset = end;
                continued = n == 255;
                if !continued {
                    packets += 1;
                }
            }
            eos = header[5] & 4 != 0;
            if eos {
                self.hash.update(&header[6..14]);
            }
        }
        ensure!(eos && !continued && packets >= 3, "Ogg 音频不完整");
        Ok(())
    }

    // WavPack and Monkey's Audio use a trailing APEv2 footer. Its size
    // includes the footer but excludes the optional 32-byte header.
    fn ape(&mut self) -> Result<()> {
        if self.end >= 128 {
            self.file.seek(SeekFrom::End(-128))?;
            if self.read::<3>()? == *b"TAG" {
                self.end -= 128;
                self.hash.update(b"TAG");
                let tail = self.read::<125>()?;
                self.hash.update(tail);
            }
        }
        ensure!(self.end >= 32, "音频过短");
        self.file.seek(SeekFrom::Start(self.end - 32))?;
        let footer = self.read::<32>()?;
        if &footer[..8] == b"APETAGEX" {
            let size = u32::from_le_bytes(footer[12..16].try_into()?) as u64;
            ensure!(size >= 32 && size < self.end, "APEv2 长度异常");
            self.end -= size;
            if footer[23] & 0x80 != 0 {
                self.end = self.end.checked_sub(32).context("APEv2 头越界")?;
                self.file.seek(SeekFrom::Start(self.end))?;
                ensure!(self.read::<8>()? == *b"APETAGEX", "APEv2 头缺失");
            }
        }
        self.file.rewind()?;
        self.rest()
    }
}

fn synchsafe(bytes: &[u8]) -> Result<u64> {
    ensure!(bytes.iter().all(|&b| b < 128), "ID3 长度异常");
    Ok(bytes.iter().fold(0, |n, &b| n * 128 + b as u64))
}
