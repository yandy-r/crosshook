//! COMPOUND_TEXT en/decoder: encodes as one UTF-8 segment and decodes the segments XIM
//! servers send (see [`compound_text_to_utf8`]).

#![no_std]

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

/// A character set a COMPOUND_TEXT escape sequence designates to GL or GR.
#[derive(Clone, Copy)]
enum Charset {
    /// ASCII, the initial GL set.
    Ascii,
    /// The right half of an ISO 8859 part (96 characters), decoded byte by byte.
    Single(&'static encoding_rs::Encoding),
    /// A 94x94 set (GB 2312, JIS X 0208, KS C 5601), decoded in pairs as its EUC form.
    Double(&'static encoding_rs::Encoding),
}

/// The right half designated by `ESC 02/13 F` (ISO 8859 parts registered for COMPOUND_TEXT).
fn right_half(final_byte: u8) -> Option<Charset> {
    let encoding = match final_byte {
        // ISO 8859-1: windows-1252 is identical for 0xA0..=0xFF.
        b'A' => encoding_rs::WINDOWS_1252,
        b'B' => encoding_rs::ISO_8859_2,
        b'C' => encoding_rs::ISO_8859_3,
        b'D' => encoding_rs::ISO_8859_4,
        b'F' => encoding_rs::ISO_8859_7,
        b'G' => encoding_rs::ISO_8859_6,
        b'H' => encoding_rs::ISO_8859_8,
        b'L' => encoding_rs::ISO_8859_5,
        // ISO 8859-9: windows-1254 is identical for 0xA0..=0xFF.
        b'M' => encoding_rs::WINDOWS_1254,
        _ => return None,
    };
    Some(Charset::Single(encoding))
}

/// The 94x94 set designated by `ESC 02/04 [02/08|02/09] F`.
fn double_byte(final_byte: u8) -> Option<Charset> {
    let encoding = match final_byte {
        b'A' => encoding_rs::GBK,
        b'B' => encoding_rs::EUC_JP,
        b'C' => encoding_rs::EUC_KR,
        _ => return None,
    };
    Some(Charset::Double(encoding))
}

fn push_decoded(out: &mut String, encoding: &'static encoding_rs::Encoding, bytes: &[u8]) {
    let (text, _) = encoding.decode_without_bom_handling(bytes);
    out.push_str(&text);
}

/// Decodes COMPOUND_TEXT (as produced by `Xutf8TextListToTextProperty` and sent by XIM
/// servers) to UTF-8.
///
/// Handles text that mixes segments: ASCII and the ISO 8859 right halves, the 94x94 sets
/// GB 2312, JIS X 0208 and KS C 5601 in GL or GR, and the UTF-8 extended segment
/// (`ESC % G` ... `ESC % @`). Characters a segment cannot map become U+FFFD; an unknown
/// escape sequence or a truncated double-byte character is an error.
pub fn compound_text_to_utf8(bytes: &[u8]) -> Result<String, DecodeError> {
    let mut out = String::with_capacity(bytes.len());
    let mut gl = Charset::Ascii;
    let mut gr = Charset::Single(encoding_rs::WINDOWS_1252);
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        match byte {
            0x1B => {
                let rest = &bytes[i + 1..];
                match rest {
                    [b'(', b'B', ..] => {
                        gl = Charset::Ascii;
                        i += 3;
                    }
                    [b'-', f, ..] => {
                        gr = right_half(*f).ok_or(DecodeError::UnsupportedEncoding)?;
                        i += 3;
                    }
                    [b'$', b'(', f, ..] => {
                        gl = double_byte(*f).ok_or(DecodeError::UnsupportedEncoding)?;
                        i += 4;
                    }
                    [b'$', b')', f, ..] => {
                        gr = double_byte(*f).ok_or(DecodeError::UnsupportedEncoding)?;
                        i += 4;
                    }
                    // The short form `ESC $ F` designates to GL.
                    [b'$', f @ (b'A' | b'B' | b'C'), ..] => {
                        gl = double_byte(*f).ok_or(DecodeError::UnsupportedEncoding)?;
                        i += 3;
                    }
                    [b'%', b'G', ..] => {
                        let segment = &bytes[i + 3..];
                        let len = segment
                            .windows(UTF8_END.len())
                            .position(|w| w == UTF8_END)
                            .unwrap_or(segment.len());
                        out.push_str(&String::from_utf8(segment[..len].to_vec())?);
                        i += 3 + len + UTF8_END.len().min(segment.len() - len);
                    }
                    _ => return Err(DecodeError::InvalidEncoding),
                }
            }
            // Controls (newline, tab) and the space are the same in every set.
            0x00..=0x20 | 0x7F => {
                out.push(byte as char);
                i += 1;
            }
            0x80..=0x9F => i += 1,
            _ => {
                let (set, high) = if byte < 0x80 { (gl, false) } else { (gr, true) };
                match set {
                    Charset::Ascii => {
                        if high {
                            return Err(DecodeError::InvalidEncoding);
                        }
                        out.push(byte as char);
                        i += 1;
                    }
                    Charset::Single(encoding) => {
                        push_decoded(&mut out, encoding, &[byte | 0x80]);
                        i += 1;
                    }
                    Charset::Double(encoding) => {
                        let second = *bytes.get(i + 1).ok_or(DecodeError::InvalidEncoding)?;
                        push_decoded(&mut out, encoding, &[byte | 0x80, second | 0x80]);
                        i += 2;
                    }
                }
            }
        }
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
    fn iso_2011_jp() {
        const UTF8: &str = "東京";
        const COMP: &[u8] = &[27, 36, 40, 66, 69, 108, 53, 126];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), UTF8);
    }
    // Vectors from libX11 `Xutf8TextListToTextProperty(.., XCompoundTextStyle, ..)` in an
    // en_US.UTF-8 locale, which is how ibus-x11 encodes preedit and commit strings.

