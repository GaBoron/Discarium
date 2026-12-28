use crate::lyrics::{self, Line, Word};
use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::read::ZlibDecoder;
use regex::Regex;
use serde_json::Value;
use std::{io::Read, sync::LazyLock};

const MAX_INFLATE_BYTES: u64 = 16 * 1024 * 1024;
const SECONDARY_TOLERANCE_MS: u64 = 1_200;

static RANGE_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[(\d+),(\d+)\](.*)$").unwrap());
static KRC_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<(\d+),(\d+),\d+>").unwrap());
static KRC_LANG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\[language:([^\]]+)\]").unwrap());
static QRC_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((\d+),(\d+)\)").unwrap());
static QRC_XML_ATTR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)\bLyricContent="(.*?)"\s*/?>"#).unwrap());
static KUWO_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\[kuwo:(\d+)\]").unwrap());
static OFFSET_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\[offset:(-?\d+)\]").unwrap());
static LRC_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[(\d{1,4}):([0-5]\d)(?:[.:](\d{1,3}))?\](.*)$").unwrap());
static KUWO_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<(-?\d+),(-?\d+)>([^<]*)").unwrap());
static YRC_OR_RANGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^\s*\[\d+,\d+\]").unwrap());

// --- Compact pure-Rust MD5 (RFC 1321) for NetEase EAPI & Kugou signatures ---

pub fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20,
        5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476);
    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g): (u32, usize) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = String::with_capacity(32);
    for v in [a0, b0, c0, d0] {
        for b in v.to_le_bytes() {
            out.push_str(&format!("{b:02x}"));
        }
    }
    out
}

// --- Compact pure-Rust AES-128-ECB + PKCS7 for NetEase EAPI ---

pub fn aes128_ecb_pkcs7_encrypt(plain: &[u8], key: &[u8; 16]) -> Vec<u8> {
    const SBOX: [u8; 256] = [
        0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab,
        0x76, 0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4,
        0x72, 0xc0, 0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71,
        0xd8, 0x31, 0x15, 0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2,
        0xeb, 0x27, 0xb2, 0x75, 0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6,
        0xb3, 0x29, 0xe3, 0x2f, 0x84, 0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb,
        0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf, 0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45,
        0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8, 0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5,
        0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2, 0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44,
        0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73, 0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a,
        0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb, 0xe0, 0x32, 0x3a, 0x0a, 0x49,
        0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79, 0xe7, 0xc8, 0x37, 0x6d,
        0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08, 0xba, 0x78, 0x25,
        0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a, 0x70, 0x3e,
        0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e, 0xe1,
        0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
        0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb,
        0x16,
    ];
    const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];
    let xtime = |x: u8| -> u8 { (x << 1) ^ (((x >> 7) & 1) * 0x1b) };

    let mut rk = [[0u8; 16]; 11];
    rk[0] = *key;
    for r in 1..=10 {
        let prev = rk[r - 1];
        let mut t = [
            SBOX[prev[13] as usize] ^ RCON[r - 1],
            SBOX[prev[14] as usize],
            SBOX[prev[15] as usize],
            SBOX[prev[12] as usize],
        ];
        let mut cur = [0u8; 16];
        for i in 0..4 {
            cur[i] = prev[i] ^ t[i];
        }
        for i in 4..16 {
            cur[i] = prev[i] ^ cur[i - 4];
        }
        t.fill(0);
        rk[r] = cur;
    }

    let pad = 16 - (plain.len() % 16);
    let mut padded = Vec::with_capacity(plain.len() + pad);
    padded.extend_from_slice(plain);
    padded.resize(plain.len() + pad, pad as u8);

    for block in padded.chunks_exact_mut(16) {
        let mut s = [0u8; 16];
        for i in 0..16 {
            s[i] = block[i] ^ rk[0][i];
        }
        for round in 1..=10 {
            for b in &mut s {
                *b = SBOX[*b as usize];
            }
            // ShiftRows
            let t = s;
            s[1] = t[5];
            s[5] = t[9];
            s[9] = t[13];
            s[13] = t[1];
            s[2] = t[10];
            s[6] = t[14];
            s[10] = t[2];
            s[14] = t[6];
            s[3] = t[15];
            s[7] = t[3];
            s[11] = t[7];
            s[15] = t[11];
            if round < 10 {
                // MixColumns
                for col in 0..4 {
                    let i = col * 4;
                    let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                    let all = a0 ^ a1 ^ a2 ^ a3;
                    s[i] = a0 ^ all ^ xtime(a0 ^ a1);
                    s[i + 1] = a1 ^ all ^ xtime(a1 ^ a2);
                    s[i + 2] = a2 ^ all ^ xtime(a2 ^ a3);
                    s[i + 3] = a3 ^ all ^ xtime(a3 ^ a0);
                }
            }
            for i in 0..16 {
                s[i] ^= rk[round][i];
            }
        }
        block.copy_from_slice(&s);
    }
    padded
}

pub fn netease_eapi_params(api_path: &str, payload_json: &str) -> String {
    let digest = md5_hex(format!("nobody{api_path}use{payload_json}md5forencrypt").as_bytes());
    let message = format!("{api_path}-36cd479b6b5-{payload_json}-36cd479b6b5-{digest}");
    let encrypted = aes128_ecb_pkcs7_encrypt(message.as_bytes(), b"e82ckenh8dichen8");
    encrypted
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<String>()
}

// --- Zlib inflation with bounded output ---

pub fn zlib_inflate(bytes: &[u8]) -> Result<Vec<u8>> {
    let decoder = ZlibDecoder::new(bytes);
    let mut out = Vec::new();
    decoder
        .take(MAX_INFLATE_BYTES + 1)
        .read_to_end(&mut out)
        .context("歌词解压失败")?;
    ensure!(out.len() as u64 <= MAX_INFLATE_BYTES, "解压后的歌词过大");
    Ok(out)
}

