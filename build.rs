//! Windows PE resource embedding for `sakubar.exe`.
//!
//! Generates a self-contained COFF `.rsrc` object strictly inside `OUT_DIR` in pure Rust
//! (zero external `windres`/`gcc`/`rc.exe` toolchain dependencies), embedding:
//! - Multi-size SakuBar Neo-Bento Squircle icon (`16x16`, `32x32`, `48x48` DIB + `256x256` PNG-in-ICO)
//! - `VS_VERSION_INFO` populated from `CARGO_PKG_VERSION`
//! - `RT_MANIFEST` (`asInvoker` execution level + Per-Monitor V2 DPI awareness)

use std::env;
use std::fs;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// SakuBar Neo-Bento Squircle procedural icon renderer
// ---------------------------------------------------------------------------

#[inline]
fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let dx = px.abs() - bx + r;
    let dy = py.abs() - by + r;
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - r
}

#[inline]
fn blend_over(dst: &mut [f32; 4], r: f32, g: f32, b: f32, a: f32) {
    let a = a.clamp(0.0, 1.0);
    if a <= 0.0001 {
        return;
    }
    let inv = 1.0 - a;
    dst[0] = r * a + dst[0] * inv;
    dst[1] = g * a + dst[1] * inv;
    dst[2] = b * a + dst[2] * inv;
    dst[3] = a + dst[3] * inv;
}

/// Evaluates one normalized sample `(nx, ny)` in `[-1.0, 1.0]` for the SakuBar Neo-Bento Squircle logo.
#[inline]
fn sample_kibo_pixel(nx: f32, ny: f32, aa: f32) -> [f32; 4] {
    // 1. Outer obsidian squircle (#0A0E17 .. #151C2E)
    let d_outer = sd_rounded_box(nx, ny, 0.92, 0.92, 0.44);
    let outer_cov = ((0.0 - d_outer) / aa + 0.5).clamp(0.0, 1.0);
    if outer_cov <= 0.001 {
        return [0.0, 0.0, 0.0, 0.0];
    }

    let bg_t = ((ny + 0.92) / 1.84).clamp(0.0, 1.0);
    let mut col = [
        21.0 * (1.0 - bg_t) + 9.0 * bg_t,
        28.0 * (1.0 - bg_t) + 13.0 * bg_t,
        46.0 * (1.0 - bg_t) + 22.0 * bg_t,
        1.0,
    ];

    // Subtle aurora ambient glow behind the left hero pocket tile
    let gx = nx + 0.30;
    let gy = ny + 0.05;
    let glow = (1.0 - (gx * gx + gy * gy).sqrt() / 1.05).clamp(0.0, 1.0);
    blend_over(&mut col, 64.0, 198.0, 255.0, glow * glow * 0.22);

    // Top-lit cool-slate metallic outer rim
    let rim_in = ((d_outer + 0.075) / aa + 0.5).clamp(0.0, 1.0);
    let rim_lit = (1.0 - ((ny + 0.92) * 0.5).clamp(0.0, 1.0)) * 0.65 + 0.35;
    blend_over(&mut col, 138.0, 178.0, 232.0, rim_in * (0.20 + 0.34 * rim_lit));

    // 2. Left Tall Hero Bento Tile ("Saku" Pocket — Aurora Cyan -> Electric Indigo)
    let d_hero = sd_rounded_box(nx + 0.31, ny, 0.29, 0.59, 0.17);
    let hero_cov = ((0.0 - d_hero) / aa + 0.5).clamp(0.0, 1.0);
    if hero_cov > 0.001 {
        let ht = (((nx + 0.60) * 0.45 + (ny + 0.59) * 0.65) / 1.15).clamp(0.0, 1.0);
        let hr = 56.0 * (1.0 - ht) + 99.0 * ht;
        let hg = 232.0 * (1.0 - ht) + 102.0 * ht;
        let hb = 255.0 * (1.0 - ht) + 241.0 * ht;
        blend_over(&mut col, hr, hg, hb, hero_cov);

        // Soft top-edge glass sheen inside hero tile
        let sheen_t = (1.0 - ((ny + 0.59) / 0.42).clamp(0.0, 1.0)).powi(2);
        blend_over(&mut col, 255.0, 255.0, 255.0, sheen_t * 0.28 * hero_cov);

        // Crisp 4-point white pocket spark centered in hero tile
        let sx = (nx + 0.31).abs();
        let sy = (ny + 0.02).abs();
        let d_spark = (sx.powf(0.62) + sy.powf(0.62)).powf(1.0 / 0.62) - 0.16;
        let spark_cov = ((0.0 - d_spark) / (aa * 1.15) + 0.5).clamp(0.0, 1.0) * hero_cov;
        blend_over(&mut col, 248.0, 253.0, 255.0, spark_cov * 0.96);
    }

    // 3. Top-Right Matte Bento Tile (Activity / Media slab)
    let d_tr = sd_rounded_box(nx - 0.34, ny + 0.31, 0.27, 0.28, 0.14);
    let tr_cov = ((0.0 - d_tr) / aa + 0.5).clamp(0.0, 1.0);
    if tr_cov > 0.001 {
        let tt = ((ny + 0.59) / 0.56).clamp(0.0, 1.0);
        blend_over(
            &mut col,
            34.0 * (1.0 - tt) + 23.0 * tt,
            45.0 * (1.0 - tt) + 32.0 * tt,
            68.0 * (1.0 - tt) + 50.0 * tt,
            tr_cov,
        );
        let tr_rim = ((d_tr + 0.045) / aa + 0.5).clamp(0.0, 1.0) * tr_cov;
        blend_over(&mut col, 152.0, 184.0, 228.0, tr_rim * 0.34);

        // Crisp glowing cyan bar pill inside top-right tile
        let d_bar = sd_rounded_box(nx - 0.34, ny + 0.31, 0.15, 0.052, 0.045);
        let bar_cov = ((0.0 - d_bar) / aa + 0.5).clamp(0.0, 1.0) * tr_cov;
        blend_over(&mut col, 96.0, 224.0, 255.0, bar_cov * 0.92);
    }

    // 4. Bottom-Right Matte Bento Tile (Status / Companion slab)
    let d_br = sd_rounded_box(nx - 0.34, ny - 0.31, 0.27, 0.28, 0.14);
    let br_cov = ((0.0 - d_br) / aa + 0.5).clamp(0.0, 1.0);
    if br_cov > 0.001 {
        let bt = ((ny - 0.03) / 0.56).clamp(0.0, 1.0);
        blend_over(
            &mut col,
            30.0 * (1.0 - bt) + 20.0 * bt,
            40.0 * (1.0 - bt) + 28.0 * bt,
            62.0 * (1.0 - bt) + 44.0 * bt,
            br_cov,
        );
        let br_rim = ((d_br + 0.045) / aa + 0.5).clamp(0.0, 1.0) * br_cov;
        blend_over(&mut col, 148.0, 178.0, 222.0, br_rim * 0.30);

        // Twin glowing micro-status dots (emerald + warm amber)
        let d_dot1 = ((nx - 0.255).powi(2) + (ny - 0.31).powi(2)).sqrt() - 0.068;
        let dot1_cov = ((0.0 - d_dot1) / aa + 0.5).clamp(0.0, 1.0) * br_cov;
        blend_over(&mut col, 52.0, 211.0, 153.0, dot1_cov * 0.96);

        let d_dot2 = ((nx - 0.425).powi(2) + (ny - 0.31).powi(2)).sqrt() - 0.068;
        let dot2_cov = ((0.0 - d_dot2) / aa + 0.5).clamp(0.0, 1.0) * br_cov;
        blend_over(&mut col, 251.0, 191.0, 36.0, dot2_cov * 0.96);
    }

    [col[0], col[1], col[2], outer_cov]
}

