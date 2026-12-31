//! Images are taken only on a paste shortcut. No decoder or clipboard listener stays running.
use super::api::*;
const MAX_BYTES: usize = 32 << 20;
const MAX_PIXELS: usize = 8 << 20;

pub enum Image { Png(Vec<u8>), Dib(Vec<u8>) }
fn dimensions(w: usize, h: usize) -> bool { w != 0 && h != 0 && w <= 4096 && h <= 4096 && w.checked_mul(h).is_some_and(|n| n <= MAX_PIXELS) }

/// Clipboard allocations can be padded. Take only the PNG through IEND and reject oversized dimensions.
fn png(b: &[u8]) -> Option<&[u8]> {
    if b.get(..8)? != b"\x89PNG\r\n\x1a\n" { return None; }
    let n = |i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize);
    if n(8)? != 13 || b.get(12..16)? != b"IHDR" || !dimensions(n(16)?, n(20)?) { return None; }
    let (mut i, mut data) = (8usize, false);
    while i + 12 <= b.len() {
        let len = n(i)?;
        let end = i.checked_add(12)?.checked_add(len)?;
        if end > b.len() || end > MAX_BYTES { return None; }
        match b.get(i + 4..i + 8)? { b"IDAT" => data = true, b"IEND" if len == 0 && data => return b.get(..end), b"IEND" => return None, _ => {} }
        i = end;
    }
    None
}

/// Common uncompressed Windows screenshots, including bottom-up and top-down DIBs.
fn dib(b: &[u8]) -> Option<(usize, usize, usize, usize, usize, bool)> {
    let n = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let header = n(0)? as usize;
    if !matches!(header, 40 | 108 | 124) { return None; }
    let (w, signed_h) = (n(4)? as i32, n(8)? as i32);
    if w <= 0 || signed_h == 0 { return None; }
    let (w, h) = (w as usize, signed_h.unsigned_abs() as usize);
    let (planes, bits) = (u16::from_le_bytes(b.get(12..14)?.try_into().ok()?), u16::from_le_bytes(b.get(14..16)?.try_into().ok()?));
    if planes != 1 || !matches!(bits, 24 | 32) || !dimensions(w, h) || n(32)? != 0 { return None; }
    let (compression, mut offset) = (n(16)?, header);
    if compression == 3 && bits == 32 {
        // Only the usual BGR byte order; no color profile or arbitrary channel masks.
        if (n(40)?, n(44)?, n(48)?) != (0x00ff0000, 0x0000ff00, 0x000000ff) { return None; }
        if header == 40 { offset += 12; }
    } else if compression != 0 { return None; }
    if header == 124 && n(116)? != 0 { return None; }
    let depth = bits as usize / 8;
    let stride = w.checked_mul(depth)?.checked_add(3)? & !3;
    let end = offset.checked_add(stride.checked_mul(h)?)?;
    if end > b.len() || end > MAX_BYTES { return None; }
    Some((w, h, stride, depth, offset, signed_h < 0))
}

fn dib_png(b: &[u8]) -> Option<Vec<u8>> {
    let (w, h, stride, depth, at, top) = dib(b)?;
    let p = tinydroid_core::gfx::image::encode_png(w, h, true, &|x, y| {
        let i = at + (if top { y } else { h - y - 1 }) * stride + x * depth;
        0xff000000 | (b[i + 2] as u32) << 16 | (b[i + 1] as u32) << 8 | b[i] as u32
    });
    (p.len() <= MAX_BYTES).then_some(p)
}

impl Image {
    /// The clipboard is already open. Copy a bounded allocation before releasing it.
    pub unsafe fn read() -> Option<Image> {
        let registered = RegisterClipboardFormatW(wide("PNG").as_ptr());
        for f in [registered, 17, 8] {
            if f == 0 { continue; }
            let h = GetClipboardData(f);
            if h == 0 { continue; }
            let n = GlobalSize(h);
            if n == 0 || n > MAX_BYTES { continue; }
            let p = GlobalLock(h);
            if p.is_null() { continue; }
            let b = std::slice::from_raw_parts(p.cast::<u8>(), n);
            let image = if f == registered { png(b).map(|p| Image::Png(p.to_vec())) }
            else { dib(b).map(|(_, h, stride, _, at, _)| Image::Dib(b[..at + stride * h].to_vec())) };
            GlobalUnlock(h);
            if image.is_some() { return image; }
        }
        None
    }
    pub fn png(self) -> Option<Vec<u8>> {
        match self {
            Image::Png(b) => Some(b),
            Image::Dib(b) => dib_png(&b),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screenshot_dib_bounds_and_rows() {
        let mut b = vec![0; 40 + 8 * 2];
        for (i, n) in [(0, 40i32), (4, 2), (8, 2)] { b[i..i + 4].copy_from_slice(&n.to_le_bytes()); }
        b[12] = 1; b[14] = 24;
        assert_eq!(dib(&b), Some((2, 2, 8, 3, 40, false)));
        // The bottom row is red then blue, the top row green then white.
        b[40..46].copy_from_slice(&[0, 0, 255, 255, 0, 0]);
        b[48..54].copy_from_slice(&[0, 255, 0, 255, 255, 255]);
        let png = dib_png(&b).unwrap();
        let bitmap = tinydroid_core::gfx::image::png(&png, 1, false).unwrap();
        let mut row = [0; 2]; bitmap.line(0, &mut row);
        assert_eq!(row, [0xff00ff00, 0xffffffff]); bitmap.line(1, &mut row);
        assert_eq!(row, [0xffff0000, 0xff0000ff]);

        b[8..12].copy_from_slice(&(-2i32).to_le_bytes());
        assert_eq!(dib(&b), Some((2, 2, 8, 3, 40, true)));
        assert!(dib(&b[..55]).is_none());
        b[4..8].copy_from_slice(&i32::MAX.to_le_bytes()); assert!(dib(&b).is_none());
    }
    #[test]
    fn png_bounds_and_padding() {
        let mut b = tinydroid_core::gfx::image::encode_png(2, 2, true, &|_, _| 0xff2468ac);
        let n = b.len(); b.extend([0; 16]);
        assert_eq!(png(&b).unwrap().len(), n);
        assert!(png(&b[..n - 1]).is_none());
        b[16..20].copy_from_slice(&u32::MAX.to_be_bytes()); assert!(png(&b).is_none());
    }
}