pub fn decode_hex(hex: &str) -> Result<Vec<u8>> {
    let s = hex.trim();
    ensure!(s.len() % 2 == 0, "无效的十六进制数据");
    let mut out = Vec::with_capacity(s.len() / 2);
    for pair in s.as_bytes().chunks_exact(2) {
        let hi = (pair[0] as char).to_digit(16).context("无效的十六进制数据")?;
        let lo = (pair[1] as char).to_digit(16).context("无效的十六进制数据")?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}

// --- QQ Music QRC custom 3DES ---
// Based on Lyricify Lyrics Helper's DESHelper.cs (Copyright 2023 XY Wang, WXRIW, Apache-2.0)
// and SPW-Lyrics QqDesLike.kt. QQ Music uses a DES-compatible construction with two historical
// S-box deviations, so standard 3DES implementations cannot decrypt QRC payloads.

const QRC_KEY: &[u8; 24] = b"!@#)(*$%123ZXC!@!@#)(NHL";

fn qq_des_key_schedule(key: &[u8], schedule: &mut [[u8; 6]; 16], decrypt: bool) {
    const KEY_PERM_C: [usize; 28] = [
        56, 48, 40, 32, 24, 16, 8, 0, 57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10,
        2, 59, 51, 43, 35,
    ];
    const KEY_PERM_D: [usize; 28] = [
        62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21, 13, 5, 60, 52, 44, 36, 28, 20, 12,
        4, 27, 19, 11, 3,
    ];
    const COMPRESSION: [usize; 48] = [
        13, 16, 10, 23, 0, 4, 2, 27, 14, 5, 20, 9, 22, 18, 11, 3, 25, 7, 15, 6, 26, 19, 12, 1,
        40, 51, 30, 36, 46, 54, 29, 39, 50, 44, 32, 47, 43, 48, 38, 55, 33, 52, 45, 41, 49, 35,
        28, 31,
    ];
    const SHIFTS: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];

    let mut c = 0u32;
    let mut d = 0u32;
    for i in 0..28 {
        c |= qq_bit_num(key, KEY_PERM_C[i], 31 - i as u32);
        d |= qq_bit_num(key, KEY_PERM_D[i], 31 - i as u32);
    }
    for (round, &shift) in SHIFTS.iter().enumerate() {
        c = ((c << shift) | (c >> (28 - shift))) & 0xffff_fff0;
        d = ((d << shift) | (d >> (28 - shift))) & 0xffff_fff0;
        let target = if decrypt { 15 - round } else { round };
        schedule[target].fill(0);
        for (index, &pos) in COMPRESSION.iter().take(24).enumerate() {
            schedule[target][index / 8] |= qq_bit_num_intr(c, pos as u32, (7 - index % 8) as u32);
        }
        for (index, &pos) in COMPRESSION.iter().enumerate().skip(24) {
            schedule[target][index / 8] |=
                qq_bit_num_intr(d, (pos - 27) as u32, (7 - index % 8) as u32);
        }
    }
}

fn qq_bit_num(bytes: &[u8], bit: usize, shift: u32) -> u32 {
    let index = bit / 32 * 4 + 3 - bit % 32 / 8;
    ((bytes[index] as u32 >> (7 - bit % 8)) & 1) << shift
}

fn qq_bit_num_intr(value: u32, bit: u32, shift: u32) -> u8 {
    (((value >> (31 - bit)) & 1) << shift) as u8
}

fn qq_bit_num_int_l(value: u32, bit: u32, shift: u32) -> u32 {
    ((value << bit) & 0x8000_0000) >> shift
}

fn qq_sbox_bit(value: u8) -> usize {
    ((value & 0x20) | ((value & 0x1f) >> 1) | ((value & 1) << 4)) as usize
}

fn qq_des_function(input: u32, key: &[u8; 6]) -> u32 {
    const SBOXES: [[u8; 64]; 8] = [
        [
            14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10,
            6, 12, 11, 9, 5, 3, 8, 4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12,
            8, 2, 4, 9, 1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
        ],
        [
            15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 15, 12,
            0, 1, 10, 6, 9, 11, 5, 0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8,
            10, 1, 3, 15, 4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
        ],
        [
            10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8,
            5, 14, 12, 11, 15, 1, 13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10,
            13, 0, 6, 9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
        ],
        [
            7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7,
            2, 12, 1, 10, 14, 9, 10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0,
            6, 10, 10, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
        ],
        [
            2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5,
            0, 15, 10, 3, 9, 8, 6, 4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8,
            12, 7, 1, 14, 2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
        ],
        [
            12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1,
            13, 14, 0, 11, 3, 8, 9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2,
            12, 9, 5, 15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
        ],
        [
            4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14,
            3, 5, 12, 2, 15, 8, 6, 1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11,
            13, 8, 1, 4, 10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
        ],
        [
            13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12,
            5, 6, 11, 0, 14, 9, 2, 7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1,
            14, 7, 4, 10, 8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
        ],
    ];
    const POSITIONS: [u32; 32] = [
        15, 6, 19, 20, 28, 11, 27, 16, 0, 14, 22, 25, 4, 17, 30, 9, 1, 7, 23, 13, 31, 26, 2, 8,
        18, 12, 29, 5, 21, 10, 3, 24,
    ];

    let t1 = qq_bit_num_int_l(input, 31, 0)
        | ((input & 0xf000_0000) >> 1)
        | qq_bit_num_int_l(input, 4, 5)
        | qq_bit_num_int_l(input, 3, 6)
        | ((input & 0x0f00_0000) >> 3)
        | qq_bit_num_int_l(input, 8, 11)
        | qq_bit_num_int_l(input, 7, 12)
        | ((input & 0x00f0_0000) >> 5)
        | qq_bit_num_int_l(input, 12, 17)
        | qq_bit_num_int_l(input, 11, 18)
        | ((input & 0x000f_0000) >> 7)
        | qq_bit_num_int_l(input, 16, 23);
    let t2 = qq_bit_num_int_l(input, 15, 0)
        | ((input & 0x0000_f000) << 15)
        | qq_bit_num_int_l(input, 20, 5)
        | qq_bit_num_int_l(input, 19, 6)
        | ((input & 0x0000_0f00) << 13)
        | qq_bit_num_int_l(input, 24, 11)
        | qq_bit_num_int_l(input, 23, 12)
        | ((input & 0x0000_00f0) << 11)
        | qq_bit_num_int_l(input, 28, 17)
        | qq_bit_num_int_l(input, 27, 18)
        | ((input & 0x0000_000f) << 9)
        | qq_bit_num_int_l(input, 0, 23);
    let mut large = [
        (t1 >> 24) as u8,
        (t1 >> 16) as u8,
        (t1 >> 8) as u8,
        (t2 >> 24) as u8,
        (t2 >> 16) as u8,
        (t2 >> 8) as u8,
    ];
    for i in 0..6 {
        large[i] ^= key[i];
    }
    let val = |b: usize, six: u8| -> u32 { SBOXES[b][qq_sbox_bit(six)] as u32 };
    let state = (val(0, large[0] >> 2) << 28)
        | (val(1, ((large[0] & 3) << 4) | (large[1] >> 4)) << 24)
        | (val(2, ((large[1] & 15) << 2) | (large[2] >> 6)) << 20)
        | (val(3, large[2] & 63) << 16)
        | (val(4, large[3] >> 2) << 12)
        | (val(5, ((large[3] & 3) << 4) | (large[4] >> 4)) << 8)
        | (val(6, ((large[4] & 15) << 2) | (large[5] >> 6)) << 4)
        | val(7, large[5] & 63);
    let mut permuted = 0u32;
    for (index, &position) in POSITIONS.iter().enumerate() {
        permuted |= qq_bit_num_int_l(state, position, index as u32);
    }
    permuted
}