/// Renders a top-down unpremultiplied RGBA buffer (`size * size * 4`).
/// Uses 2x2 supersampling for small icon sizes (`<= 48px`) for razor-sharp small icons.
fn render_kibo_rgba(size: usize) -> Vec<u8> {
    let s = size as f32;
    let supersample = size <= 48;
    let aa = if supersample { 1.1 / s } else { 1.8 / s };
    let mut rgba = vec![0u8; size * size * 4];

    for y in 0..size {
        for x in 0..size {
            let (r, g, b, a) = if supersample {
                let mut pr = 0.0f32;
                let mut pg = 0.0f32;
                let mut pb = 0.0f32;
                let mut pa = 0.0f32;
                for &oy in &[0.25f32, 0.75f32] {
                    for &ox in &[0.25f32, 0.75f32] {
                        let nx = ((x as f32 + ox) / s) * 2.0 - 1.0;
                        let ny = ((y as f32 + oy) / s) * 2.0 - 1.0;
                        let c = sample_kibo_pixel(nx, ny, aa);
                        pr += c[0] * c[3];
                        pg += c[1] * c[3];
                        pb += c[2] * c[3];
                        pa += c[3];
                    }
                }
                if pa > 0.0001 {
                    (pr / pa, pg / pa, pb / pa, pa * 0.25)
                } else {
                    (0.0, 0.0, 0.0, 0.0)
                }
            } else {
                let nx = ((x as f32 + 0.5) / s) * 2.0 - 1.0;
                let ny = ((y as f32 + 0.5) / s) * 2.0 - 1.0;
                let c = sample_kibo_pixel(nx, ny, aa);
                (c[0], c[1], c[2], c[3])
            };

            let idx = (y * size + x) * 4;
            rgba[idx] = r.round().clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = b.round().clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    rgba
}

/// Converts top-down RGBA pixels into a Win32 icon DIB (`BITMAPINFOHEADER` + bottom-up BGRA + 1bpp AND mask).
fn rgba_to_icon_dib(size: usize, rgba: &[u8]) -> Vec<u8> {
    let mut bgra = vec![0u8; size * size * 4];
    let and_stride = ((size + 31) / 32) * 4;
    let mut and_mask = vec![0u8; size * and_stride];

    for y in 0..size {
        let dst_y = size - 1 - y;
        for x in 0..size {
            let src = (y * size + x) * 4;
            let dst = (dst_y * size + x) * 4;
            let a = rgba[src + 3];
            bgra[dst] = rgba[src + 2];
            bgra[dst + 1] = rgba[src + 1];
            bgra[dst + 2] = rgba[src];
            bgra[dst + 3] = a;
            if a == 0 {
                and_mask[dst_y * and_stride + (x >> 3)] |= 0x80 >> (x & 7);
            }
        }
    }

    let mut dib = Vec::with_capacity(40 + bgra.len() + and_mask.len());
    dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
    dib.extend_from_slice(&(size as i32).to_le_bytes()); // biWidth
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // biHeight * 2 (XOR + AND)
    dib.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    dib.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&((bgra.len() + and_mask.len()) as u32).to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&bgra);
    dib.extend_from_slice(&and_mask);
    dib
}

// ---------------------------------------------------------------------------
// Minimal pure-Rust PNG encoder (Sub filter + RFC 1951 fixed-Huffman DEFLATE)
// ---------------------------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + b as u32) % MOD;
        s2 = (s2 + s1) % MOD;
    }
    (s2 << 16) | s1
}

