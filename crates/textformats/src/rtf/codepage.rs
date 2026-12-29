//! Code pages named by `\ansicpg` and by the character sets of fonts.

/// Fonts of this code page hold symbols, not letters.
pub(super) const SYMBOL: u16 = 42;

/// Code page of a `\fcharset`, or `None` to use the document's.
pub(super) fn of_charset(charset: i32) -> Option<u16> {
    Some(match charset {
        0 => 1252,
        2 => SYMBOL,
        77 => 10000,
        128 => 932,
        129 => 949,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        255 => 437,
        _ => return None,
    })
}

pub(super) fn decode(page: u16, bytes: &[u8]) -> String {
    use encoding_rs::*;
    let table = match page {
        SYMBOL => return bytes.iter().filter_map(|&b| char::from_u32(if b < 32 { u32::from(b) } else { 0xf000 + u32::from(b) })).collect(),
        437 => return oem_cp::decode_string_complete_table(bytes, &oem_cp::code_table::DECODING_TABLE_CP437),
        850 => return oem_cp::decode_string_complete_table(bytes, &oem_cp::code_table::DECODING_TABLE_CP850),
        874 => WINDOWS_874,
        932 => SHIFT_JIS,
        936 => GBK,
        949 => EUC_KR,
        950 => BIG5,
        1250 => WINDOWS_1250,
        1251 => WINDOWS_1251,
        1253 => WINDOWS_1253,
        1254 => WINDOWS_1254,
        1255 => WINDOWS_1255,
        1256 => WINDOWS_1256,
        1257 => WINDOWS_1257,
        1258 => WINDOWS_1258,
        10000 => MACINTOSH,
        65001 => UTF_8,
        _ => WINDOWS_1252,
    };
    table.decode_without_bom_handling(bytes).0.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_differ() {
        assert_eq!(decode(1252, b"\xe9"), "é");
        assert_eq!(decode(437, b"\x82"), "é");
        assert_eq!(decode(1251, b"\xe9"), "й");
        assert_eq!(decode(932, b"\x93\xfa"), "日");
        assert_eq!(decode(SYMBOL, b"\xb7"), "\u{f0b7}");
    }
}
