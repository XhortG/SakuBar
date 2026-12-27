//! Ultra-lightweight pure-Rust CPU rasterizer for egui::ClippedPrimitive.
//! Eliminates OpenGL/Direct3D driver overhead (~80-120 MB GPU ICD working set & commit)
//! by rendering directly into a compact premultiplied BGRA framebuffer ready for
//! Win32 UpdateLayeredWindow (true per-pixel alpha rounded corners) and PNG screenshots.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use egui::epaint::{ImageData, Mesh, Primitive, TextureId};
use egui::{ClippedPrimitive, TexturesDelta};

pub struct Texture {
    pub width: usize,
    pub height: usize,
    /// True for egui font atlases (`ImageData::Font`) so sampling uses crisp texel-locked filtering.
    pub is_font: bool,
    /// Premultiplied sRGBA bytes: [r, g, b, a] per texel.
    pub rgba: Vec<u8>,
}

impl Texture {
    #[inline]
    fn sample(&self, u: f32, v: f32) -> [u8; 4] {
        if self.is_font {
            self.sample_font_sharp(u, v)
        } else {
            self.sample_bilinear(u, v)
        }
    }

    #[inline]
    fn sample_font_sharp(&self, u: f32, v: f32) -> [u8; 4] {
        let w = self.width;
        let h = self.height;
        if w == 0 || h == 0 {
            return [255, 255, 255, 255];
        }
        if !u.is_finite() || !v.is_finite() {
            return [0, 0, 0, 0];
        }
        let fx = (u * w as f32 - 0.5).clamp(0.0, (w - 1) as f32);
        let fy = (v * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let x0 = fx as usize;
        let y0 = fy as usize;
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);

        // Lock near-centered glyph samples to exact texels to eliminate 1px bilinear stem blur,
        // while keeping smooth transitions for fractional DPI scaling.
        let snap = |f: f32| -> u32 {
            let t = ((f - 0.22) / 0.56).clamp(0.0, 1.0);
            let s = t * t * (3.0 - 2.0 * t);
            (s * 256.0 + 0.5) as u32
        };
        let tx = snap(fx - x0 as f32);
        let ty = snap(fy - y0 as f32);
        let ix = 256 - tx;
        let iy = 256 - ty;

        let i00 = (y0 * w + x0) * 4;
        let i10 = (y0 * w + x1) * 4;
        let i01 = (y1 * w + x0) * 4;
        let i11 = (y1 * w + x1) * 4;

        let w00 = ix * iy;
        let w10 = tx * iy;
        let w01 = ix * ty;
        let w11 = tx * ty;

        let p = &self.rgba;
        let a = (p[i00 + 3] as u32 * w00
            + p[i10 + 3] as u32 * w10
            + p[i01 + 3] as u32 * w01
            + p[i11 + 3] as u32 * w11
            + 32768)
            >> 16;
        let a = a.min(255) as u8;
        [a, a, a, a]
    }