struct BitWriter {
    out: Vec<u8>,
    buf: u32,
    nbits: u32,
}

impl BitWriter {
    fn new(cap: usize) -> Self {
        Self {
            out: Vec::with_capacity(cap),
            buf: 0,
            nbits: 0,
        }
    }

    #[inline]
    fn write_bits_lsb(&mut self, val: u32, count: u32) {
        self.buf |= val << self.nbits;
        self.nbits += count;
        while self.nbits >= 8 {
            self.out.push((self.buf & 0xFF) as u8);
            self.buf >>= 8;
            self.nbits -= 8;
        }
    }

    #[inline]
    fn write_bits_msb(&mut self, val: u32, count: u32) {
        let mut rev = 0u32;
        for i in 0..count {
            if (val & (1 << (count - 1 - i))) != 0 {
                rev |= 1 << i;
            }
        }
        self.write_bits_lsb(rev, count);
    }

    #[inline]
    fn write_fixed_lit(&mut self, sym: u32) {
        if sym <= 143 {
            self.write_bits_msb(0x30 + sym, 8);
        } else if sym <= 255 {
            self.write_bits_msb(0x190 + (sym - 144), 9);
        } else if sym <= 279 {
            self.write_bits_msb(sym - 256, 7);
        } else {
            self.write_bits_msb(0xC0 + (sym - 280), 8);
        }
    }

    fn write_fixed_match(&mut self, length: usize, distance: usize) {
        // RFC 1951 length code table
        const LEN_BASE: [usize; 29] = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
            115, 131, 163, 195, 227, 258,
        ];
        const LEN_EXTRA: [u32; 29] = [
            0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
        ];
        let mut li = 28usize;
        for i in 0..28 {
            if length < LEN_BASE[i + 1] {
                li = i;
                break;
            }
        }
        self.write_fixed_lit(257 + li as u32);
        if LEN_EXTRA[li] > 0 {
            self.write_bits_lsb((length - LEN_BASE[li]) as u32, LEN_EXTRA[li]);
        }

        // RFC 1951 distance code table (we emit distances in 1..=2048)
        const DIST_BASE: [usize; 30] = [
            1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
            1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
        ];
        const DIST_EXTRA: [u32; 30] = [
            0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12,
            12, 13, 13,
        ];
        let mut di = 29usize;
        for i in 0..29 {
            if distance < DIST_BASE[i + 1] {
                di = i;
                break;
            }
        }
        self.write_bits_msb(di as u32, 5);
        if DIST_EXTRA[di] > 0 {
            self.write_bits_lsb((distance - DIST_BASE[di]) as u32, DIST_EXTRA[di]);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            self.out.push((self.buf & 0xFF) as u8);
        }
        self.out
    }
}

