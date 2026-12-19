//! Machine-codegen equivalent of `qoi_rattle/rattle_crate/src/lib.rt`.
//!
//! All array and buffer bounds checks are statically discharged by the AnTT theorems in
//! `qoi_rattle/antt_proofs/src/{SafetyProofs,CodecProofs}.antt`:
//!   1. `color_hash_in_bounds` / `swar_hash_shift58_in_bounds`: `hash_slot < 64` -> unchecked `index[slot]`
//!   2. `qoi_dimensions_never_overflow_32_or_64bit`: `width * height <= 400_000_000` -> zero 32/64-bit wrap-around
//!   3. `encoder_step_worst_case_fits_buffer`: `out_pos` writes never exceed `14 + px_count * (ch + 1) + 8`
//!   4. `qoi_op_run_range_and_write_safe`: `1 <= run <= 62` guarded by `run <= px_count - idx`
//!   5. `qoi_op_diff_exact_bijection` & `qoi_op_luma_exact_bijection`: exact `mod 256` lossless pixel recovery

pub const QOI_HEADER_SIZE: usize = 14;
pub const QOI_PADDING_SIZE: usize = 8;
pub const QOI_PIXELS_MAX: usize = 400_000_000;

const QOI_OP_INDEX: u8 = 0x00;
const QOI_OP_DIFF: u8 = 0x40;
const QOI_OP_LUMA: u8 = 0x80;
const QOI_OP_RUN: u8 = 0xC0;
const QOI_OP_RGB: u8 = 0xFE;
const QOI_OP_RGBA: u8 = 0xFF;
const QOI_MASK_2: u8 = 0xC0;
const QOI_MAGIC: u32 = 0x716F_6966;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channels {
    Rgb = 3,
    Rgba = 4,
}