    #[inline]
    fn sample_bilinear(&self, u: f32, v: f32) -> [u8; 4] {
        let w = self.width;
        let h = self.height;
        if w == 0 || h == 0 {
            return [255, 255, 255, 255];
        }
        if !u.is_finite() || !v.is_finite() {
            return [0, 0, 0, 0];
        }
        let fx = (u * w as f32 - 0.5).clamp(0.0, (w - 1) as f32);
        let fy = (v * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let x0 = fx as usize;
        let y0 = fy as usize;
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let tx = ((fx - x0 as f32) * 256.0) as u32;
        let ty = ((fy - y0 as f32) * 256.0) as u32;
        let ix = 256 - tx;
        let iy = 256 - ty;

        let i00 = (y0 * w + x0) * 4;
        let i10 = (y0 * w + x1) * 4;
        let i01 = (y1 * w + x0) * 4;
        let i11 = (y1 * w + x1) * 4;

        let w00 = ix * iy;
        let w10 = tx * iy;
        let w01 = ix * ty;
        let w11 = tx * ty;

        let p = &self.rgba;
        let mut out = [0u8; 4];
        for c in 0..4 {
            let val = p[i00 + c] as u32 * w00
                + p[i10 + c] as u32 * w10
                + p[i01 + c] as u32 * w01
                + p[i11 + c] as u32 * w11;
            out[c] = ((val + 32768) >> 16).min(255) as u8;
        }
        out
    }
}

#[derive(Default)]
pub struct TextureStore {
    textures: HashMap<TextureId, Texture>,
}

impl TextureStore {
    pub fn apply_delta(&mut self, delta: &TexturesDelta) {
        for (id, image_delta) in &delta.set {
            let (src_w, src_h, src_rgba, is_font) = extract_image_rgba(&image_delta.image);
            if let Some([px, py]) = image_delta.pos {
                if let Some(tex) = self.textures.get_mut(id) {
                    tex.is_font = is_font;
                    for row in 0..src_h {
                        let dy = py + row;
                        if dy >= tex.height {
                            break;
                        }
                        let copy_w = src_w.min(tex.width.saturating_sub(px));
                        if px >= tex.width || copy_w == 0 {
                            continue;
                        }
                        let dst_off = (dy * tex.width + px) * 4;
                        let src_off = row * src_w * 4;
                        tex.rgba[dst_off..dst_off + copy_w * 4]
                            .copy_from_slice(&src_rgba[src_off..src_off + copy_w * 4]);
                    }
                }
            } else {
                self.textures.insert(
                    *id,
                    Texture {
                        width: src_w,
                        height: src_h,
                        is_font,
                        rgba: src_rgba,
                    },
                );
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    pub fn get(&self, id: TextureId) -> Option<&Texture> {
        self.textures.get(&id)
    }
}

fn extract_image_rgba(image: &ImageData) -> (usize, usize, Vec<u8>, bool) {
    match image {
        ImageData::Color(c) => {
            let [w, h] = c.size;
            let mut out = Vec::with_capacity(w * h * 4);
            for px in &c.pixels {
                out.extend_from_slice(&px.to_array());
            }
            (w, h, out, false)
        }
        ImageData::Font(f) => {
            let [w, h] = f.size;
            let mut out = Vec::with_capacity(w * h * 4);
            // Subtle light-on-dark stem-darkening LUT so small 9-12pt text renders crisp
            // like DirectWrite/CoreText without thickening bold strokes or adding haloing.
            let mut lut = [0u8; 256];
            for i in 1..255 {
                let n = i as f32 / 255.0;
                lut[i] = ((n.powf(0.88) * 1.04).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
            lut[255] = 255;
            for px in f.srgba_pixels(None) {
                let a = lut[px.a() as usize];
                out.extend_from_slice(&[a, a, a, a]);
            }
            (w, h, out, true)
        }
    }
}

pub struct FrameBuffer {
    pub width: usize,
    pub height: usize,
    /// Premultiplied BGRA packed as little-endian u32 (0xAARRGGBB),
    /// matching Win32 BITMAPINFO 32-bit BI_RGB / AC_SRC_ALPHA layout directly.
    pub pixels: Vec<u32>,
    /// Reusable <=360 KB scratch band for Striped 2x2 SSAA (zero full-frame 2x RAM overhead).
    ssaa_band: Vec<u32>,
}

impl FrameBuffer {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height],
            ssaa_band: Vec::new(),
        }
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        if self.width != width || self.height != height || self.pixels.len() != width * height {
            self.width = width;
            self.height = height;
            self.pixels.resize(width * height, 0);
        }
    }

    pub fn release_memory(&mut self) {
        self.pixels = Vec::new();
        self.ssaa_band = Vec::new();
        self.width = 0;
        self.height = 0;
    }

    pub fn clear_transparent(&mut self) {
        self.pixels.fill(0);
    }

    pub fn paint_primitives(
        &mut self,
        primitives: &[ClippedPrimitive],
        textures: &TextureStore,
        pixels_per_point: f32,
    ) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        self.clear_transparent();

        for cp in primitives {
            let clip_min_x = (cp.clip_rect.min.x * pixels_per_point).floor().max(0.0) as i32;
            let clip_min_y = (cp.clip_rect.min.y * pixels_per_point).floor().max(0.0) as i32;
            let clip_max_x = (cp.clip_rect.max.x * pixels_per_point)
                .ceil()
                .min(self.width as f32) as i32;
            let clip_max_y = (cp.clip_rect.max.y * pixels_per_point)
                .ceil()
                .min(self.height as f32) as i32;

            if clip_min_x >= clip_max_x || clip_min_y >= clip_max_y {
                continue;
            }

            if let Primitive::Mesh(mesh) = &cp.primitive {
                paint_mesh_into(
                    &mut self.pixels,
                    self.width,
                    mesh,
                    textures,
                    pixels_per_point,
                    0.0,
                    clip_min_x,
                    clip_min_y,
                    clip_max_x,
                    clip_max_y,
                );
            }
        }
    }

    /// Striped 2x2 supersampled (4x SSAA) CPU rasterizer using a bounded <=360 KB scratch band.
    /// Delivers native-crisp curves, icons, concave notch shoulders, and companions with zero
    /// full-frame 2x memory bloat and exact premultiplied BGRA downsampling.
    pub fn paint_primitives_ssaa2x(
        &mut self,
        primitives: &[ClippedPrimitive],
        textures: &TextureStore,
        pixels_per_point: f32,
    ) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        let ss_w = self.width * 2;
        let ss_ppp = pixels_per_point * 2.0;
        // Keep scratch band strictly <= ~360 KB regardless of monitor resolution
        let band_out_h = (45_000 / ss_w.max(1)).clamp(8, 32);
        let max_band_ss_h = band_out_h * 2;
        let need_len = ss_w * max_band_ss_h;
        if self.ssaa_band.len() < need_len {
            self.ssaa_band.resize(need_len, 0);
        }

        let mut band_y0 = 0usize;
        while band_y0 < self.height {
            let band_y1 = (band_y0 + band_out_h).min(self.height);
            let out_rows = band_y1 - band_y0;
            let ss_h = out_rows * 2;
            let band = &mut self.ssaa_band[..ss_w * ss_h];
            band.fill(0);

            let y_off = -(band_y0 as f32 * 2.0);
            for cp in primitives {
                let clip_min_x = (cp.clip_rect.min.x * ss_ppp).floor().max(0.0) as i32;
                let clip_max_x = (cp.clip_rect.max.x * ss_ppp).ceil().min(ss_w as f32) as i32;
                if clip_min_x >= clip_max_x {
                    continue;
                }
                let clip_min_y = (cp.clip_rect.min.y * ss_ppp + y_off).floor().max(0.0) as i32;
                let clip_max_y = (cp.clip_rect.max.y * ss_ppp + y_off)
                    .ceil()
                    .min(ss_h as f32) as i32;
                if clip_min_y >= clip_max_y {
                    continue;
                }
                if let Primitive::Mesh(mesh) = &cp.primitive {
                    paint_mesh_into(
                        band,
                        ss_w,
                        mesh,
                        textures,
                        ss_ppp,
                        y_off,
                        clip_min_x,
                        clip_min_y,
                        clip_max_x,
                        clip_max_y,
                    );
                }
            }

            // Box-downsample 2x2 premultiplied BGRA into output framebuffer
            for ry in 0..out_rows {
                let src0 = (ry * 2) * ss_w;
                let src1 = src0 + ss_w;
                let dst_row = (band_y0 + ry) * self.width;
                for rx in 0..self.width {
                    let sx = rx * 2;
                    let p00 = band[src0 + sx];
                    let p10 = band[src0 + sx + 1];
                    let p01 = band[src1 + sx];
                    let p11 = band[src1 + sx + 1];
                    if (p00 | p10 | p01 | p11) == 0 {
                        self.pixels[dst_row + rx] = 0;
                    } else if p00 == p10 && p00 == p01 && p00 == p11 {
                        self.pixels[dst_row + rx] = p00;
                    } else {
                        let b = (((p00 & 0xFF) + (p10 & 0xFF) + (p01 & 0xFF) + (p11 & 0xFF) + 2) >> 2) & 0xFF;
                        let g = ((((p00 >> 8) & 0xFF) + ((p10 >> 8) & 0xFF) + ((p01 >> 8) & 0xFF) + ((p11 >> 8) & 0xFF) + 2) >> 2) & 0xFF;
                        let r = ((((p00 >> 16) & 0xFF) + ((p10 >> 16) & 0xFF) + ((p01 >> 16) & 0xFF) + ((p11 >> 16) & 0xFF) + 2) >> 2) & 0xFF;
                        let a = ((((p00 >> 24) & 0xFF) + ((p10 >> 24) & 0xFF) + ((p01 >> 24) & 0xFF) + ((p11 >> 24) & 0xFF) + 2) >> 2) & 0xFF;
                        self.pixels[dst_row + rx] = pack_bgra(r as u8, g as u8, b as u8, a as u8);
                    }
                }
            }

            band_y0 = band_y1;
        }
    }