fn qq_des_crypt(block: &mut [u8; 8], key: &[[u8; 6]; 16]) {
    const LEFT: [usize; 32] = [
        57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61, 53, 45, 37, 29, 21, 13,
        5, 63, 55, 47, 39, 31, 23, 15, 7,
    ];
    const RIGHT: [usize; 32] = [
        56, 48, 40, 32, 24, 16, 8, 0, 58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12,
        4, 62, 54, 46, 38, 30, 22, 14, 6,
    ];
    const ORDER: [usize; 8] = [3, 2, 1, 0, 7, 6, 5, 4];

    let mut left = 0u32;
    let mut right = 0u32;
    for i in 0..32 {
        left |= qq_bit_num(block, LEFT[i], 31 - i as u32);
        right |= qq_bit_num(block, RIGHT[i], 31 - i as u32);
    }
    for round in 0..15 {
        let tmp = right;
        right = qq_des_function(right, &key[round]) ^ left;
        left = tmp;
    }
    left ^= qq_des_function(right, &key[15]);
    for group in 0..8 {
        let base = 7 - group as u32;
        let mut value = 0u8;
        for pair in 0..4u32 {
            value |= qq_bit_num_intr(right, base + pair * 8, 7 - pair * 2);
            value |= qq_bit_num_intr(left, base + pair * 8, 6 - pair * 2);
        }
        block[ORDER[group]] = value;
    }
}

pub fn qq_des_decrypt(input: &[u8], key: &[u8; 24]) -> Result<Vec<u8>> {
    ensure!(input.len() % 8 == 0, "QRC 密文长度无效");
    let mut schedule = [[[0u8; 6]; 16]; 3];
    qq_des_key_schedule(&key[0..8], &mut schedule[2], true);
    qq_des_key_schedule(&key[8..16], &mut schedule[1], false);
    qq_des_key_schedule(&key[16..24], &mut schedule[0], true);
    let mut output = vec![0u8; input.len()];
    for (chunk, dst) in input.chunks_exact(8).zip(output.chunks_exact_mut(8)) {
        let mut block: [u8; 8] = chunk.try_into().unwrap();
        qq_des_crypt(&mut block, &schedule[0]);
        qq_des_crypt(&mut block, &schedule[1]);
        qq_des_crypt(&mut block, &schedule[2]);
        dst.copy_from_slice(&block);
    }
    Ok(output)
}

#[cfg(test)]
#[allow(dead_code)]
pub fn qq_des_encrypt_for_test(input: &[u8], key: &[u8; 24]) -> Vec<u8> {
    let mut schedule = [[[0u8; 6]; 16]; 3];
    qq_des_key_schedule(&key[0..8], &mut schedule[0], false);
    qq_des_key_schedule(&key[8..16], &mut schedule[1], true);
    qq_des_key_schedule(&key[16..24], &mut schedule[2], false);
    let mut output = vec![0u8; input.len()];
    for (chunk, dst) in input.chunks_exact(8).zip(output.chunks_exact_mut(8)) {
        let mut block: [u8; 8] = chunk.try_into().unwrap();
        qq_des_crypt(&mut block, &schedule[0]);
        qq_des_crypt(&mut block, &schedule[1]);
        qq_des_crypt(&mut block, &schedule[2]);
        dst.copy_from_slice(&block);
    }
    output
}

