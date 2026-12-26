//! Columns in the encoding a server chose, to and from nit's UTF-16.

use lsp_types as lsp;

/// How the server counts columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Encoding {
    Utf8,
    Utf16,
    Utf32,
}

impl Encoding {
    pub(super) fn of(kind: Option<&lsp::PositionEncodingKind>) -> Self {
        match kind.map(lsp::PositionEncodingKind::as_str) {
            Some("utf-8") => Self::Utf8,
            Some("utf-32") => Self::Utf32,
            // The protocol's default.
            _ => Self::Utf16,
        }
    }

    /// A UTF-16 column of `line` in this encoding.
    pub(super) fn utf16_to_here(self, line: &str, col: u32) -> u32 {
        let mut units = 0;
        let mut out = 0;
        for ch in line.chars() {
            if units >= col {
                break;
            }
            units += u32::try_from(ch.len_utf16()).unwrap_or(1);
            out += self.width(ch);
        }
        out
    }

    /// This encoding's column of `line` in UTF-16.
    pub(super) fn here_to_utf16(self, line: &str, col: u32) -> u32 {
        let mut here = 0;
        let mut units = 0;
        for ch in line.chars() {
            if here >= col {
                break;
            }
            here += self.width(ch);
            units += u32::try_from(ch.len_utf16()).unwrap_or(1);
        }
        units
    }

    pub(super) fn width(self, ch: char) -> u32 {
        u32::try_from(match self {
            Self::Utf8 => ch.len_utf8(),
            Self::Utf16 => ch.len_utf16(),
            Self::Utf32 => 1,
        })
        .unwrap_or(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_convert_between_utf16_and_the_servers_encoding() {
        let line = "const café = \"é—€\"; export const total = toCents(12.5);";
        // `toCents` starts at UTF-16 column 41.
        assert_eq!(Encoding::Utf8.utf16_to_here(line, 41), 47);
        assert_eq!(Encoding::Utf8.here_to_utf16(line, 47), 41);
        assert_eq!(Encoding::Utf16.utf16_to_here(line, 41), 41);
        assert_eq!(Encoding::Utf32.utf16_to_here(line, 41), 41);
        // An emoji is two UTF-16 units, one UTF-32 character and four UTF-8 bytes.
        let emoji = "let 🦀 = x;";
        assert_eq!(Encoding::Utf32.utf16_to_here(emoji, 7), 6);
        assert_eq!(Encoding::Utf8.utf16_to_here(emoji, 7), 9);
        assert_eq!(Encoding::Utf32.here_to_utf16(emoji, 6), 7);
    }
}