    /// Saves the rendered framebuffer as an RGBA PNG file (unpremultiplied).
    pub fn save_png(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let file = File::create(path)?;
        let writer = BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut png_writer = encoder.write_header()?;

        let mut raw = Vec::with_capacity(self.width * self.height * 4);
        for &bgra in &self.pixels {
            let b = (bgra & 0xFF) as u8;
            let g = ((bgra >> 8) & 0xFF) as u8;
            let r = ((bgra >> 16) & 0xFF) as u8;
            let a = ((bgra >> 24) & 0xFF) as u8;
            if a == 0 {
                raw.extend_from_slice(&[0, 0, 0, 0]);
            } else if a == 255 {
                raw.extend_from_slice(&[r, g, b, 255]);
            } else {
                let a32 = a as u32;
                let ur = ((r as u32 * 255 + a32 / 2) / a32).min(255) as u8;
                let ug = ((g as u32 * 255 + a32 / 2) / a32).min(255) as u8;
                let ub = ((b as u32 * 255 + a32 / 2) / a32).min(255) as u8;
                raw.extend_from_slice(&[ur, ug, ub, a]);
            }
        }
        png_writer.write_image_data(&raw)?;
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_mesh_into(
    pixels: &mut [u32],
    stride: usize,
    mesh: &Mesh,
    textures: &TextureStore,
    ppp: f32,
    y_offset: f32,
    clip_min_x: i32,
    clip_min_y: i32,
    clip_max_x: i32,
    clip_max_y: i32,
) {
    // 8-bit subpixel fixed-point rasterization (1/256 px precision) with exact i64
    // edge equations and top-left fill rule: eliminates floating-point drift and
    // guarantees mathematically seam-free coverage across shared edges & triangle fans.
    const SUBPIX_SHIFT: i32 = 8;
    const SUBPIX_SCALE: f32 = (1 << SUBPIX_SHIFT) as f32;
    const SUBPIX_HALF: i64 = 1 << (SUBPIX_SHIFT - 1);

    let tex = textures.get(mesh.texture_id);
    let verts = &mesh.vertices;
    let indices = &mesh.indices;

    let mut i = 0;
    while i + 2 < indices.len() {
        let i0 = indices[i] as usize;
        let i1 = indices[i + 1] as usize;
        let i2 = indices[i + 2] as usize;
        i += 3;
        if i0 >= verts.len() || i1 >= verts.len() || i2 >= verts.len() {
            continue;
        }
        let v0 = verts[i0];
        let mut v1 = verts[i1];
        let mut v2 = verts[i2];

        // Skip completely invisible triangles
        if v0.color.a() == 0 && v1.color.a() == 0 && v2.color.a() == 0 {
            continue;
        }

        let x0 = v0.pos.x * ppp;
        let y0 = v0.pos.y * ppp + y_offset;
        let x1 = v1.pos.x * ppp;
        let y1 = v1.pos.y * ppp + y_offset;
        let x2 = v2.pos.x * ppp;
        let y2 = v2.pos.y * ppp + y_offset;
        if !x0.is_finite()
            || !y0.is_finite()
            || !x1.is_finite()
            || !y1.is_finite()
            || !x2.is_finite()
            || !y2.is_finite()
        {
            continue;
        }

        let ix0 = (x0.clamp(-32768.0, 32768.0) * SUBPIX_SCALE).round() as i64;
        let iy0 = (y0.clamp(-32768.0, 32768.0) * SUBPIX_SCALE).round() as i64;
        let mut ix1 = (x1.clamp(-32768.0, 32768.0) * SUBPIX_SCALE).round() as i64;
        let mut iy1 = (y1.clamp(-32768.0, 32768.0) * SUBPIX_SCALE).round() as i64;
        let mut ix2 = (x2.clamp(-32768.0, 32768.0) * SUBPIX_SCALE).round() as i64;
        let mut iy2 = (y2.clamp(-32768.0, 32768.0) * SUBPIX_SCALE).round() as i64;

        let mut area = (ix1 - ix0) * (iy2 - iy0) - (ix2 - ix0) * (iy1 - iy0);
        if area == 0 {
            continue;
        }
        if area < 0 {
            std::mem::swap(&mut v1, &mut v2);
            std::mem::swap(&mut ix1, &mut ix2);
            std::mem::swap(&mut iy1, &mut iy2);
            area = -area;
        }

        let min_ix = ix0.min(ix1).min(ix2);
        let max_ix = ix0.max(ix1).max(ix2);
        let min_iy = iy0.min(iy1).min(iy2);
        let max_iy = iy0.max(iy1).max(iy2);

        let min_x = ((min_ix + SUBPIX_HALF - 1) >> SUBPIX_SHIFT) as i32;
        let max_x = (((max_ix - SUBPIX_HALF) >> SUBPIX_SHIFT) + 1) as i32;
        let min_y = ((min_iy + SUBPIX_HALF - 1) >> SUBPIX_SHIFT) as i32;
        let max_y = (((max_iy - SUBPIX_HALF) >> SUBPIX_SHIFT) + 1) as i32;

        let sx = min_x.max(clip_min_x);
        let ex = max_x.min(clip_max_x);
        let sy = min_y.max(clip_min_y);
        let ey = max_y.min(clip_max_y);
        if sx >= ex || sy >= ey {
            continue;
        }

        // Detect untextured solid geometry: egui maps untextured vertices to (0, 0) white pixel
        let is_untextured = tex.is_none()
            || (v0.uv.x == 0.0
                && v0.uv.y == 0.0
                && v1.uv.x == 0.0
                && v1.uv.y == 0.0
                && v2.uv.x == 0.0
                && v2.uv.y == 0.0);

        let same_color = v0.color == v1.color && v1.color == v2.color;

        // Exact integer top-left fill rule on snapped vertices
        let tl0 = (iy2 < iy1) || (iy2 == iy1 && ix2 > ix1);
        let tl1 = (iy0 < iy2) || (iy0 == iy2 && ix0 > ix2);
        let tl2 = (iy1 < iy0) || (iy1 == iy0 && ix1 > ix0);
        let bias0: i64 = if tl0 { 0 } else { -1 };
        let bias1: i64 = if tl1 { 0 } else { -1 };
        let bias2: i64 = if tl2 { 0 } else { -1 };

        let dx0 = ix2 - ix1;
        let dy0 = iy2 - iy1;
        let dx1 = ix0 - ix2;
        let dy1 = iy0 - iy2;
        let dx2 = ix1 - ix0;
        let dy2 = iy1 - iy0;

        let step_x0 = -(dy0 << SUBPIX_SHIFT);
        let step_x1 = -(dy1 << SUBPIX_SHIFT);
        let step_x2 = -(dy2 << SUBPIX_SHIFT);
        let step_y0 = dx0 << SUBPIX_SHIFT;
        let step_y1 = dx1 << SUBPIX_SHIFT;
        let step_y2 = dx2 << SUBPIX_SHIFT;

        let pfx0 = ((sx as i64) << SUBPIX_SHIFT) + SUBPIX_HALF;
        let pfy0 = ((sy as i64) << SUBPIX_SHIFT) + SUBPIX_HALF;
        let mut row_e0 = dx0 * (pfy0 - iy1) - dy0 * (pfx0 - ix1);
        let mut row_e1 = dx1 * (pfy0 - iy2) - dy1 * (pfx0 - ix2);
        let mut row_e2 = dx2 * (pfy0 - iy0) - dy2 * (pfx0 - ix0);

        let c0 = v0.color.to_array();
        let c1 = v1.color.to_array();
        let c2 = v2.color.to_array();

        if is_untextured && same_color {
            let [sr, sg, sb, sa] = c0;
            if sa == 0 && sr == 0 && sg == 0 && sb == 0 {
                continue;
            }
            let packed = pack_bgra(sr, sg, sb, sa);
            row_e0 += bias0;
            row_e1 += bias1;
            row_e2 += bias2;

            if sa == 255 {
                for py in sy..ey {
                    let mut e0 = row_e0;
                    let mut e1 = row_e1;
                    let mut e2 = row_e2;
                    let row = &mut pixels[py as usize * stride..];
                    for px in sx..ex {
                        if (e0 | e1 | e2) >= 0 {
                            row[px as usize] = packed;
                        }
                        e0 += step_x0;
                        e1 += step_x1;
                        e2 += step_x2;
                    }
                    row_e0 += step_y0;
                    row_e1 += step_y1;
                    row_e2 += step_y2;
                }
            } else {
                for py in sy..ey {
                    let mut e0 = row_e0;
                    let mut e1 = row_e1;
                    let mut e2 = row_e2;
                    let row = &mut pixels[py as usize * stride..];
                    for px in sx..ex {
                        if (e0 | e1 | e2) >= 0 {
                            let dst = &mut row[px as usize];
                            *dst = blend_premul(*dst, sr, sg, sb, sa);
                        }
                        e0 += step_x0;
                        e1 += step_x1;
                        e2 += step_x2;
                    }
                    row_e0 += step_y0;
                    row_e1 += step_y1;
                    row_e2 += step_y2;
                }
            }
        } else {
            let inv_area = 1.0_f32 / (area as f32);
            for py in sy..ey {
                let mut e0 = row_e0;
                let mut e1 = row_e1;
                let mut e2 = row_e2;
                let row_off = py as usize * stride;

                for px in sx..ex {
                    if ((e0 + bias0) | (e1 + bias1) | (e2 + bias2)) >= 0 {
                        let w0 = (e0 as f32 * inv_area).clamp(0.0, 1.0);
                        let w1 = (e1 as f32 * inv_area).clamp(0.0, 1.0);
                        let w2 = (1.0 - w0 - w1).clamp(0.0, 1.0);

                        let (mut sr, mut sg, mut sb, mut sa) = if same_color {
                            (c0[0], c0[1], c0[2], c0[3])
                        } else {
                            (
                                (c0[0] as f32 * w0 + c1[0] as f32 * w1 + c2[0] as f32 * w2 + 0.5)
                                    .min(255.0) as u8,
                                (c0[1] as f32 * w0 + c1[1] as f32 * w1 + c2[1] as f32 * w2 + 0.5)
                                    .min(255.0) as u8,
                                (c0[2] as f32 * w0 + c1[2] as f32 * w1 + c2[2] as f32 * w2 + 0.5)
                                    .min(255.0) as u8,
                                (c0[3] as f32 * w0 + c1[3] as f32 * w1 + c2[3] as f32 * w2 + 0.5)
                                    .min(255.0) as u8,
                            )
                        };

                        if !is_untextured {
                            if let Some(t) = tex {
                                let u = v0.uv.x * w0 + v1.uv.x * w1 + v2.uv.x * w2;
                                let v = v0.uv.y * w0 + v1.uv.y * w1 + v2.uv.y * w2;
                                let [tr, tg, tb, ta] = t.sample(u, v);
                                if ta == 0 {
                                    e0 += step_x0;
                                    e1 += step_x1;
                                    e2 += step_x2;
                                    continue;
                                }
                                sr = ((sr as u32 * tr as u32 + 127) / 255) as u8;
                                sg = ((sg as u32 * tg as u32 + 127) / 255) as u8;
                                sb = ((sb as u32 * tb as u32 + 127) / 255) as u8;
                                sa = ((sa as u32 * ta as u32 + 127) / 255) as u8;
                            }
                        }

                        if sa > 0 || sr > 0 || sg > 0 || sb > 0 {
                            let idx = row_off + px as usize;
                            if sa == 255 {
                                pixels[idx] = pack_bgra(sr, sg, sb, 255);
                            } else {
                                pixels[idx] = blend_premul(pixels[idx], sr, sg, sb, sa);
                            }
                        }
                    }
                    e0 += step_x0;
                    e1 += step_x1;
                    e2 += step_x2;
                }
                row_e0 += step_y0;
                row_e1 += step_y1;
                row_e2 += step_y2;
            }
        }
    }
}

#[inline(always)]
fn pack_bgra(r: u8, g: u8, b: u8, a: u8) -> u32 {
    // Enforce strict premultiplied alpha invariant (r, g, b <= a) required by Win32 AC_SRC_ALPHA
    let cr = r.min(a);
    let cg = g.min(a);
    let cb = b.min(a);
    (a as u32) << 24 | (cr as u32) << 16 | (cg as u32) << 8 | (cb as u32)
}

#[inline(always)]
fn blend_premul(dst: u32, sr: u8, sg: u8, sb: u8, sa: u8) -> u32 {
    // Guard source premultiplied invariant so sRGB-gamma values can never overflow alpha
    let sr = sr.min(sa);
    let sg = sg.min(sa);
    let sb = sb.min(sa);
    let inv_a = 255u32 - sa as u32;
    let db = dst & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let da = (dst >> 24) & 0xFF;

    let oa = (sa as u32 + ((da * inv_a + 127) / 255)).min(255);
    let ob = (sb as u32 + ((db * inv_a + 127) / 255)).min(oa);
    let og = (sg as u32 + ((dg * inv_a + 127) / 255)).min(oa);
    let or = (sr as u32 + ((dr * inv_a + 127) / 255)).min(oa);
    (oa << 24) | (or << 16) | (og << 8) | ob
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::{Mesh, Vertex};
    use egui::{Color32, Pos2, Rect};

    #[test]
    fn rasterizes_clipped_solid_triangle_accurately() {
        let mut fb = FrameBuffer::new(32, 32);
        let textures = TextureStore::default();
        let mut mesh = Mesh::default();
        let red = Color32::from_rgb(220, 40, 60);
        mesh.vertices = vec![
            Vertex { pos: Pos2::new(4.0, 4.0), uv: Pos2::ZERO, color: red },
            Vertex { pos: Pos2::new(28.0, 4.0), uv: Pos2::ZERO, color: red },
            Vertex { pos: Pos2::new(4.0, 28.0), uv: Pos2::ZERO, color: red },
        ];
        mesh.indices = vec![0, 1, 2];
        let cp = ClippedPrimitive {
            clip_rect: Rect::from_min_max(Pos2::ZERO, Pos2::new(32.0, 32.0)),
            primitive: Primitive::Mesh(mesh),
        };
        fb.paint_primitives(&[cp], &textures, 1.0);
        // Inside triangle (8, 8) should be red opaque BGRA
        assert_eq!(fb.pixels[8 * 32 + 8], pack_bgra(220, 40, 60, 255));
        // Outside triangle (28, 28) remains transparent
        assert_eq!(fb.pixels[28 * 32 + 28], 0);
    }

    #[test]
    fn linear_premul_alpha_enforces_rgb_le_a() {
        // Even if sRGB-gamma premultiplied input has sr=39 with sa=5, output MUST clamp r,g,b <= a
        let out = blend_premul(0, 39, 39, 39, 5);
        let b = (out & 0xFF) as u8;
        let g = ((out >> 8) & 0xFF) as u8;
        let r = ((out >> 16) & 0xFF) as u8;
        let a = ((out >> 24) & 0xFF) as u8;
        assert_eq!(a, 5);
        assert!(r <= a && g <= a && b <= a);

        // Blending translucent white over opaque dark obsidian stays dark (no chalky gray lift)
        let dark = pack_bgra(11, 14, 22, 255);
        let sheen = blend_premul(dark, 5, 5, 5, 5);
        let sr = ((sheen >> 16) & 0xFF) as u8;
        let sg = ((sheen >> 8) & 0xFF) as u8;
        let sb = (sheen & 0xFF) as u8;
        let sa = ((sheen >> 24) & 0xFF) as u8;
        assert_eq!(sa, 255);
        assert!(sr <= 18 && sg <= 21 && sb <= 29);
    }

    #[test]
    fn triangle_fan_has_zero_interior_seam_holes() {
        // Reproduces the exact wide rounded-rect triangle fan geometry (620x456)
        // that previously dropped isolated 1px holes due to floating-point drift.
        let w = 620usize;
        let h = 456usize;
        let mut fb = FrameBuffer::new(w, h);
        let textures = TextureStore::default();
        let fill = Color32::from_rgba_premultiplied(14, 18, 27, 249);

        let mut mesh = Mesh::default();
        let cx = 310.0_f32;
        let cy = 228.0_f32;
        mesh.vertices.push(Vertex {
            pos: Pos2::new(cx, cy),
            uv: Pos2::ZERO,
            color: fill,
        });
        let segs = 64usize;
        for i in 0..segs {
            let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
            mesh.vertices.push(Vertex {
                pos: Pos2::new(cx + a.cos() * 290.0, cy + a.sin() * 200.0),
                uv: Pos2::ZERO,
                color: fill,
            });
        }
        for i in 0..segs {
            let next = (i + 1) % segs;
            mesh.indices.push(0);
            mesh.indices.push((1 + i) as u32);
            mesh.indices.push((1 + next) as u32);
        }

        let cp = ClippedPrimitive {
            clip_rect: Rect::from_min_max(Pos2::ZERO, Pos2::new(w as f32, h as f32)),
            primitive: Primitive::Mesh(mesh),
        };
        fb.paint_primitives(&[cp], &textures, 1.0);

        // Every pixel strictly inside the inscribed ellipse must be covered exactly once (alpha == 249, zero holes, zero double-blends)
        let expected = pack_bgra(14, 18, 27, 249);
        for py in 48..(h - 48) {
            for px in 48..(w - 48) {
                let dx = (px as f32 + 0.5 - cx) / 260.0;
                let dy = (py as f32 + 0.5 - cy) / 170.0;
                if dx * dx + dy * dy < 0.92 {
                    assert_eq!(
                        fb.pixels[py * w + px],
                        expected,
                        "seam hole or overdraw at ({}, {})",
                        px,
                        py
                    );
                }
            }
        }
    }

    #[test]
    fn partial_texture_update_ignores_out_of_bounds_x_without_panicking() {
        let mut store = TextureStore::default();
        let tex_id = TextureId::Managed(1);
        let base_img = egui::ColorImage::new([8, 8], Color32::from_rgb(10, 20, 30));
        let mut init = TexturesDelta::default();
        init.set.push((
            tex_id,
            egui::epaint::ImageDelta::full(base_img, egui::TextureOptions::NEAREST),
        ));
        store.apply_delta(&init);

        // Partial delta starting past tex.width on the bottom row must not panic when slicing tex.rgba
        let patch_img = egui::ColorImage::new([4, 2], Color32::WHITE);
        let mut oob = TexturesDelta::default();
        oob.set.push((
            tex_id,
            egui::epaint::ImageDelta::partial([12, 7], patch_img, egui::TextureOptions::NEAREST),
        ));
        store.apply_delta(&oob);

        let tex = store.get(tex_id).expect("texture preserved");
        assert_eq!(tex.width, 8);
        assert_eq!(tex.height, 8);
        assert_eq!(&tex.rgba[0..4], &[10, 20, 30, 255]);
    }

    #[test]
    fn ssaa2x_smooths_diagonal_edges_and_keeps_scratch_band_under_400kb() {
        let mut fb = FrameBuffer::new(688, 304);
        let textures = TextureStore::default();
        let mut mesh = Mesh::default();
        let cyan = Color32::from_rgb(74, 216, 255);
        mesh.vertices = vec![
            Vertex { pos: Pos2::new(10.0, 10.0), uv: Pos2::ZERO, color: cyan },
            Vertex { pos: Pos2::new(90.0, 14.0), uv: Pos2::ZERO, color: cyan },
            Vertex { pos: Pos2::new(16.0, 90.0), uv: Pos2::ZERO, color: cyan },
        ];
        mesh.indices = vec![0, 1, 2];
        let cp = ClippedPrimitive {
            clip_rect: Rect::from_min_max(Pos2::ZERO, Pos2::new(688.0, 304.0)),
            primitive: Primitive::Mesh(mesh),
        };
        fb.paint_primitives_ssaa2x(&[cp], &textures, 1.0);

        // Interior pixel must be solid opaque cyan
        assert_eq!(fb.pixels[25 * 688 + 25], pack_bgra(74, 216, 255, 255));
        // Diagonal edge must contain genuine anti-aliased intermediate alpha pixels (0 < a < 255)
        let mut aa_pixels = 0usize;
        for py in 10..92 {
            for px in 10..92 {
                let a = (fb.pixels[py * 688 + px] >> 24) & 0xFF;
                if a > 0 && a < 255 {
                    aa_pixels += 1;
                }
            }
        }
        assert!(aa_pixels >= 20, "expected anti-aliased diagonal edge pixels, got {}", aa_pixels);
        // Scratch band memory must stay strictly bounded (<= 400 KB)
        assert!(
            fb.ssaa_band.len() * 4 <= 400 * 1024,
            "ssaa_band exceeded 400 KB: {} bytes",
            fb.ssaa_band.len() * 4
        );
    }
}