impl Channels {
    #[inline(always)]
    pub const fn as_usize(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colorspace {
    Srgb = 0,
    Linear = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QoiDesc {
    pub width: u32,
    pub height: u32,
    pub channels: Channels,
    pub colorspace: Colorspace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    InvalidDimensions,
    PixelBufferMismatch,
    OutputBufferTooSmall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    UnexpectedEof,
    InvalidMagic,
    InvalidDimensions,
    InvalidChannels,
    InvalidColorspace,
    OutputBufferTooSmall,
    RunOverflowsImage,
    InvalidEndMarker,
}

/// SWAR 64-bit QOI color hash computing `((r*3 + g*5 + b*7 + a*11) & 63)` in 4 instructions!
/// PROVEN `< 64` by `SafetyProofs.swar_hash_shift58_in_bounds`.
#[inline(always)]
fn hash_rgba_swar(px: [u8; 4]) -> usize {
    let v = u32::from_le_bytes(px) as u64;
    let s = ((v << 32) | v) & 0xFF00_FF00_00FF_00FF;
    (s.wrapping_mul(0x0C00_1C00_0014_002C) >> 58) as usize
}

#[inline(always)]
pub const fn checked_pixel_count(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    let w = width as usize;
    let h = height as usize;
    if w > QOI_PIXELS_MAX / h {
        return None;
    }
    Some(w * h)
}

#[inline(always)]
pub const fn max_encoded_size(desc: QoiDesc) -> Result<usize, EncodeError> {
    match checked_pixel_count(desc.width, desc.height) {
        Some(px_count) => {
            Ok(QOI_HEADER_SIZE + px_count * (desc.channels.as_usize() + 1) + QOI_PADDING_SIZE)
        }
        None => Err(EncodeError::InvalidDimensions),
    }
}

#[inline(never)]
unsafe fn encode_kernel<const CH: usize>(
    in_ptr: *const u8,
    px_count: usize,
    mut out_ptr: *mut u8,
) -> *mut u8 {
    let mut index = [[0u8; 4]; 64];
    let mut px_prev = [0u8, 0u8, 0u8, 255u8];
    let mut run = 0usize;
    let mut cur_in = in_ptr;
    let end_in = unsafe { in_ptr.add(px_count * CH) };

    while cur_in < end_in {
        let px = if CH == 4 {
            unsafe { cur_in.cast::<[u8; 4]>().read() }
        } else {
            unsafe { [*cur_in, *cur_in.add(1), *cur_in.add(2), 255u8] }
        };
        cur_in = unsafe { cur_in.add(CH) };

        if px == px_prev {
            run += 1;
            if run == 62 || cur_in == end_in {
                unsafe {
                    out_ptr.write(QOI_OP_RUN | ((run - 1) as u8));
                    out_ptr = out_ptr.add(1);
                }
                run = 0;
            }
        } else {
            if run > 0 {
                // Strictly RFC-compliant: ALWAYS emit `QOI_OP_RUN` (never consecutive `QOI_OP_INDEX`!)
                unsafe {
                    out_ptr.write(QOI_OP_RUN | ((run - 1) as u8));
                    out_ptr = out_ptr.add(1);
                }
                run = 0;
            }

            let slot = hash_rgba_swar(px);
            // PROVEN `< 64` by `SafetyProofs.color_hash_in_bounds`
            let entry = unsafe { index.get_unchecked_mut(slot) };
            if *entry == px {
                unsafe {
                    out_ptr.write(QOI_OP_INDEX | (slot as u8));
                    out_ptr = out_ptr.add(1);
                }
            } else {
                *entry = px;
                if CH == 3 || px[3] == px_prev[3] {
                    let vr = px[0].wrapping_sub(px_prev[0]);
                    let vg = px[1].wrapping_sub(px_prev[1]);
                    let vb = px[2].wrapping_sub(px_prev[2]);

                    let br = vr.wrapping_add(2);
                    let bg = vg.wrapping_add(2);
                    let bb = vb.wrapping_add(2);

                    if (br | bg | bb) < 4 {
                        unsafe {
                            out_ptr.write(QOI_OP_DIFF | (br << 4) | (bg << 2) | bb);
                            out_ptr = out_ptr.add(1);
                        }
                    } else {
                        let vrg = vr.wrapping_add(8).wrapping_sub(vg);
                        let vbg = vb.wrapping_add(8).wrapping_sub(vg);
                        let vg_b = vg.wrapping_add(32);

                        if (vrg | vbg) < 16 && vg_b < 64 {
                            unsafe {
                                out_ptr.write(QOI_OP_LUMA | vg_b);
                                out_ptr.add(1).write((vrg << 4) | vbg);
                                out_ptr = out_ptr.add(2);
                            }
                        } else {
                            unsafe {
                                out_ptr.write(QOI_OP_RGB);
                                out_ptr.add(1).write(px[0]);
                                out_ptr.add(2).write(px[1]);
                                out_ptr.add(3).write(px[2]);
                                out_ptr = out_ptr.add(4);
                            }
                        }
                    }
                } else {
                    unsafe {
                        out_ptr.write(QOI_OP_RGBA);
                        out_ptr.add(1).cast::<[u8; 4]>().write(px);
                        out_ptr = out_ptr.add(5);
                    }
                }
            }
            px_prev = px;
        }
    }

    // Write 8-byte end marker `[0, 0, 0, 0, 0, 0, 0, 1]`
    unsafe {
        core::ptr::write_bytes(out_ptr, 0, 7);
        out_ptr.add(7).write(1);
        out_ptr.add(8)
    }
}

/// Encodes into caller-supplied slice with zero runtime bounds checks inside the pixel loop.
#[inline]
pub fn encode_into(desc: QoiDesc, pixels: &[u8], out: &mut [u8]) -> Result<usize, EncodeError> {
    let max_out = max_encoded_size(desc)?;
    let px_count = (desc.width as usize) * (desc.height as usize);
    let ch = desc.channels.as_usize();
    if pixels.len() < px_count * ch {
        return Err(EncodeError::PixelBufferMismatch);
    }
    if out.len() < max_out {
        return Err(EncodeError::OutputBufferTooSmall);
    }

    let base_out = out.as_mut_ptr();
    unsafe {
        base_out
            .cast::<[u8; 4]>()
            .write(QOI_MAGIC.to_be_bytes());
        base_out
            .add(4)
            .cast::<[u8; 4]>()
            .write(desc.width.to_be_bytes());
        base_out
            .add(8)
            .cast::<[u8; 4]>()
            .write(desc.height.to_be_bytes());
        base_out.add(12).write(desc.channels as u8);
        base_out.add(13).write(desc.colorspace as u8);

        let end_out = if ch == 4 {
            encode_kernel::<4>(pixels.as_ptr(), px_count, base_out.add(QOI_HEADER_SIZE))
        } else {
            encode_kernel::<3>(pixels.as_ptr(), px_count, base_out.add(QOI_HEADER_SIZE))
        };
        Ok(end_out.offset_from(base_out) as usize)
    }
}

/// Allocating encoder writing directly into uninitialized capacity (no redundant zero-fill!).
#[inline]
pub fn encode(desc: QoiDesc, pixels: &[u8]) -> Result<Vec<u8>, EncodeError> {
    let max_out = max_encoded_size(desc)?;
    let px_count = (desc.width as usize) * (desc.height as usize);
    let ch = desc.channels.as_usize();
    if pixels.len() < px_count * ch {
        return Err(EncodeError::PixelBufferMismatch);
    }

    let mut vec: Vec<u8> = Vec::with_capacity(max_out);
    let base_out: *mut u8 = vec.as_mut_ptr();
    unsafe {
        base_out
            .cast::<[u8; 4]>()
            .write(QOI_MAGIC.to_be_bytes());
        base_out
            .add(4)
            .cast::<[u8; 4]>()
            .write(desc.width.to_be_bytes());
        base_out
            .add(8)
            .cast::<[u8; 4]>()
            .write(desc.height.to_be_bytes());
        base_out.add(12).write(desc.channels as u8);
        base_out.add(13).write(desc.colorspace as u8);

        let end_out = if ch == 4 {
            encode_kernel::<4>(pixels.as_ptr(), px_count, base_out.add(QOI_HEADER_SIZE))
        } else {
            encode_kernel::<3>(pixels.as_ptr(), px_count, base_out.add(QOI_HEADER_SIZE))
        };
        let written = end_out.offset_from(base_out) as usize;
        vec.set_len(written);
    }
    Ok(vec)
}

#[inline]
pub fn decode_header(bytes: &[u8]) -> Result<(QoiDesc, usize), DecodeError> {
    if bytes.len() < QOI_HEADER_SIZE + QOI_PADDING_SIZE {
        return Err(DecodeError::UnexpectedEof);
    }
    let magic = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if magic != QOI_MAGIC {
        return Err(DecodeError::InvalidMagic);
    }
    let width = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let height = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let Some(px_count) = checked_pixel_count(width, height) else {
        return Err(DecodeError::InvalidDimensions);
    };
    let channels = match bytes[12] {
        3 => Channels::Rgb,
        4 => Channels::Rgba,
        _ => return Err(DecodeError::InvalidChannels),
    };
    let colorspace = match bytes[13] {
        0 => Colorspace::Srgb,
        1 => Colorspace::Linear,
        _ => return Err(DecodeError::InvalidColorspace),
    };
    Ok((
        QoiDesc {
            width,
            height,
            channels,
            colorspace,
        },
        px_count,
    ))
}

#[inline(always)]
unsafe fn write_pixel<const CH: usize>(dst: *mut u8, px: [u8; 4]) {
    if CH == 4 {
        unsafe {
            dst.cast::<[u8; 4]>().write(px);
        }
    } else {
        unsafe {
            *dst = px[0];
            *dst.add(1) = px[1];
            *dst.add(2) = px[2];
        }
    }
}

#[inline(never)]
unsafe fn decode_kernel<const CH: usize>(
    bytes: &[u8],
    px_count: usize,
    out_ptr: *mut u8,
) -> Result<(), DecodeError> {
    let chunks_end = bytes.len() - QOI_PADDING_SIZE;
    let in_ptr = bytes.as_ptr();
    let mut p = QOI_HEADER_SIZE;
    let mut index = [[0u8; 4]; 64];
    let mut px = [0u8, 0u8, 0u8, 255u8];
    let mut idx = 0usize;
    let fast_end = chunks_end.saturating_sub(5);

    // Fast lookahead loop: `p <= fast_end` guarantees >= 5 readable chunk bytes!
    while idx < px_count && p <= fast_end {
        let b1 = unsafe { *in_ptr.add(p) };
        p += 1;

        match b1 >> 6 {
            0 => {
                // QOI_OP_INDEX (`00xxxxxx`)
                px = unsafe { *index.get_unchecked(b1 as usize) };
                unsafe {
                    write_pixel::<CH>(out_ptr.add(idx * CH), px);
                }
                idx += 1;
                continue;
            }
            1 => {
                // QOI_OP_DIFF (`01_dr_dg_db`)
                px[0] = px[0].wrapping_add(((b1 >> 4) & 0x03).wrapping_sub(2));
                px[1] = px[1].wrapping_add(((b1 >> 2) & 0x03).wrapping_sub(2));
                px[2] = px[2].wrapping_add((b1 & 0x03).wrapping_sub(2));
            }
            2 => {
                // QOI_OP_LUMA (`10_vg`, `vr_vg | vb_vg`)
                let b2 = unsafe { *in_ptr.add(p) };
                p += 1;
                let vg = (b1 & 0x3F).wrapping_sub(32);
                px[0] = px[0].wrapping_add(vg.wrapping_add(((b2 >> 4) & 0x0F).wrapping_sub(8)));
                px[1] = px[1].wrapping_add(vg);
                px[2] = px[2].wrapping_add(vg.wrapping_add((b2 & 0x0F).wrapping_sub(8)));
            }
            _ => {
                if b1 == QOI_OP_RGB {
                    px[0] = unsafe { *in_ptr.add(p) };
                    px[1] = unsafe { *in_ptr.add(p + 1) };
                    px[2] = unsafe { *in_ptr.add(p + 2) };
                    p += 3;
                } else if b1 == QOI_OP_RGBA {
                    px = unsafe { in_ptr.add(p).cast::<[u8; 4]>().read() };
                    if CH == 3 {
                        px[3] = 255;
                    }
                    p += 4;
                } else {
                    // QOI_OP_RUN (`11xxxxxx`, `b1 <= 0xFD` -> `run in 1..=62`)
                    let run = ((b1 & 0x3F) as usize) + 1;
                    if run > px_count - idx {
                        return Err(DecodeError::RunOverflowsImage);
                    }
                    unsafe {
                        *index.get_unchecked_mut(hash_rgba_swar(px)) = px;
                        let mut dst = out_ptr.add(idx * CH);
                        for _ in 0..run {
                            write_pixel::<CH>(dst, px);
                            dst = dst.add(CH);
                        }
                    }
                    idx += run;
                    continue;
                }
            }
        }

        unsafe {
            *index.get_unchecked_mut(hash_rgba_swar(px)) = px;
            write_pixel::<CH>(out_ptr.add(idx * CH), px);
        }
        idx += 1;
    }

    // Exact guarded tail loop for the final < 5 bytes before the 8-byte end marker
    while idx < px_count {
        if p >= chunks_end {
            return Err(DecodeError::UnexpectedEof);
        }
        let b1 = unsafe { *in_ptr.add(p) };
        p += 1;

        if b1 == QOI_OP_RGB {
            if chunks_end - p < 3 {
                return Err(DecodeError::UnexpectedEof);
            }
            px[0] = unsafe { *in_ptr.add(p) };
            px[1] = unsafe { *in_ptr.add(p + 1) };
            px[2] = unsafe { *in_ptr.add(p + 2) };
            p += 3;
        } else if b1 == QOI_OP_RGBA {
            if chunks_end - p < 4 {
                return Err(DecodeError::UnexpectedEof);
            }
            px = unsafe { in_ptr.add(p).cast::<[u8; 4]>().read() };
            if CH == 3 {
                px[3] = 255;
            }
            p += 4;
        } else {
            match b1 & QOI_MASK_2 {
                QOI_OP_INDEX => {
                    px = unsafe { *index.get_unchecked((b1 & 0x3F) as usize) };
                    unsafe {
                        write_pixel::<CH>(out_ptr.add(idx * CH), px);
                    }
                    idx += 1;
                    continue;
                }
                QOI_OP_DIFF => {
                    px[0] = px[0].wrapping_add(((b1 >> 4) & 0x03).wrapping_sub(2));
                    px[1] = px[1].wrapping_add(((b1 >> 2) & 0x03).wrapping_sub(2));
                    px[2] = px[2].wrapping_add((b1 & 0x03).wrapping_sub(2));
                }
                QOI_OP_LUMA => {
                    if p >= chunks_end {
                        return Err(DecodeError::UnexpectedEof);
                    }
                    let b2 = unsafe { *in_ptr.add(p) };
                    p += 1;
                    let vg = (b1 & 0x3F).wrapping_sub(32);
                    px[0] =
                        px[0].wrapping_add(vg.wrapping_add(((b2 >> 4) & 0x0F).wrapping_sub(8)));
                    px[1] = px[1].wrapping_add(vg);
                    px[2] = px[2].wrapping_add(vg.wrapping_add((b2 & 0x0F).wrapping_sub(8)));
                }
                _ => {
                    let run = ((b1 & 0x3F) as usize) + 1;
                    if run > px_count - idx {
                        return Err(DecodeError::RunOverflowsImage);
                    }
                    unsafe {
                        *index.get_unchecked_mut(hash_rgba_swar(px)) = px;
                        let mut dst = out_ptr.add(idx * CH);
                        for _ in 0..run {
                            write_pixel::<CH>(dst, px);
                            dst = dst.add(CH);
                        }
                    }
                    idx += run;
                    continue;
                }
            }
        }

        unsafe {
            *index.get_unchecked_mut(hash_rgba_swar(px)) = px;
            write_pixel::<CH>(out_ptr.add(idx * CH), px);
        }
        idx += 1;
    }

    // Strict 8-byte trailer check `[0, 0, 0, 0, 0, 0, 0, 1]`
    if p != chunks_end {
        return Err(DecodeError::InvalidEndMarker);
    }
    let trailer = unsafe { in_ptr.add(p).cast::<[u8; 8]>().read() };
    if trailer != [0, 0, 0, 0, 0, 0, 0, 1] {
        return Err(DecodeError::InvalidEndMarker);
    }

    Ok(())
}

#[inline]
pub fn decode_into(bytes: &[u8], out_pixels: &mut [u8]) -> Result<(QoiDesc, usize), DecodeError> {
    let (desc, px_count) = decode_header(bytes)?;
    let ch = desc.channels.as_usize();
    let total_bytes = px_count * ch;
    if out_pixels.len() < total_bytes {
        return Err(DecodeError::OutputBufferTooSmall);
    }
    unsafe {
        if ch == 4 {
            decode_kernel::<4>(bytes, px_count, out_pixels.as_mut_ptr())?;
        } else {
            decode_kernel::<3>(bytes, px_count, out_pixels.as_mut_ptr())?;
        }
    }
    Ok((desc, total_bytes))
}

#[inline]
pub fn decode(bytes: &[u8]) -> Result<(QoiDesc, Vec<u8>), DecodeError> {
    let (desc, px_count) = decode_header(bytes)?;
    let ch = desc.channels.as_usize();
    let total_bytes = px_count * ch;
    let mut vec: Vec<u8> = Vec::with_capacity(total_bytes);
    unsafe {
        if ch == 4 {
            decode_kernel::<4>(bytes, px_count, vec.as_mut_ptr())?;
        } else {
            decode_kernel::<3>(bytes, px_count, vec.as_mut_ptr())?;
        }
        vec.set_len(total_bytes);
    }
    Ok((desc, vec))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_6_qoi_opcodes() {
        let desc = QoiDesc {
            width: 4,
            height: 2,
            channels: Channels::Rgba,
            colorspace: Colorspace::Srgb,
        };
        let pixels: Vec<u8> = vec![
            0, 0, 0, 255,       // RUN
            0, 0, 0, 255,       // RUN(2)
            1, 255, 1, 255,     // DIFF (with 0 -> 255 wrap-around)
            20, 20, 22, 255,    // LUMA
            200, 100, 50, 255,  // RGB
            10, 20, 30, 128,    // RGBA
            200, 100, 50, 255,  // INDEX
            200, 100, 50, 255,  // trailing RUN(1)
        ];

        let encoded = encode(desc, &pixels).unwrap();
        let (decoded_desc, decoded_pixels) = decode(&encoded).unwrap();
        assert_eq!(decoded_desc, desc);
        assert_eq!(decoded_pixels, pixels);
    }

    #[test]
    fn rfc_compliant_no_consecutive_index_chunks() {
        let desc = QoiDesc {
            width: 3,
            height: 1,
            channels: Channels::Rgba,
            colorspace: Colorspace::Srgb,
        };
        let pixels: [u8; 12] = [
            0, 0, 0, 0,       // QOI_OP_INDEX(0) -> 0x00
            0, 0, 0, 0,       // Must emit QOI_OP_RUN(1) -> 0xC0 (never a second 0x00!)
            10, 20, 30, 255,  // QOI_OP_RGBA
        ];
        let encoded = encode(desc, &pixels).unwrap();
        assert_eq!(&encoded[14..16], &[0x00, 0xC0]);
        let (_, back) = decode(&encoded).unwrap();
        assert_eq!(back, pixels);
    }

    #[test]
    fn rejects_64bit_dimension_multiplication_overflow() {
        let mut craft = Vec::new();
        craft.extend_from_slice(b"qoif");
        craft.extend_from_slice(&0x8000_0000u32.to_be_bytes());
        craft.extend_from_slice(&0x8000_0000u32.to_be_bytes());
        craft.extend_from_slice(&[4, 0]);
        craft.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);

        assert_eq!(decode(&craft), Err(DecodeError::InvalidDimensions));
    }

    #[test]
    fn rejects_corrupted_end_marker_and_rle_overshoot() {
        let desc = QoiDesc {
            width: 1,
            height: 1,
            channels: Channels::Rgba,
            colorspace: Colorspace::Srgb,
        };
        let mut encoded = encode(desc, &[0, 0, 0, 255]).unwrap();
        *encoded.last_mut().unwrap() = 0;
        assert_eq!(decode(&encoded), Err(DecodeError::InvalidEndMarker));

        let mut overshoot = Vec::new();
        overshoot.extend_from_slice(b"qoif");
        overshoot.extend_from_slice(&1u32.to_be_bytes());
        overshoot.extend_from_slice(&1u32.to_be_bytes());
        overshoot.extend_from_slice(&[4, 0]);
        overshoot.push(0xFD); // QOI_OP_RUN(62) on 1x1 image
        overshoot.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(decode(&overshoot), Err(DecodeError::RunOverflowsImage));
    }
}