pub fn unescape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(idx) = rest.find('&') {
        out.push_str(&rest[..idx]);
        rest = &rest[idx..];
        if let Some(semi) = rest.find(';') {
            let entity = &rest[1..semi];
            let decoded = match entity {
                "amp" => Some("&".to_owned()),
                "lt" => Some("<".to_owned()),
                "gt" => Some(">".to_owned()),
                "quot" => Some("\"".to_owned()),
                "apos" => Some("'".to_owned()),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                        .map(|c| c.to_string())
                }
                _ if entity.starts_with('#') => entity[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .map(|c| c.to_string()),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push_str(&ch);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

pub fn decode_qrc_hex(hex: &str) -> Result<String> {
    let encrypted = decode_hex(hex)?;
    let decrypted = qq_des_decrypt(&encrypted, QRC_KEY)?;
    let inflated = zlib_inflate(&decrypted)?;
    let text = String::from_utf8(inflated).context("QRC 编码无效")?;
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

pub fn extract_qrc_content(raw: &str) -> String {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.starts_with("<?xml") || trimmed.starts_with("<Qrc") {
        if let Some(cap) = QRC_XML_ATTR.captures(trimmed) {
            return unescape_xml(&cap[1]);
        }
        if let Ok(doc) = roxmltree::Document::parse(trimmed)
            && let Some(content) = doc
                .descendants()
                .find_map(|n| n.attribute("LyricContent"))
        {
            return content.to_owned();
        }
    }
    trimmed.to_owned()
}

pub fn parse_qrc(raw: &str) -> Result<Vec<Line>> {
    let content = extract_qrc_content(raw);
    let mut lines = Vec::new();
    for row in content.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let Some(cap) = RANGE_LINE.captures(row) else {
            continue;
        };
        let line_start: u64 = cap[1].parse()?;
        let line_dur: u64 = cap[2].parse()?;
        let line_end = line_start.saturating_add(line_dur);
        let body = &cap[3];
        let mut words = Vec::new();
        let mut last = 0;
        for w in QRC_WORD.captures_iter(body) {
            let m = w.get(0).unwrap();
            let text = &body[last..m.start()];
            let ws: u64 = w[1].parse()?;
            let wd: u64 = w[2].parse()?;
            let we = ws.saturating_add(wd);
            last = m.end();
            words.push(Word {
                text: text.to_owned(),
                start: Some(ws),
                end: Some(we),
            });
        }
        if words.is_empty() {
            if !body.trim().is_empty() {
                lines.push(Line {
                    words: vec![Word {
                        text: body.to_owned(),
                        start: Some(line_start),
                        end: Some(line_end),
                    }],
                    ..Default::default()
                });
            }
        } else {
            lines.push(Line {
                words,
                ..Default::default()
            });
        }
    }
    if !lines.is_empty() {
        return Ok(lines);
    }
    // Fallback to LRC if QRC content is actually line-synced LRC
    Ok(lyrics::parse(&content)?.lines)
}

// --- Kugou KRC ---

const KRC_KEY: [u8; 16] = [
    0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e,
    0x69,
];

pub fn decode_krc_base64(encoded: &str) -> Result<String> {
    let cleaned: String = encoded.split_whitespace().collect();
    let raw = STANDARD.decode(cleaned).context("KRC Base64 无效")?;
    ensure!(raw.len() > 4 && &raw[..4] == b"krc1", "无效 KRC 数据头");
    let mut xored = raw[4..].to_vec();
    for (i, b) in xored.iter_mut().enumerate() {
        *b ^= KRC_KEY[i % 16];
    }
    let inflated = zlib_inflate(&xored)?;
    let text = String::from_utf8(inflated).context("KRC 编码无效")?;
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

pub fn parse_krc(raw: &str) -> Result<Vec<Line>> {
    let mut translations: Vec<String> = Vec::new();
    let mut romanizations: Vec<String> = Vec::new();
    if let Some(cap) = KRC_LANG.captures(raw) {
        let cleaned: String = cap[1].split_whitespace().collect();
        if let Ok(bytes) = STANDARD.decode(cleaned)
            && let Ok(val) = serde_json::from_slice::<Value>(&bytes)
            && let Some(items) = val["content"].as_array()
        {
            for item in items {
                let kind = item["type"].as_i64().unwrap_or(-1);
                let rows = item["lyricContent"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|row| {
                        row.as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .collect::<String>()
                            .trim()
                            .to_owned()
                    })
                    .collect::<Vec<_>>();
                if kind == 1 && translations.is_empty() {
                    translations = rows;
                } else if kind == 0 && romanizations.is_empty() {
                    romanizations = rows;
                }
            }
        }
    }

    let mut lines = Vec::new();
    for row in raw.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let Some(cap) = RANGE_LINE.captures(row) else {
            continue;
        };
        let line_start: u64 = cap[1].parse()?;
        let line_dur: u64 = cap[2].parse()?;
        let line_end = line_start.saturating_add(line_dur);
        let body = &cap[3];
        let mut words = Vec::new();
        let mut iter = KRC_WORD.captures_iter(body).peekable();
        while let Some(c) = iter.next() {
            let m = c.get(0).unwrap();
            let rel: u64 = c[1].parse()?;
            let dur: u64 = c[2].parse()?;
            let ws = line_start.saturating_add(rel);
            let we = ws.saturating_add(dur);
            let text_end = iter.peek().map_or(body.len(), |n| n.get(0).unwrap().start());
            let text = &body[m.end()..text_end];
            words.push(Word {
                text: text.to_owned(),
                start: Some(ws),
                end: Some(we),
            });
        }
        if words.is_empty() {
            if !body.trim().is_empty() {
                lines.push(Line {
                    words: vec![Word {
                        text: body.to_owned(),
                        start: Some(line_start),
                        end: Some(line_end),
                    }],
                    ..Default::default()
                });
            }
        } else {
            lines.push(Line {
                words,
                ..Default::default()
            });
        }
    }
    ensure!(!lines.is_empty(), "无效 KRC 歌词");
    for (idx, line) in lines.iter_mut().enumerate() {
        if let Some(t) = translations.get(idx)
            && !t.is_empty()
        {
            line.translation = t.clone();
        }
        if let Some(r) = romanizations.get(idx)
            && !r.is_empty()
        {
            line.roman = r.clone();
        }
    }
    Ok(lines)
}

// --- Kuwo LRCX ---

const KUWO_XOR_KEY: &[u8] = b"yeelion";

pub fn kuwo_encrypt_params(rid: &str) -> String {
    let plain = format!("user=12345,web,web,web&requester=localhost&req=1&rid=MUSIC_{rid}&lrcx=1");
    let xored: Vec<u8> = plain
        .as_bytes()
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ KUWO_XOR_KEY[i % KUWO_XOR_KEY.len()])
        .collect();
    STANDARD.encode(xored)
}

fn decode_gb18030_or_utf8(bytes: &[u8]) -> String {
    let (decoded, _, had_errors) = encoding_rs::GB18030.decode(bytes);
    if !had_errors {
        return decoded.into_owned();
    }
    String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| decoded.into_owned())
}

pub fn decode_kuwo_lrcx(raw: &[u8]) -> Result<String> {
    let prefix_len = raw.len().min(256);
    let prefix: String = raw[..prefix_len].iter().map(|&b| b as char).collect();
    ensure!(
        prefix.to_ascii_lowercase().starts_with("tp=content"),
        "无效酷我歌词响应"
    );
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .context("缺少酷我歌词分隔符")?;
    let inflated = zlib_inflate(&raw[sep + 4..])?;
    let first = decode_gb18030_or_utf8(&inflated);
    let trimmed = first.trim_start_matches('\u{feff}').trim();
    if KUWO_KEY.is_match(trimmed)
        || trimmed
            .lines()
            .next()
            .is_some_and(|line| LRC_LINE.is_match(line.trim()))
    {
        return Ok(trimmed.to_owned());
    }
    let b64: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    let decoded = STANDARD.decode(b64).context("酷我 LRCX Base64 无效")?;
    let xored: Vec<u8> = decoded
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ KUWO_XOR_KEY[i % KUWO_XOR_KEY.len()])
        .collect();
    Ok(decode_gb18030_or_utf8(&xored)
        .trim_start_matches('\u{feff}')
        .to_owned())
}

