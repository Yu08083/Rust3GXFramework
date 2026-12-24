pub fn slice(bytes: &[u8], offset: usize, size: usize) -> Result<&[u8], String> {
    offset
        .checked_add(size)
        .and_then(|end| bytes.get(offset..end))
        .ok_or_else(|| format!("ファイルが途中で切れています（位置 0x{offset:X}, {size} バイト）"))
}

pub fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let raw = slice(bytes, offset, 2)?;
    Ok(u16::from_le_bytes([raw[0], raw[1]]))
}

pub fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let raw = slice(bytes, offset, 4)?;
    Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
}
