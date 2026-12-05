// CGM1 mesh format (our extractor's output):
//   "CGM1" + u32 vert_count + u32 range_count
//   then vert_count * 36 bytes: 8 x f32 (pos3, normal3, uv2) + 4 x u8 RGBA
//   then range_count * 8 bytes: (u32 first, u32 count) into index array
//   then u32 LE indices
#[derive(Debug, Clone, Default)]
pub struct Cgm {
    pub verts: Vec<[f32; 8]>, // pos3, nrm3, uv2
    pub rgba: Vec<[u8; 4]>,
    pub indices: Vec<u32>,
    pub ranges: Vec<(u32, u32)>,
}

impl Cgm {
    pub fn decode(data: &[u8]) -> Result<Cgm, String> {
        if data.len() < 12 || &data[0..4] != b"CGM1" {
            return Err("not CGM1".into());
        }
        let vc = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
        let rc = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
        let vsize = vc.checked_mul(36).ok_or("vc overflow")?;
        let rsize = rc.checked_mul(8).ok_or("rc overflow")?;
        let roff = 12 + vsize;
        let ioff = roff + rsize;
        if ioff > data.len() {
            return Err(format!("truncated: need {} have {}", ioff, data.len()));
        }
        let mut verts = Vec::with_capacity(vc);
        let mut rgba = Vec::with_capacity(vc);
        for i in 0..vc {
            let o = 12 + i * 36;
            let mut v = [0f32; 8];
            for j in 0..8 {
                let b: [u8; 4] = data[o + j * 4..o + j * 4 + 4].try_into().unwrap();
                v[j] = f32::from_le_bytes(b);
            }
            verts.push(v);
            rgba.push([data[o + 32], data[o + 33], data[o + 34], data[o + 35]]);
        }
        let mut ranges = Vec::with_capacity(rc);
        for i in 0..rc {
            let o = roff + i * 8;
            let f = u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
            let c = u32::from_le_bytes(data[o + 4..o + 8].try_into().unwrap());
            ranges.push((f, c));
        }
        let idx_len = (data.len() - ioff) / 4;
        let mut indices = Vec::with_capacity(idx_len);
        for i in 0..idx_len {
            let o = ioff + i * 4;
            indices.push(u32::from_le_bytes(
                data[o..o + 4].try_into().unwrap(),
            ));
        }
        // sanity
        if let Some(&(f, c)) = ranges.first() {
            if f as usize + c as usize > indices.len() {
                return Err(format!(
                    "range {}+{} > indices {}",
                    f,
                    c,
                    indices.len()
                ));
            }
        }
        if let Some(&mi) = indices.iter().max() {
            if mi as usize >= vc {
                return Err(format!("index {} >= verts {}", mi, vc));
            }
        }
        Ok(Cgm {
            verts,
            rgba,
            indices,
            ranges,
        })
    }
}
