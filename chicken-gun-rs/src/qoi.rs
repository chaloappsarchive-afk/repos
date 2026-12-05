// QOI decoder (RGBA8 output). Format: "qoif" + w:u16be + h:u16be + channels:u8 + colorspace:u8.

pub fn decode(data: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    if data.len() < 14 || &data[0..4] != b"qoif" {
        return Err("not qoi".into());
    }
    // extractor writes w/h as u32 BE (occupies same 14-byte header as standard QOI)
    let w = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    let h = u32::from_be_bytes([data[8], data[9], data[10], data[11]]);
    let channels = data[12];
    let _colorspace = data[13];
    let n = (w as usize) * (h as usize);
    if w == 0 || h == 0 || n == 0 {
        return Err("bad size".into());
    }
    let mut out = vec![0u8; n * 4];

    let mut px = [0u8; 4];
    let mut index = [[0u8; 4]; 64];
    let mut run: usize = 0;
    let mut di = 0usize; // output pixel index

    let mut i = 14usize;
    // extractor may omit the standard 8-byte end marker
    let has_marker = data.len() >= 8 && &data[data.len() - 8..] == [0u8, 0, 0, 0, 0, 0, 0, 1];
    let end = if has_marker {
        data.len() - 8
    } else {
        data.len()
    };

    let hash = |p: &[u8; 4]| -> usize {
        (((p[0] as usize) * 3 + (p[1] as usize) * 5 + (p[2] as usize) * 7 + (p[3] as usize) * 11)
            % 64) as usize
    };

    while di < n {
        if run > 0 {
            run -= 1;
        } else if i < end {
            let b1 = data[i];
            i += 1;
            if b1 == 0xFE {
                // QOI_OP_RGB
                if i + 3 > data.len() {
                    return Err("truncated rgb".into());
                }
                px[0] = data[i];
                px[1] = data[i + 1];
                px[2] = data[i + 2];
                i += 3;
            } else if b1 == 0xFF {
                // QOI_OP_RGBA
                if i + 4 > data.len() {
                    return Err("truncated rgba".into());
                }
                px[0] = data[i];
                px[1] = data[i + 1];
                px[2] = data[i + 2];
                px[3] = data[i + 3];
                i += 4;
            } else if (b1 & 0xC0) == 0x00 {
                // QOI_OP_INDEX
                let idx = (b1 & 0x3F) as usize;
                px = index[idx];
            } else if (b1 & 0xC0) == 0x40 {
                // QOI_OP_DIFF
                px[0] = px[0].wrapping_add(((b1 >> 4) & 0x03).wrapping_sub(2));
                px[1] = px[1].wrapping_add(((b1 >> 2) & 0x03).wrapping_sub(2));
                px[2] = px[2].wrapping_add((b1 & 0x03).wrapping_sub(2));
            } else if (b1 & 0xC0) == 0x80 {
                // QOI_OP_LUMA
                if i >= data.len() {
                    return Err("truncated luma".into());
                }
                let b2 = data[i];
                i += 1;
                let vg = (b1 & 0x3F).wrapping_sub(32) as i32;
                let dr = vg + ((b2 >> 4) & 0x0F).wrapping_sub(8) as i32;
                let db = vg + (b2 & 0x0F).wrapping_sub(8) as i32;
                px[0] = (px[0] as i32).wrapping_add(dr) as u8;
                px[1] = (px[1] as i32).wrapping_add(vg) as u8;
                px[2] = (px[2] as i32).wrapping_add(db) as u8;
            } else {
                // QOI_OP_RUN
                run = (b1 & 0x3F) as usize;
            }
            if run == 0 {
                index[hash(&px)] = px;
            }
        } else {
            return Err("ran past end marker".into());
        }
        let o = di * 4;
        out[o] = px[0];
        out[o + 1] = px[1];
        out[o + 2] = px[2];
        out[o + 3] = if channels == 4 { px[3] } else { 255 };
        di += 1;
    }
    Ok((w, h, out))
}