fn zlib_compress_fixed(raw: &[u8], row_stride: usize) -> Vec<u8> {
    let mut bw = BitWriter::new(raw.len() / 4 + 64);
    // Zlib header: CMF=0x78 (deflate, 32K window), FLG=0x01 (no dict, FCHECK valid)
    bw.out.push(0x78);
    bw.out.push(0x01);

    // Single final fixed-Huffman DEFLATE block: BFINAL=1, BTYPE=01 (LSB first)
    bw.write_bits_lsb(1, 1);
    bw.write_bits_lsb(1, 2);

    // Candidate backward distances optimized for RGBA Sub-filtered scanlines:
    // dist=1 (runs of identical bytes / zeros), dist=4 (identical RGBA delta), dist=row_stride (identical vertical line)
    let cand_dists = [1usize, 4, 8, row_stride];
    let n = raw.len();
    let mut i = 0usize;
    while i < n {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        let max_len = (n - i).min(258);
        if max_len >= 3 {
            for &d in &cand_dists {
                if d == 0 || d > i || d > 32768 {
                    continue;
                }
                let mut l = 0usize;
                while l < max_len && raw[i - d + l] == raw[i + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = d;
                    if l == 258 {
                        break;
                    }
                }
            }
        }

        if best_len >= 4 {
            bw.write_fixed_match(best_len, best_dist);
            i += best_len;
        } else {
            bw.write_fixed_lit(raw[i] as u32);
            i += 1;
        }
    }

    bw.write_fixed_lit(256); // End-of-block
    let mut out = bw.finish();
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

fn append_png_chunk(png: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let crc_start = png.len();
    png.extend_from_slice(chunk_type);
    png.extend_from_slice(data);
    let crc = crc32(&png[crc_start..]);
    png.extend_from_slice(&crc.to_be_bytes());
}

/// Encodes a top-down 32-bit RGBA image as a lossless PNG.
fn rgba_to_png(width: usize, height: usize, rgba: &[u8]) -> Vec<u8> {
    let stride = width * 4;
    let mut filtered = Vec::with_capacity(height * (1 + stride));
    for y in 0..height {
        // Filter type 1 (Sub): makes smooth horizontal gradients and transparent areas highly compressible
        filtered.push(1u8);
        let row = &rgba[y * stride..(y + 1) * stride];
        for x in 0..stride {
            let left = if x >= 4 { row[x - 4] } else { 0 };
            filtered.push(row[x].wrapping_sub(left));
        }
    }

    let idat = zlib_compress_fixed(&filtered, 1 + stride);

    let mut png = Vec::with_capacity(64 + idat.len());
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&(width as u32).to_be_bytes());
    ihdr[4..8].copy_from_slice(&(height as u32).to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    ihdr[10] = 0; // deflate
    ihdr[11] = 0; // adaptive filtering
    ihdr[12] = 0; // non-interlaced
    append_png_chunk(&mut png, b"IHDR", &ihdr);
    append_png_chunk(&mut png, b"IDAT", &idat);
    append_png_chunk(&mut png, b"IEND", &[]);
    png
}

struct IconImage {
    size: usize,
    data: Vec<u8>,
}

fn generate_kibo_icon_images() -> Vec<IconImage> {
    // 16, 32, 48 as 32-bit BGRA DIB (universal compatibility across all Win32 icon APIs),
    // 256 as PNG-in-ICO (Windows Vista–11 high-DPI / Start Menu standard).
    let mut images = Vec::with_capacity(4);
    for &sz in &[16usize, 32, 48] {
        let rgba = render_kibo_rgba(sz);
        images.push(IconImage {
            size: sz,
            data: rgba_to_icon_dib(sz, &rgba),
        });
    }
    let rgba_256 = render_kibo_rgba(256);
    images.push(IconImage {
        size: 256,
        data: rgba_to_png(256, 256, &rgba_256),
    });
    images
}

fn build_ico_file(images: &[IconImage]) -> Vec<u8> {
    let header_len = 6 + images.len() * 16;
    let total_len = header_len + images.iter().map(|i| i.data.len()).sum::<usize>();
    let mut ico = Vec::with_capacity(total_len);

    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    ico.extend_from_slice(&(images.len() as u16).to_le_bytes());

    let mut offset = header_len as u32;
    for img in images {
        let dim = if img.size >= 256 { 0 } else { img.size as u8 };
        let len = img.data.len() as u32;
        ico.push(dim);
        ico.push(dim);
        ico.push(0); // color count
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
        ico.extend_from_slice(&len.to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += len;
    }

    for img in images {
        ico.extend_from_slice(&img.data);
    }
    ico
}

fn build_rt_group_icon(images: &[IconImage]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(6 + images.len() * 14);
    // GRPICONDIR
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&(images.len() as u16).to_le_bytes());

    // GRPICONDIRENTRY (14 bytes each, referencing RT_ICON IDs 1..=N)
    for (idx, img) in images.iter().enumerate() {
        let dim = if img.size >= 256 { 0 } else { img.size as u8 };
        buf.push(dim);
        buf.push(dim);
        buf.push(0);
        buf.push(0);
        buf.extend_from_slice(&1u16.to_le_bytes()); // planes
        buf.extend_from_slice(&32u16.to_le_bytes()); // bpp
        buf.extend_from_slice(&(img.data.len() as u32).to_le_bytes());
        buf.extend_from_slice(&((idx + 1) as u16).to_le_bytes()); // nId
    }
    buf
}

// ---------------------------------------------------------------------------
// Win32 VS_VERSION_INFO resource builder (RT_VERSION = 16)
// ---------------------------------------------------------------------------

fn pad4(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn push_utf16_nul(buf: &mut Vec<u8>, s: &str) {
    for unit in s.encode_utf16() {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    buf.extend_from_slice(&0u16.to_le_bytes());
}

fn build_version_node(
    key: &str,
    w_type: u16,
    w_value_length: u16,
    value_bytes: &[u8],
    children: &[Vec<u8>],
) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&0u16.to_le_bytes()); // wLength placeholder
    buf.extend_from_slice(&w_value_length.to_le_bytes());
    buf.extend_from_slice(&w_type.to_le_bytes());
    push_utf16_nul(&mut buf, key);
    if !value_bytes.is_empty() {
        pad4(&mut buf);
        buf.extend_from_slice(value_bytes);
    }
    for child in children {
        pad4(&mut buf);
        buf.extend_from_slice(child);
    }
    let total_len = buf.len() as u16;
    buf[0..2].copy_from_slice(&total_len.to_le_bytes());
    buf
}

fn parse_version_quad(version_str: &str) -> (u16, u16, u16, u16) {
    let core = version_str.split('-').next().unwrap_or(version_str);
    let mut parts = core.split('.').map(|p| p.parse::<u16>().unwrap_or(0));
    let major = parts.next().unwrap_or(1);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    let build = parts.next().unwrap_or(0);
    (major, minor, patch, build)
}

fn build_rt_version(version_str: &str) -> Vec<u8> {
    let (maj, min, pat, bld) = parse_version_quad(version_str);
    let ver_ms = ((maj as u32) << 16) | (min as u32);
    let ver_ls = ((pat as u32) << 16) | (bld as u32);
    let file_ver_display = format!("{}.{}.{}.{}", maj, min, pat, bld);

    let mut fixed = Vec::with_capacity(52);
    fixed.extend_from_slice(&0xFEEF_04BDu32.to_le_bytes()); // dwSignature
    fixed.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // dwStrucVersion
    fixed.extend_from_slice(&ver_ms.to_le_bytes()); // dwFileVersionMS
    fixed.extend_from_slice(&ver_ls.to_le_bytes()); // dwFileVersionLS
    fixed.extend_from_slice(&ver_ms.to_le_bytes()); // dwProductVersionMS
    fixed.extend_from_slice(&ver_ls.to_le_bytes()); // dwProductVersionLS
    fixed.extend_from_slice(&0x0000_003Fu32.to_le_bytes()); // dwFileFlagsMask
    fixed.extend_from_slice(&0x0000_0000u32.to_le_bytes()); // dwFileFlags
    fixed.extend_from_slice(&0x0004_0004u32.to_le_bytes()); // dwFileOS (VOS_NT_WINDOWS32)
    fixed.extend_from_slice(&0x0000_0001u32.to_le_bytes()); // dwFileType (VFT_APP)
    fixed.extend_from_slice(&0x0000_0000u32.to_le_bytes()); // dwFileSubtype
    fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateMS
    fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateLS

    let string_entries: [(&str, &str); 8] = [
        ("CompanyName", "SakuBar Contributors"),
        (
            "FileDescription",
            "SakuBar \u{2014} Neo-Bento Desktop Companion",
        ),
        ("FileVersion", &file_ver_display),
        ("InternalName", "sakubar"),
        (
            "LegalCopyright",
            "Copyright (c) 2026 SakuBar Contributors",
        ),
        ("OriginalFilename", "sakubar.exe"),
        ("ProductName", "SakuBar"),
        ("ProductVersion", version_str),
    ];

    let mut string_nodes = Vec::with_capacity(string_entries.len());
    for (k, v) in string_entries {
        let mut val_utf16 = Vec::new();
        push_utf16_nul(&mut val_utf16, v);
        // For String blocks, wValueLength is in UTF-16 code units (including NUL).
        let word_len = (val_utf16.len() / 2) as u16;
        string_nodes.push(build_version_node(k, 1, word_len, &val_utf16, &[]));
    }

    let string_table = build_version_node("040904b0", 1, 0, &[], &string_nodes);
    let string_file_info = build_version_node("StringFileInfo", 1, 0, &[], &[string_table]);

    let mut trans_val = Vec::with_capacity(4);
    trans_val.extend_from_slice(&0x0409u16.to_le_bytes()); // US English
    trans_val.extend_from_slice(&0x04B0u16.to_le_bytes()); // Unicode (1200)
    let var_node = build_version_node("Translation", 0, 4, &trans_val, &[]);
    let var_file_info = build_version_node("VarFileInfo", 1, 0, &[], &[var_node]);

    build_version_node(
        "VS_VERSION_INFO",
        0,
        fixed.len() as u16,
        &fixed,
        &[string_file_info, var_file_info],
    )
}

// ---------------------------------------------------------------------------
// Win32 Application Manifest (RT_MANIFEST = 24, ID = 1)
// ---------------------------------------------------------------------------

fn build_rt_manifest(version_str: &str) -> Vec<u8> {
    let (maj, min, pat, bld) = parse_version_quad(version_str);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="{maj}.{min}.{pat}.{bld}" processorArchitecture="*" name="SakuBar.SakuBar" type="win32"/>
  <description>SakuBar — Neo-Bento Desktop Companion</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
      <supportedOS Id="{{1f676c76-80e1-4239-95bb-83d0f6d0da78}}"/>
      <supportedOS Id="{{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}}"/>
      <supportedOS Id="{{35138b9a-5d96-4fbd-8e2d-a2440225f93a}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#
    )
    .into_bytes()
}

