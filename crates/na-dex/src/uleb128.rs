use crate::error::DexError;

/// Lê um inteiro `ULEB128` sem sinal, retornando `(valor, bytes_consumidos)`.
pub fn read_uleb128(bytes: &[u8]) -> Result<(u32, usize), DexError> {
    let mut result: u32 = 0;
    let mut shift = 0u32;
    for (idx, &b) in bytes.iter().take(5).enumerate() {
        result |= ((b & 0x7F) as u32) << shift;
        if (b & 0x80) == 0 {
            return Ok((result, idx + 1));
        }
        shift += 7;
    }
    Err(DexError::InvalidUleb128)
}

/// Lê um inteiro `ULEB128p1` (`valor - 1`, onde `-1` representa `NO_INDEX`).
pub fn read_uleb128p1(bytes: &[u8]) -> Result<(i32, usize), DexError> {
    let (v, used) = read_uleb128(bytes)?;
    Ok(((v as i64 - 1) as i32, used))
}

/// Lê uma string MUTF-8 do formato DEX (`uleb128 utf16_len` seguido dos bytes até `0x00`).
pub fn read_mutf8_string(bytes: &[u8]) -> Result<String, DexError> {
    let (_utf16_len, start) = read_uleb128(bytes)?;
    let rest = bytes.get(start..).ok_or(DexError::OutOfBounds("string_data"))?;
    let nul_pos = rest
        .iter()
        .position(|&b| b == 0)
        .ok_or(DexError::OutOfBounds("string NUL terminator"))?;
    Ok(String::from_utf8_lossy(&rest[..nul_pos]).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_uleb128_and_mutf8() {
        assert_eq!(read_uleb128(&[0x00]).unwrap(), (0, 1));
        assert_eq!(read_uleb128(&[0x80, 0x01]).unwrap(), (128, 2));
        assert_eq!(read_uleb128p1(&[0x00]).unwrap(), (-1, 1));
        assert_eq!(read_mutf8_string(&[0x05, b'H', b'e', b'l', b'l', b'o', 0]).unwrap(), "Hello");
    }
}
