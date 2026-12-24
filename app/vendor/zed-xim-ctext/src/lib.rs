//! A parser for the compound text encoding used by the X Input Method protocol.
//!
//! Currently only support utf8 mode. This is intended to be used as a building block for
//! higher level libraries. See the [`xim`] crate for an example.
//!
//! [xim]: https://crates.io/crates/xim

#![no_std]
#![allow(clippy::uninlined_format_args)]
#![forbid(unsafe_code, future_incompatible)]

extern crate alloc;

#[cfg(feature = "std")]
extern crate std;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

#[cfg(feature = "std")]
use std::io::{self, Write};

const UTF8_START: &[u8] = &[0x1B, 0x25, 0x47];
const UTF8_END: &[u8] = &[0x1B, 0x25, 0x40];

/// Wrapper for reduce allocation
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct CText<'s> {
    utf8: &'s str,
}

impl<'s> fmt::Debug for CText<'s> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.utf8)
    }
}

impl<'s> fmt::Display for CText<'s> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.utf8)
    }
}

impl<'s> CText<'s> {
    pub const fn new(utf8: &'s str) -> Self {
        Self { utf8 }
    }

    pub const fn len(self) -> usize {
        self.utf8.len() + UTF8_START.len() + UTF8_END.len()
    }

    pub const fn is_empty(self) -> bool {
        self.utf8.is_empty()
    }

    #[cfg(feature = "std")]
    pub fn write(self, mut out: impl Write) -> io::Result<usize> {
        let mut writed = 0;
        writed += out.write(UTF8_START)?;
        writed += out.write(self.utf8.as_bytes())?;
        writed += out.write(UTF8_END)?;
        Ok(writed)
    }
}

/// Encoding utf8 to COMPOUND_TEXT with utf8 escape
pub fn utf8_to_compound_text(text: &str) -> Vec<u8> {
    let mut ret = Vec::with_capacity(text.len() + 6);
    ret.extend_from_slice(UTF8_START);
    ret.extend_from_slice(text.as_bytes());
    ret.extend_from_slice(UTF8_END);
    ret
}

#[derive(Debug, Clone)]
pub enum DecodeError {
    InvalidEncoding,
    UnsupportedEncoding,
    Utf8Error(alloc::string::FromUtf8Error),
}

impl From<alloc::string::FromUtf8Error> for DecodeError {
    fn from(err: alloc::string::FromUtf8Error) -> Self {
        DecodeError::Utf8Error(err)
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEncoding => write!(f, "Invalid compound text"),
            Self::UnsupportedEncoding => write!(f, "This encoding is not supported yet"),
            Self::Utf8Error(e) => write!(f, "Not a valid utf8 {}", e),
        }
    }
}