// ---------------------------------------------------------------------------
// Pure-Rust COFF `.rsrc` object emitter (works on GNU ld & MSVC link.exe)
// ---------------------------------------------------------------------------

struct ResourceItem {
    res_type: u32,
    res_id: u32,
    lang_id: u32,
    data: Vec<u8>,
}

fn push_resource_dir_header(buf: &mut Vec<u8>, id_entries: u16) {
    buf.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    buf.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    buf.extend_from_slice(&0u16.to_le_bytes()); // MajorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // MinorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // NumberOfNamedEntries
    buf.extend_from_slice(&id_entries.to_le_bytes()); // NumberOfIdEntries
}

fn build_rsrc_coff_object(mut items: Vec<ResourceItem>, target_arch: &str) -> Result<Vec<u8>, String> {
    let (machine, reloc_type, characteristics): (u16, u16, u16) = match target_arch {
        "x86_64" => (0x8664, 0x0003, 0x0000), // IMAGE_FILE_MACHINE_AMD64, IMAGE_REL_AMD64_ADDR32NB
        "x86" => (0x014C, 0x0007, 0x0100),    // IMAGE_FILE_MACHINE_I386, IMAGE_REL_I386_DIR32NB
        "aarch64" => (0xAA64, 0x0002, 0x0000), // IMAGE_FILE_MACHINE_ARM64, IMAGE_REL_ARM64_ADDR32NB
        other => return Err(format!("unsupported Windows target arch: {}", other)),
    };

    // Resource directory tables MUST be sorted ascending by (type, id, lang).
    items.sort_by_key(|it| (it.res_type, it.res_id, it.lang_id));

    // Group into (res_type -> [(res_id -> [item_indices])])
    let mut type_groups: Vec<(u32, Vec<(u32, Vec<usize>)>)> = Vec::new();
    for (idx, it) in items.iter().enumerate() {
        if let Some((_, id_groups)) = type_groups.iter_mut().find(|(t, _)| *t == it.res_type) {
            if let Some((_, lang_indices)) = id_groups.iter_mut().find(|(id, _)| *id == it.res_id) {
                lang_indices.push(idx);
            } else {
                id_groups.push((it.res_id, vec![idx]));
            }
        } else {
            type_groups.push((it.res_type, vec![(it.res_id, vec![idx])]));
        }
    }

    // Precompute exact section layout offsets within `.rsrc`
    let dir_size = |n: usize| 16 + n * 8;
    let level1_size = dir_size(type_groups.len());

    let mut cursor = level1_size;
    let mut level2_offsets = Vec::with_capacity(type_groups.len());
    for (_, id_groups) in &type_groups {
        level2_offsets.push(cursor);
        cursor += dir_size(id_groups.len());
    }

    let mut level3_offsets: Vec<Vec<usize>> = Vec::with_capacity(type_groups.len());
    for (_, id_groups) in &type_groups {
        let mut offs = Vec::with_capacity(id_groups.len());
        for (_, lang_indices) in id_groups {
            offs.push(cursor);
            cursor += dir_size(lang_indices.len());
        }
        level3_offsets.push(offs);
    }

    let data_entries_base = cursor;
    cursor += items.len() * 16; // Each IMAGE_RESOURCE_DATA_ENTRY is 16 bytes
    cursor = (cursor + 3) & !3;

    let mut payload_offsets = Vec::with_capacity(items.len());
    for it in &items {
        payload_offsets.push(cursor);
        cursor += (it.data.len() + 3) & !3;
    }

    // Build `.rsrc` section bytes
    let mut rsrc = Vec::with_capacity(cursor);

    // Level 1: Type directory
    push_resource_dir_header(&mut rsrc, type_groups.len() as u16);
    for (ti, (res_type, _)) in type_groups.iter().enumerate() {
        rsrc.extend_from_slice(&res_type.to_le_bytes());
        rsrc.extend_from_slice(&((level2_offsets[ti] as u32) | 0x8000_0000).to_le_bytes());
    }

    // Level 2: ID directories
    for (ti, (_, id_groups)) in type_groups.iter().enumerate() {
        debug_assert_eq!(rsrc.len(), level2_offsets[ti]);
        push_resource_dir_header(&mut rsrc, id_groups.len() as u16);
        for (ii, (res_id, _)) in id_groups.iter().enumerate() {
            rsrc.extend_from_slice(&res_id.to_le_bytes());
            rsrc.extend_from_slice(&((level3_offsets[ti][ii] as u32) | 0x8000_0000).to_le_bytes());
        }
    }

    // Level 3: Language directories
    for (ti, (_, id_groups)) in type_groups.iter().enumerate() {
        for (ii, (_, lang_indices)) in id_groups.iter().enumerate() {
            debug_assert_eq!(rsrc.len(), level3_offsets[ti][ii]);
            push_resource_dir_header(&mut rsrc, lang_indices.len() as u16);
            for &item_idx in lang_indices {
                let entry_off = data_entries_base + item_idx * 16;
                rsrc.extend_from_slice(&items[item_idx].lang_id.to_le_bytes());
                rsrc.extend_from_slice(&(entry_off as u32).to_le_bytes());
            }
        }
    }

    // Leaf IMAGE_RESOURCE_DATA_ENTRY records + relocation sites
    debug_assert_eq!(rsrc.len(), data_entries_base);
    let mut relocs: Vec<u32> = Vec::with_capacity(items.len());
    for (idx, it) in items.iter().enumerate() {
        relocs.push(rsrc.len() as u32);
        rsrc.extend_from_slice(&(payload_offsets[idx] as u32).to_le_bytes()); // OffsetToData (relocated via ADDR32NB)
        rsrc.extend_from_slice(&(it.data.len() as u32).to_le_bytes()); // Size
        rsrc.extend_from_slice(&0u32.to_le_bytes()); // CodePage
        rsrc.extend_from_slice(&0u32.to_le_bytes()); // Reserved
    }
    pad4(&mut rsrc);

    // Raw resource payloads (4-byte aligned)
    for (idx, it) in items.iter().enumerate() {
        debug_assert_eq!(rsrc.len(), payload_offsets[idx]);
        rsrc.extend_from_slice(&it.data);
        pad4(&mut rsrc);
    }

    // Assemble COFF object file:
    // [20B File Header][40B Section Header][rsrc bytes][10B * N Relocations][18B Symbol][4B String Table]
    let raw_data_ptr = 20u32 + 40u32;
    let relocs_ptr = raw_data_ptr + rsrc.len() as u32;
    let symtab_ptr = relocs_ptr + (relocs.len() as u32) * 10;

    let mut obj = Vec::with_capacity(symtab_ptr as usize + 18 + 4);

    // COFF File Header (20 bytes)
    obj.extend_from_slice(&machine.to_le_bytes());
    obj.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    obj.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    obj.extend_from_slice(&symtab_ptr.to_le_bytes()); // PointerToSymbolTable
    obj.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    obj.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    obj.extend_from_slice(&characteristics.to_le_bytes());

    // Section Header `.rsrc` (40 bytes)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    obj.extend_from_slice(&(rsrc.len() as u32).to_le_bytes()); // SizeOfRawData
    obj.extend_from_slice(&raw_data_ptr.to_le_bytes()); // PointerToRawData
    obj.extend_from_slice(&relocs_ptr.to_le_bytes()); // PointerToRelocations
    obj.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    obj.extend_from_slice(&(relocs.len() as u16).to_le_bytes()); // NumberOfRelocations
    obj.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    // IMAGE_SCN_CNT_INITIALIZED_DATA (0x40) | IMAGE_SCN_ALIGN_4BYTES (0x00300000) | IMAGE_SCN_MEM_READ (0x40000000)
    obj.extend_from_slice(&0x4030_0040u32.to_le_bytes());

    // Section raw data
    obj.extend_from_slice(&rsrc);

    // Relocations (10 bytes each, referencing symbol 0 = `.rsrc`)
    for va in relocs {
        obj.extend_from_slice(&va.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex
        obj.extend_from_slice(&reloc_type.to_le_bytes());
    }

    // Symbol Table (1 static section symbol for `.rsrc`, 18 bytes)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // Value
    obj.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber (1-based)
    obj.extend_from_slice(&0u16.to_le_bytes()); // Type
    obj.push(3u8); // StorageClass = IMAGE_SYM_CLASS_STATIC
    obj.push(0u8); // NumberOfAuxSymbols

    // Empty String Table (4 bytes length field = 4)
    obj.extend_from_slice(&4u32.to_le_bytes());

    Ok(obj)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");

    // Optional explicit icon export (never runs during normal `cargo build` so CARGO_MANIFEST_DIR stays untouched).
    if let Ok(export_path) = env::var("LIVING_NOTCH_EXPORT_ICO") {
        let images = generate_kibo_icon_images();
        let ico_bytes = build_ico_file(&images);
        if let Err(err) = fs::write(&export_path, &ico_bytes) {
            eprintln!("Failed to export ICO to {}: {}", export_path, err);
            std::process::exit(1);
        }
        return;
    }

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let Ok(out_dir) = env::var("OUT_DIR") else {
        println!("cargo:warning=OUT_DIR not set; skipping Windows PE resource embedding.");
        return;
    };
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".to_string());
    let pkg_version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.0.0".to_string());

    let images = generate_kibo_icon_images();
    if let Ok(ico_out) = env::var("SAKUBAR_EXPORT_ICO") {
        let _ = fs::write(&ico_out, build_ico_file(&images));
    }
    if let Ok(png_out) = env::var("SAKUBAR_EXPORT_PNG") {
        if let Some(img256) = images.iter().find(|i| i.size == 256) {
            let _ = fs::write(&png_out, &img256.data);
        }
    }
    let group_icon = build_rt_group_icon(&images);
    let version_info = build_rt_version(&pkg_version);
    let manifest = build_rt_manifest(&pkg_version);

    const RT_ICON: u32 = 3;
    const RT_GROUP_ICON: u32 = 14;
    const RT_VERSION: u32 = 16;
    const RT_MANIFEST: u32 = 24;
    const LANG_EN_US: u32 = 0x0409;

    let mut resources = Vec::with_capacity(images.len() + 3);
    for (idx, img) in images.into_iter().enumerate() {
        resources.push(ResourceItem {
            res_type: RT_ICON,
            res_id: (idx + 1) as u32,
            lang_id: LANG_EN_US,
            data: img.data,
        });
    }
    resources.push(ResourceItem {
        res_type: RT_GROUP_ICON,
        res_id: 1,
        lang_id: LANG_EN_US,
        data: group_icon,
    });
    resources.push(ResourceItem {
        res_type: RT_VERSION,
        res_id: 1,
        lang_id: LANG_EN_US,
        data: version_info,
    });
    resources.push(ResourceItem {
        res_type: RT_MANIFEST,
        res_id: 1,
        lang_id: LANG_EN_US,
        data: manifest,
    });

    let coff_bytes = match build_rsrc_coff_object(resources, &target_arch) {
        Ok(b) => b,
        Err(err) => {
            println!("cargo:warning=Failed to build Windows PE resources: {}", err);
            return;
        }
    };

    let obj_ext = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        "sakubar_res.obj"
    } else {
        "sakubar_res.o"
    };
    let obj_path = PathBuf::from(&out_dir).join(obj_ext);
    if let Err(err) = fs::write(&obj_path, &coff_bytes) {
        println!(
            "cargo:warning=Failed to write Windows PE resource object to {}: {}",
            obj_path.display(),
            err
        );
        return;
    }

    println!("cargo:rustc-link-arg={}", obj_path.display());
}