    #[test]
    fn korean_ks_c_5601() {
        const COMP: &[u8] = &[27, 36, 40, 67, 71, 81, 49, 57];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), "한국");
    }

    #[test]
    fn simplified_chinese_mixes_jis_and_gb_2312() {
        const COMP: &[u8] = &[
            27, 36, 40, 66, 64, 49, 99, 86, 27, 36, 40, 65, 76, 122, 27, 36, 40, 66, 70, 59,
        ];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), "星穹铁道");
    }

    #[test]
    fn segments_switch_back_to_ascii_for_spaces() {
        const COMP: &[u8] = &[
            27, 36, 40, 66, 67, 102, 74, 56, 27, 40, 66, 32, 27, 36, 40, 67, 71, 81, 49, 57, 27,
            40, 66, 32, 27, 36, 40, 66, 70, 124, 75, 92,
        ];
        assert_eq!(
            crate::compound_text_to_utf8(COMP).unwrap(),
            "中文 한국 日本"
        );
    }

    #[test]
    fn latin_1_is_the_initial_right_half() {
        const COMP: &[u8] = &[67, 97, 102, 233, 32, 27, 36, 40, 66, 70, 124, 75, 92];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), "Café 日本");
        assert_eq!(crate::compound_text_to_utf8(&[239, 241]).unwrap(), "ïñ");
    }

    #[test]
    fn cyrillic_right_half() {
        const COMP: &[u8] = &[27, 45, 76, 224, 227, 225, 225, 218, 216, 217];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), "русский");
    }

    #[test]
    fn ascii_and_utf8_segments_mix() {
        const COMP: &[u8] = &[
            97, 27, 37, 71, 240, 159, 142, 174, 27, 37, 64, 98, 27, 36, 41, 65, 0xD6, 0xD0,
        ];
        assert_eq!(crate::compound_text_to_utf8(COMP).unwrap(), "a🎮b中");
    }

    #[test]
    fn malformed_text_is_an_error_not_a_panic() {
        assert!(crate::compound_text_to_utf8(&[27, 36, 40, 67, 71]).is_err());
        assert!(crate::compound_text_to_utf8(&[27, 36, 40, 90, 33, 33]).is_err());
        assert!(crate::compound_text_to_utf8(&[27, 99]).is_err());
        assert!(crate::compound_text_to_utf8(&[27]).is_err());
    }

    #[test]
    fn every_truncation_decodes_or_fails_without_a_panic() {
        const COMP: &[u8] = &[
            97, 27, 37, 71, 240, 159, 142, 174, 27, 37, 64, 27, 45, 76, 224, 27, 36, 40, 67, 71,
            81, 27, 40, 66, 32, 27, 36, 41, 65, 0xD6, 0xD0, 27, 36, 66, 70, 59,
        ];
        for end in 0..=COMP.len() {
            let _ = crate::compound_text_to_utf8(&COMP[..end]);
        }
        // A UTF-8 segment cut before its terminator keeps what arrived.
        assert_eq!(
            crate::compound_text_to_utf8(&[27, 37, 71, 65]).unwrap(),
            "A"
        );
    }
}