pub fn parse_kuwo_lrcx(raw: &str) -> Result<Vec<Line>> {
    let (k1, k2) = KUWO_KEY
        .captures(raw)
        .and_then(|c| i64::from_str_radix(&c[1], 8).ok())
        .map(|v| (v / 10, v % 10))
        .unwrap_or((0, 0));
    let offset_ms: i64 = OFFSET_TAG
        .captures(raw)
        .and_then(|c| c[1].parse().ok())
        .unwrap_or(0);

    let mut lines = Vec::new();
    for row in raw.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let Some(cap) = LRC_LINE.captures(row) else {
            continue;
        };
        let mins: i64 = cap[1].parse()?;
        let secs: i64 = cap[2].parse()?;
        let frac = cap.get(3).map_or(0i64, |m| {
            let s = m.as_str();
            let v: i64 = s.parse().unwrap_or(0);
            match s.len() {
                1 => v * 100,
                2 => v * 10,
                _ => v,
            }
        });
        let start_ms = (mins * 60_000 + secs * 1_000 + frac + offset_ms).max(0) as u64;
        let body = &cap[4];
        let mut words = Vec::new();
        let mut plain_text = String::new();
        for w in KUWO_WORD.captures_iter(body) {
            let p1: i64 = w[1].parse().unwrap_or(0);
            let p2: i64 = w[2].parse().unwrap_or(0);
            let text = &w[3];
            plain_text.push_str(text);
            if k1 > 0 && k2 > 0 {
                let word_offset = (p1 + p2) / (2 * k1);
                let word_dur = ((p1 - p2) / (2 * k2)).max(0);
                let ws = (start_ms as i64 + word_offset).max(0) as u64;
                let we = ws.saturating_add(word_dur as u64);
                words.push(Word {
                    text: text.to_owned(),
                    start: Some(ws),
                    end: Some(we),
                });
            }
        }
        let monotonic = !words.is_empty()
            && words
                .windows(2)
                .all(|pair| pair[0].start.unwrap_or(0) <= pair[1].start.unwrap_or(0));
        if monotonic && !plain_text.trim().is_empty() {
            lines.push(Line {
                words,
                ..Default::default()
            });
        } else {
            let text = if plain_text.is_empty() {
                body.trim().to_owned()
            } else {
                plain_text
            };
            if !text.trim().is_empty() {
                lines.push(Line {
                    words: vec![Word {
                        text,
                        start: Some(start_ms),
                        end: None,
                    }],
                    ..Default::default()
                });
            }
        }
    }
    ensure!(!lines.is_empty(), "无效酷我歌词");
    Ok(lines)
}

// --- Soda Music word-synced format: [start,dur]<offset,dur,0>word ---

pub fn parse_soda_lyrics(raw: &str) -> Result<Vec<Line>> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.starts_with("<tt") || trimmed.starts_with("<?xml") {
        return Ok(lyrics::parse(trimmed)?.lines);
    }
    if !YRC_OR_RANGE.is_match(trimmed) {
        return Ok(lyrics::parse(trimmed)?.lines);
    }
    let mut lines = Vec::new();
    for row in trimmed.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let Some(cap) = RANGE_LINE.captures(row) else {
            continue;
        };
        let start: u64 = cap[1].parse()?;
        let dur: u64 = cap[2].parse()?;
        let end = start.saturating_add(dur);
        let body = &cap[3];
        let mut words = Vec::new();
        let mut iter = KRC_WORD.captures_iter(body).peekable();
        while let Some(c) = iter.next() {
            let m = c.get(0).unwrap();
            let rel: u64 = c[1].parse()?;
            let wdur: u64 = c[2].parse()?;
            let from = start.saturating_add(rel);
            let to = from.saturating_add(wdur);
            let text_end = iter.peek().map_or(body.len(), |n| n.get(0).unwrap().start());
            let text = &body[m.end()..text_end];
            words.push(Word {
                text: text.to_owned(),
                start: Some(from),
                end: Some(to),
            });
        }
        if words.is_empty() {
            if !body.trim().is_empty() {
                lines.push(Line {
                    words: vec![Word {
                        text: body.to_owned(),
                        start: Some(start),
                        end: Some(end),
                    }],
                    ..Default::default()
                });
            }
        } else {
            lines.push(Line {
                words,
                ..Default::default()
            });
        }
    }
    ensure!(!lines.is_empty(), "无效汽水歌词");
    Ok(lines)
}

// --- LRCLIB Lyricsfile 1.0 YAML parser ---

pub struct LyricsfileResult {
    pub lines: Vec<Line>,
    pub instrumental: bool,
}

fn unquote_yaml(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s == "null" || s == "~" {
        return None;
    }
    if s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2 {
        return Some(s[1..s.len() - 1].replace("''", "'"));
    }
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        let inner = &s[1..s.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        out.push(c);
                    }
                }
                Some(other) => out.push(other),
                None => break,
            }
        }
        return Some(out);
    }
    Some(s.to_owned())
}