/// What the bytes below (`GL`) or above (`GR`) 0x80 stand for.
#[derive(Clone, Copy, PartialEq)]
enum Set {
    Ascii,
    Latin(&'static encoding_rs::Encoding),
    Latin1,
    Kana,
    Wide(&'static encoding_rs::Encoding),
    Unknown,
}

fn decode(set: Set, bytes: &[u8], out: &mut String) {
    let high = |b: &u8| b | 0x80;
    match set {
        Set::Ascii => out.extend(bytes.iter().map(|b| (b & 0x7f) as char)),
        Set::Latin1 => out.extend(bytes.iter().map(|b| *b as char)),
        Set::Kana => out.extend(
            bytes
                .iter()
                .filter_map(|b| char::from_u32(0xff61 + u32::from(high(b)).checked_sub(0xa1)?)),
        ),
        Set::Latin(encoding) => {
            out.push_str(&encoding.decode_without_bom_handling(bytes).0);
        }
        // The two-byte sets are the EUC form of each language with the top bits taken off.
        Set::Wide(encoding) => {
            let bytes: Vec<u8> = bytes.iter().map(high).collect();
            out.push_str(&encoding.decode_without_bom_handling(&bytes).0);
        }
        Set::Unknown => out.extend(bytes.chunks(2).map(|_| '\u{fffd}')),
    }
}

/// Local patch (Raftmates): reads the text the way the format is written down, as a stream with two
/// sets of letters that escape sequences change. The original threw away what followed the end of
/// a UTF-8 part, so "cười" lost its last letter, and nearly every Vietnamese word with it.
pub fn compound_text_to_utf8(bytes: &[u8]) -> Result<String, DecodeError> {
    use encoding_rs as e;
    let mut out = String::new();
    let (mut low, mut high) = (Set::Ascii, Set::Latin1);
    let mut rest = bytes;
    while let Some(&first) = rest.first() {
        if first != 0x1b {
            let below = first < 0x80;
            let n = rest
                .iter()
                .position(|b| *b == 0x1b || (*b < 0x80) != below)
                .unwrap_or(rest.len());
            let (run, more) = rest.split_at(n);
            // Line ends and tabs are themselves in every set.
            if below && low != Set::Ascii {
                for part in run.split_inclusive(|b| *b < 0x21) {
                    match part.split_last() {
                        Some((last, letters)) if *last < 0x21 => {
                            decode(low, letters, &mut out);
                            out.push(*last as char);
                        }
                        _ => decode(low, part, &mut out),
                    }
                }
            } else {
                decode(if below { low } else { high }, run, &mut out);
            }
            rest = more;
            continue;
        }
        let wide = |b: u8| match b {
            b'A' => Set::Wide(e::GBK),
            b'B' => Set::Wide(e::EUC_JP),
            b'C' => Set::Wide(e::EUC_KR),
            _ => Set::Unknown,
        };
        let used = match rest[1..] {
            [b'%', b'G', ref text @ ..] => {
                let end = text
                    .windows(3)
                    .position(|w| w == UTF8_END)
                    .unwrap_or(text.len());
                out.push_str(&String::from_utf8(text[..end].to_vec())?);
                3 + end + if end < text.len() { 3 } else { 0 }
            }
            [b'%', b'@', ..] => 3,
            // A part in an encoding known only by name: there is no telling what it says.
            [b'%', b'/', _, m, l, ref text @ ..] => {
                let n = usize::from(m & 0x7f) * 128 + usize::from(l & 0x7f);
                out.push('\u{fffd}');
                6 + n.min(text.len())
            }
            [b'$', b'(', set, ..] => {
                low = wide(set);
                4
            }
            [b'$', b')', set, ..] => {
                high = wide(set);
                4
            }
            [b'(', set, ..] => {
                low = if set == b'I' { Set::Kana } else { Set::Ascii };
                3
            }
            [b')', set, ..] => {
                high = if set == b'I' { Set::Kana } else { Set::Unknown };
                3
            }
            [b'-', set, ..] => {
                high = match set {
                    b'A' => Set::Latin1,
                    b'B' => Set::Latin(e::ISO_8859_2),
                    b'C' => Set::Latin(e::ISO_8859_3),
                    b'D' => Set::Latin(e::ISO_8859_4),
                    b'F' => Set::Latin(e::ISO_8859_7),
                    b'G' => Set::Latin(e::ISO_8859_6),
                    b'H' => Set::Latin(e::ISO_8859_8),
                    b'L' => Set::Latin(e::ISO_8859_5),
                    b'M' => Set::Latin(e::WINDOWS_1254),
                    b'T' => Set::Latin(e::WINDOWS_874),
                    b'V' => Set::Latin(e::ISO_8859_10),
                    b'Y' => Set::Latin(e::ISO_8859_13),
                    b'_' => Set::Latin(e::ISO_8859_14),
                    b'b' => Set::Latin(e::ISO_8859_15),
                    b'f' => Set::Latin(e::ISO_8859_16),
                    _ => Set::Unknown,
                };
                3
            }
            // The direction of the text: `ESC [ 1 ]` and the like.
            [0x5b, ..] => 1 + rest[1..].iter().position(|b| *b == 0x5d).map_or(1, |n| n + 1),
            _ => return Err(DecodeError::InvalidEncoding),
        };
        rest = &rest[used.min(rest.len())..];
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn korean() {
        const UTF8: &str = "가나다";
        const COMP: &[u8] = &[
            27, 37, 71, 234, 176, 128, 235, 130, 152, 235, 139, 164, 27, 37, 64,
        ];
        assert_eq!(crate::utf8_to_compound_text(UTF8), COMP);
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }

    #[test]
    fn iso_2022_jp() {
        const UTF8: &str = "東京";
        const COMP: &[u8] = &[27, 36, 40, 66, 69, 108, 53, 126];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }

    #[test]
    fn iso_2022_jp_long() {
        const UTF8: &str = "知ってるつもり";
        const COMP: &[u8] = &[
            27, 36, 40, 66, 67, 78, 36, 67, 36, 70, 36, 107, 36, 68, 36, 98, 36, 106, 27, 40, 66,
        ];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }

    #[test]
    fn gb2312_cn() {
        const UTF8: &str = "很高兴认识你";
        const COMP: &[u8] = &[
            0x1b, 0x24, 0x28, 0x41, 0x3a, 0x5c, 0x38, 0x5f, 0x50, 0x4b, 0x48, 0x4f, 0x4a, 0x36,
            0x44, 0x63,
        ];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }

    #[test]
    fn gb2312_cn_mixed() {
        const UTF8: &str = "炸哦你";
        const COMP: &[u8] = &[
            0x1b, 0x24, 0x28, 0x42, 0x5f, 0x5a, 0x53, 0x28, 0x1b, 0x24, 0x28, 0x41, 0x44, 0x63,
        ];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }

    #[test]
    fn ks_c_5601() {
        const UTF8: &str = "넌최고야";
        const COMP: &[u8] = &[
            0x1b, 0x24, 0x28, 0x43, 0x33, 0x4d, 0x43, 0x56, 0x30, 0x6d, 0x3e, 0x5f,
        ];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }

    #[test]
    fn iso_8859_1() {
        const UTF8: &str = "¡¸ÀÑâó";
        const COMP: &[u8] = &[0x1b, 0x2d, 0x41, 0xa1, 0xb8, 0xc0, 0xd1, 0xe2, 0xf3];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }

    #[test]
    fn iso_8859_2() {
        const UTF8: &str = "ĄŁĽŚŠŤ";
        const COMP: &[u8] = &[0x1b, 0x2d, 0x42, 0xa1, 0xa3, 0xa5, 0xa6, 0xa9, 0xab];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }

    #[test]
    fn vietnamese_as_xlib_writes_it() {
        for (utf8, comp) in [
            ("cười", &b"c\x1b%G\xc6\xb0\xe1\xbb\x9d\x1b%@i"[..]),
            ("tiếng việt", b"ti\x1b%G\xe1\xba\xbf\x1b%@ng vi\x1b%G\xe1\xbb\x87\x1b%@t"),
            ("đẹp quá", b"\x1b-B\xf0\x1b%G\xe1\xba\xb9\x1b%@p qu\x1b-A\xe1"),
            ("😀 hi", b"\x1b%G\xf0\x9f\x98\x80\x1b%@ hi"),
            ("日本 €", b"\x1b$(BF|K\\ \x1b-b\xa4"),
            ("привет", b"\x1b-L\xdf\xe0\xd8\xd2\xd5\xe2"),
            ("aéb", b"a\xe9b"),
        ] {
            assert_eq!(crate::compound_text_to_utf8(comp).unwrap(), utf8);
        }
    }

    #[test]
    fn broken_text_does_not_panic() {
        let whole = b"a\x1b%Gx\xc6\xb0\x1b%@i\x1b%/1\x80\x86abc\x02def\x1b$(BF|\x1b[1]q\x1b-";
        for n in 0..whole.len() {
            for m in n..=whole.len() {
                let _ = crate::compound_text_to_utf8(&whole[n..m]);
            }
        }
    }
}