pub fn parse_lyricsfile(raw: &str) -> Result<LyricsfileResult> {
    #[derive(Default)]
    struct RawWord {
        text: String,
        start_ms: Option<u64>,
        end_ms: Option<u64>,
    }
    #[derive(Default)]
    struct RawLine {
        text: String,
        start_ms: Option<u64>,
        end_ms: Option<u64>,
        words: Vec<RawWord>,
    }

    let mut instrumental = false;
    let mut raw_lines: Vec<RawLine> = Vec::new();
    let mut plain_lines: Vec<String> = Vec::new();

    #[derive(PartialEq, Eq)]
    enum Section {
        None,
        Metadata,
        Lines,
        PlainBlock(usize),
    }

    let mut section = Section::None;
    let mut in_words = false;

    for raw_row in raw.lines() {
        let indent = raw_row.bytes().take_while(|&b| b == b' ').count();
        let trimmed = raw_row.trim();
        if let Section::PlainBlock(block_indent) = section {
            if trimmed.is_empty() {
                plain_lines.push(String::new());
                continue;
            }
            if indent > block_indent {
                plain_lines.push(raw_row[block_indent.min(raw_row.len())..].trim_start().to_owned());
                continue;
            }
            section = Section::None;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if indent == 0 {
            in_words = false;
            if trimmed == "metadata:" {
                section = Section::Metadata;
                continue;
            }
            if trimmed == "lines:" {
                section = Section::Lines;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("plain:") {
                let v = rest.trim();
                if v.starts_with('|') || v.starts_with('>') {
                    section = Section::PlainBlock(0);
                } else if let Some(s) = unquote_yaml(v) {
                    plain_lines.extend(s.lines().map(str::to_owned));
                    section = Section::None;
                }
                continue;
            }
            section = Section::None;
            continue;
        }

        match section {
            Section::Metadata => {
                if let Some((k, v)) = trimmed.split_once(':')
                    && k.trim() == "instrumental"
                    && v.trim().eq_ignore_ascii_case("true")
                {
                    instrumental = true;
                }
            }
            Section::Lines => {
                if let Some(item) = trimmed.strip_prefix("- ") {
                    if indent <= 2 {
                        in_words = false;
                        raw_lines.push(RawLine::default());
                        if let Some((k, v)) = item.split_once(':') {
                            let cur = raw_lines.last_mut().unwrap();
                            match k.trim() {
                                "text" => cur.text = unquote_yaml(v).unwrap_or_default(),
                                "start_ms" => cur.start_ms = v.trim().parse().ok(),
                                "end_ms" => cur.end_ms = v.trim().parse().ok(),
                                _ => {}
                            }
                        }
                    } else if in_words && let Some(cur) = raw_lines.last_mut() {
                        cur.words.push(RawWord::default());
                        if let Some((k, v)) = item.split_once(':') {
                            let w = cur.words.last_mut().unwrap();
                            match k.trim() {
                                "text" => w.text = unquote_yaml(v).unwrap_or_default(),
                                "start_ms" => w.start_ms = v.trim().parse().ok(),
                                "end_ms" => w.end_ms = v.trim().parse().ok(),
                                _ => {}
                            }
                        }
                    }
                } else if trimmed == "words:" {
                    in_words = true;
                } else if let Some((k, v)) = trimmed.split_once(':') {
                    let key = k.trim();
                    if in_words && indent >= 6 {
                        if let Some(w) = raw_lines.last_mut().and_then(|l| l.words.last_mut()) {
                            match key {
                                "text" => w.text = unquote_yaml(v).unwrap_or_default(),
                                "start_ms" => w.start_ms = v.trim().parse().ok(),
                                "end_ms" => w.end_ms = v.trim().parse().ok(),
                                _ => {}
                            }
                        }
                    } else if let Some(cur) = raw_lines.last_mut() {
                        in_words = false;
                        match key {
                            "text" => cur.text = unquote_yaml(v).unwrap_or_default(),
                            "start_ms" => cur.start_ms = v.trim().parse().ok(),
                            "end_ms" => cur.end_ms = v.trim().parse().ok(),
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let mut lines = Vec::new();
    for rl in raw_lines {
        if !rl.words.is_empty() {
            let mut words = Vec::with_capacity(rl.words.len());
            for (idx, rw) in rl.words.iter().enumerate() {
                let start = rw.start_ms.or(rl.start_ms);
                let next_start = rl.words.get(idx + 1).and_then(|n| n.start_ms);
                let end = rw
                    .end_ms
                    .filter(|&e| start.is_none_or(|s| e >= s))
                    .or(next_start)
                    .or(rl.end_ms)
                    .or(start);
                words.push(Word {
                    text: rw.text.clone(),
                    start,
                    end,
                });
            }
            if words.iter().any(|w| !w.text.trim().is_empty()) {
                lines.push(Line {
                    words,
                    ..Default::default()
                });
            }
        } else if !rl.text.trim().is_empty() {
            lines.push(Line {
                words: vec![Word {
                    text: rl.text,
                    start: rl.start_ms,
                    end: rl.end_ms,
                }],
                ..Default::default()
            });
        }
    }

    if !lines.is_empty() {
        return Ok(LyricsfileResult {
            lines,
            instrumental: false,
        });
    }
    if instrumental {
        return Ok(LyricsfileResult {
            lines: Vec::new(),
            instrumental: true,
        });
    }
    let plain: Vec<Line> = plain_lines
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(|text| Line {
            words: vec![Word {
                text,
                start: None,
                end: None,
            }],
            ..Default::default()
        })
        .collect();
    ensure!(!plain.is_empty(), "无效 lyricsfile");
    Ok(LyricsfileResult {
        lines: plain,
        instrumental: false,
    })
}

// --- PetitLyrics WSY/LSY XML & binary rejection ---

pub fn decode_petitlyrics_bytes(encoded: &str) -> Result<Vec<u8>> {
    let cleaned: String = encoded.split_whitespace().collect();
    let bytes = STANDARD.decode(cleaned).context("PetitLyrics Base64 无效")?;
    ensure!(
        !(bytes.len() >= 8 && &bytes[..8] == b"MHDROBJT"),
        "PetitLyrics 返回了不受支持的受保护二进制歌词"
    );
    Ok(bytes)
}

fn parse_petit_time(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(ms) = s.parse::<u64>() {
        return Some(ms);
    }
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() == 2 {
        let mins: f64 = parts[0].parse().ok()?;
        let secs: f64 = parts[1].parse().ok()?;
        if mins >= 0.0 && secs >= 0.0 {
            return Some(((mins * 60.0 + secs) * 1000.0).round() as u64);
        }
    }
    None
}

fn xml_child_text(node: roxmltree::Node, name: &str) -> Option<String> {
    node.children()
        .find(|n| n.has_tag_name(name))
        .and_then(|n| n.text())
        .map(str::to_owned)
}

pub fn parse_petitlyrics_wsy(xml: &str) -> Result<Vec<Line>> {
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}'))?;
    let mut lines = Vec::new();
    for line_node in doc.descendants().filter(|n| n.has_tag_name("line")) {
        let mut words = Vec::new();
        for word_node in line_node.children().filter(|n| n.has_tag_name("word")) {
            let text = xml_child_text(word_node, "wordstring")
                .or_else(|| word_node.text().map(str::to_owned))
                .unwrap_or_default();
            if text.is_empty() {
                continue;
            }
            let start = word_node
                .attribute("starttime")
                .or_else(|| {
                    word_node
                        .children()
                        .find(|n| n.has_tag_name("starttime"))
                        .and_then(|n| n.text())
                })
                .and_then(parse_petit_time);
            let end = word_node
                .attribute("endtime")
                .or_else(|| {
                    word_node
                        .children()
                        .find(|n| n.has_tag_name("endtime"))
                        .and_then(|n| n.text())
                })
                .and_then(parse_petit_time);
            words.push(Word { text, start, end });
        }
        if !words.is_empty() {
            lines.push(Line {
                words,
                ..Default::default()
            });
            continue;
        }
        if let Some(text) = xml_child_text(line_node, "linestring")
            && !text.trim().is_empty()
        {
            let start = line_node
                .attribute("starttime")
                .or_else(|| {
                    line_node
                        .children()
                        .find(|n| n.has_tag_name("starttime"))
                        .and_then(|n| n.text())
                })
                .and_then(parse_petit_time);
            let end = line_node
                .attribute("endtime")
                .or_else(|| {
                    line_node
                        .children()
                        .find(|n| n.has_tag_name("endtime"))
                        .and_then(|n| n.text())
                })
                .and_then(parse_petit_time);
            lines.push(Line {
                words: vec![Word { text, start, end }],
                ..Default::default()
            });
        }
    }
    ensure!(!lines.is_empty(), "无效 PetitLyrics 同步歌词");
    Ok(lines)
}

// --- Instrumental detection & granularity classification ---

pub fn is_instrumental_lines(lines: &[Line]) -> bool {
    const NOTICES: &[&str] = &[
        "纯音乐",
        "纯音乐请欣赏",
        "纯音乐敬请欣赏",
        "此歌曲为纯音乐",
        "本歌曲为纯音乐",
        "此歌曲为纯音乐请欣赏",
        "本歌曲为纯音乐请欣赏",
        "此歌曲为没有填词的纯音乐请您欣赏",
        "此歌曲为没有填词的纯音乐请欣赏",
        "没有填词的纯音乐请欣赏",
        "instrumental",
        "instrumentalmusic",
        "instrumentalpleaseenjoy",
        "instrumentalmusicpleaseenjoy",
        "thisisaninstrumental",
        "thisisaninstrumentalpleaseenjoy",
    ];
    let mut texts = Vec::new();
    for line in lines {
        let joined: String = line.words.iter().map(|w| w.text.as_str()).collect();
        for s in [joined.as_str(), line.translation.as_str(), line.roman.as_str()] {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                texts.push(trimmed.to_owned());
            }
        }
    }
    if texts.is_empty() {
        return false;
    }
    texts.iter().all(|t| {
        let norm: String = t
            .to_lowercase()
            .chars()
            .map(|c| match c {
                '純' => '纯',
                '樂' => '乐',
                '賞' => '赏',
                '為' => '为',
                '詞' => '词',
                '沒' => '没',
                '請' => '请',
                other => other,
            })
            .filter(|c| c.is_alphanumeric())
            .collect();
        NOTICES.contains(&norm.as_str())
    })
}

pub fn has_valid_word_timing(line: &Line) -> bool {
    if line.words.len() < 2 {
        // Single-word line counts as word-timed only if it has an explicit end > start
        return line.words.first().is_some_and(|w| {
            matches!((w.start, w.end), (Some(s), Some(e)) if s <= e)
        });
    }
    let all_bounds = line
        .words
        .iter()
        .all(|w| matches!((w.start, w.end), (Some(s), Some(e)) if s <= e));
    all_bounds
        && line.words.windows(2).all(|p| {
            p[0].start.unwrap() <= p[1].start.unwrap() && p[0].end.unwrap() <= p[1].end.unwrap()
        })
}

pub fn classify_granularity(lines: &[Line]) -> &'static str {
    let primary: Vec<&Line> = lines
        .iter()
        .filter(|l| !l.bg && l.words.iter().any(|w| !w.text.trim().is_empty()))
        .collect();
    let timed: Vec<&Line> = primary
        .iter()
        .copied()
        .filter(|l| l.words.first().and_then(|w| w.start).is_some())
        .collect();
    if timed.is_empty() {
        return "plain";
    }
    let word_timed = timed
        .iter()
        .filter(|l| l.words.len() >= 2 && has_valid_word_timing(l))
        .count();
    if word_timed * 10 >= timed.len() * 8 {
        "word"
    } else {
        "line"
    }
}

// --- Monotonic ±1200ms secondary track alignment (translation & romanization) ---

fn line_text(line: &Line) -> String {
    line.words.iter().map(|w| w.text.as_str()).collect::<String>()
}

fn align_secondary(originals: &[Line], secondary: &[Line]) -> Vec<Option<String>> {
    let usable: Vec<(Option<u64>, String)> = secondary
        .iter()
        .map(|l| (l.words.first().and_then(|w| w.start), line_text(l).trim().to_owned()))
        .filter(|(_, text)| !text.is_empty())
        .collect();
    if usable.is_empty() {
        return vec![None; originals.len()];
    }
    let has_timed = usable.iter().any(|(t, _)| t.is_some());
    if !has_timed {
        if usable.len() == originals.len() {
            return usable.into_iter().map(|(_, t)| Some(t)).collect();
        }
        return vec![None; originals.len()];
    }
    let mut timed: Vec<(u64, String)> = usable
        .into_iter()
        .filter_map(|(t, s)| t.map(|ms| (ms, s)))
        .collect();
    timed.sort_by_key(|(ms, _)| *ms);

    let mut out = vec![None; originals.len()];
    let mut cursor = 0usize;
    let mut starts = originals
        .iter()
        .enumerate()
        .filter_map(|(idx, line)| Some((idx, line, line.words.first()?.start?)))
        .peekable();
    while let Some((idx, orig, start)) = starts.next() {
        let min_time = start.saturating_sub(SECONDARY_TOLERANCE_MS);
        let max_time = start.saturating_add(SECONDARY_TOLERANCE_MS);
        while cursor < timed.len() && timed[cursor].0 < min_time {
            cursor += 1;
        }
        let mut best: Option<(usize, u64)> = None;
        for (j, (t, _)) in timed.iter().enumerate().skip(cursor) {
            if *t > max_time {
                break;
            }
            let dist = t.abs_diff(start);
            // A missing translation must not pull the next cue's text forward.
            if starts.peek().is_some_and(|(_, _, next)| t.abs_diff(*next) < dist) {
                continue;
            }
            if best.is_none_or(|(_, d)| dist < d) {
                best = Some((j, dist));
            }
        }
        if let Some((best_idx, _)) = best {
            let orig_text = line_text(orig).trim().to_owned();
            if timed[best_idx].1 != orig_text {
                out[idx] = Some(timed[best_idx].1.clone());
            }
            cursor = best_idx + 1;
        }
    }
    out
}

pub fn merge_secondary_tracks(
    originals: &mut [Line],
    translation: Option<&[Line]>,
    romanization: Option<&[Line]>,
) -> bool {
    let mut merged = false;
    if let Some(tr) = translation {
        let aligned = align_secondary(originals, tr);
        for (line, val) in originals.iter_mut().zip(aligned) {
            if let Some(text) = val
                && line.translation.is_empty()
            {
                line.translation = text;
                merged = true;
            }
        }
    }
    if let Some(rm) = romanization {
        let aligned = align_secondary(originals, rm);
        for (line, val) in originals.iter_mut().zip(aligned) {
            if let Some(text) = val
                && line.roman.is_empty()
            {
                line.roman = text;
                merged = true;
            }
        }
    }
    merged
}

/// Normalize timing bounds on parsed lines so rendering to TTML never fails on zero-length
/// or overlapping trailing tokens, without fabricating fake timing on untimed lines.
pub fn sanitize_lines_for_ttml(lines: &mut [Line]) {
    let starts: Vec<Option<u64>> = lines
        .iter()
        .map(|l| l.words.first().and_then(|w| w.start))
        .collect();
    for (i, line) in lines.iter_mut().enumerate() {
        let Some(line_start) = line.words.first().and_then(|w| w.start) else {
            continue;
        };
        let next_start = starts.get(i + 1).copied().flatten();
        let mut prev_start = line_start;
        let len = line.words.len();
        for (j, w) in line.words.iter_mut().enumerate() {
            let s = w.start.unwrap_or(prev_start).max(prev_start);
            w.start = Some(s);
            prev_start = s;
            let fallback_end = if j + 1 < len {
                None
            } else {
                next_start.filter(|&t| t > s).or(Some(s.saturating_add(3000)))
            };
            let mut e = w.end.or(fallback_end).unwrap_or(s.saturating_add(1));
            if e <= s {
                e = s.saturating_add(1);
            }
            w.end = Some(e);
        }
        // Ensure line's final word end >= every word's end in the line
        let max_end = line
            .words
            .iter()
            .filter_map(|w| w.end)
            .max()
            .unwrap_or(line_start.saturating_add(1));
        if let Some(last) = line.words.last_mut() {
            last.end = Some(last.end.unwrap_or(max_end).max(max_end));
        }
    }
}

/// Keep roles intact until preview chooses a display format.
pub fn render_lossless(lines: &[Line], metadata: &[(String, String)]) -> Result<String> {
    let any_timed = lines
        .iter()
        .any(|l| l.words.first().and_then(|w| w.start).is_some());
    if !any_timed {
        return lyrics::render(lines, "TXT");
    }
    let has_rich = lines.iter().any(|l| {
        l.words.len() > 1
            || !l.translation.is_empty()
            || !l.roman.is_empty()
            || l.bg
            || l.duet
    });
    if has_rich {
        let mut sanitized = lines.to_vec();
        sanitize_lines_for_ttml(&mut sanitized);
        // Filter out any completely untimed rows if mixed
        sanitized.retain(|l| l.words.first().and_then(|w| w.start).is_some());
        if !sanitized.is_empty() {
            return lyrics::render_with_metadata(&sanitized, "TTML", metadata);
        }
    }
    let timed_only: Vec<Line> = lines
        .iter()
        .filter(|l| l.words.first().and_then(|w| w.start).is_some())
        .cloned()
        .collect();
    if !timed_only.is_empty() {
        return lyrics::render(&timed_only, "LRC");
    }
    Err(anyhow!("暂无可用歌词，请选择其他版本"))
}

pub fn parse_auto(raw: &str) -> Result<Vec<Line>> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        bail!("暂无可用歌词，请选择其他版本");
    }
    if trimmed.starts_with("<?xml") || trimmed.starts_with("<tt") {
        return Ok(lyrics::parse(trimmed)?.lines);
    }
    if YRC_OR_RANGE.is_match(trimmed) {
        // Distinguish Soda (`[start,dur]<rel,dur,0>text`), YRC (`[start,dur](abs,dur,0)text`), QRC (`[start,dur]text(abs,dur)`)
        if KRC_WORD.is_match(trimmed) {
            return parse_soda_lyrics(trimmed);
        }
        if let Ok(doc) = lyrics::parse(trimmed) {
            return Ok(doc.lines);
        }
        return parse_qrc(trimmed);
    }
    Ok(lyrics::parse(trimmed)?.lines)
}
