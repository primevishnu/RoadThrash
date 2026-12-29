//! Runtime TrueType font atlas baked into a single straight-alpha RGBA8 texture.
//!
//! Uses native Win32 GDI (`CreateFontW` / `CreateDIBSection` / `TextOutW`) on Windows
//! with zero extra Cargo dependencies, and falls back cleanly to a built-in 5x7 bitmap
//! font if GDI initialization fails or when compiled on non-Windows targets.

const FIRST_ASCII: u32 = 32;
const LAST_ASCII: u32 = 126;
const ASCII_COUNT: usize = (LAST_ASCII - FIRST_ASCII + 1) as usize; // 95
const EXTRA_CHARS: [char; 4] = ['·', '•', '–', '—'];
const EXTRA_COUNT: usize = EXTRA_CHARS.len();
const GLYPHS_PER_FACE: usize = ASCII_COUNT + EXTRA_COUNT;
const FACE_COUNT: usize = 3;

const DEFAULT_ATLAS_SIZE: u32 = 1024;
const MAX_ATLAS_SIZE: u32 = 2048;
const WHITE_BLOCK_SIZE: u32 = 6;
const GLYPH_PAD: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontFace {
    Ui,
    Display,
    Mono,
}

impl FontFace {
    const ALL: [FontFace; FACE_COUNT] = [FontFace::Ui, FontFace::Display, FontFace::Mono];

    #[inline]
    fn index(self) -> usize {
        match self {
            FontFace::Ui => 0,
            FontFace::Display => 1,
            FontFace::Mono => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Glyph {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub w: f32,
    pub h: f32,
    pub xoff: f32,
    pub yoff: f32,
    pub adv: f32,
}

#[derive(Clone)]
struct FaceMetrics {
    line_height: f32,
    glyphs: [Glyph; GLYPHS_PER_FACE],
    #[cfg(test)]
    face_name: String,
    #[cfg(test)]
    baked_px: i32,
}

impl FaceMetrics {
    fn empty() -> Self {
        Self {
            line_height: 1.0,
            glyphs: [Glyph::default(); GLYPHS_PER_FACE],
            #[cfg(test)]
            face_name: String::new(),
            #[cfg(test)]
            baked_px: 0,
        }
    }
}

pub struct FontAtlas {
    pub rgba: Vec<u8>,
    pub size: u32,
    pub white_uv: [f32; 2],
    faces: [FaceMetrics; FACE_COUNT],
    #[cfg(test)]
    used_area: u64,
}

impl FontAtlas {
    pub fn build() -> Self {
        #[cfg(windows)]
        let (mut faces, raster_glyphs) = win32_gdi::rasterize_all_faces()
            .unwrap_or_else(fallback::rasterize_all_faces);

        #[cfg(not(windows))]
        let (mut faces, raster_glyphs) = fallback::rasterize_all_faces();

        let (size, rgba, white_uv, used_area) = pack_atlas(&mut faces, &raster_glyphs);

        #[cfg(not(test))]
        let _ = used_area;

        Self {
            rgba,
            size,
            white_uv,
            faces,
            #[cfg(test)]
            used_area,
        }
    }

    #[inline]
    pub fn line_height(&self, face: FontFace) -> f32 {
        self.faces[face.index()].line_height
    }

    #[inline]
    pub fn glyph(&self, face: FontFace, ch: char) -> Glyph {
        let glyphs = &self.faces[face.index()].glyphs;
        let idx = char_to_glyph_index(ch);
        glyphs[idx]
    }

    pub fn measure(&self, face: FontFace, text: &str, target_px: f32) -> f32 {
        if text.is_empty() || target_px <= 0.0 {
            return 0.0;
        }
        let lh = self.line_height(face);
        if lh <= 0.0 {
            return 0.0;
        }
        let scale = target_px / lh;
        let mut max_w: f32 = 0.0;
        let mut cur_w: f32 = 0.0;
        for ch in text.chars() {
            if ch == '\n' {
                if cur_w > max_w {
                    max_w = cur_w;
                }
                cur_w = 0.0;
                continue;
            }
            if ch == '\r' {
                continue;
            }
            cur_w += self.glyph(face, ch).adv;
        }
        if cur_w > max_w {
            max_w = cur_w;
        }
        max_w * scale
    }
}

#[inline]
fn glyph_index_to_char(idx: usize) -> char {
    if idx < ASCII_COUNT {
        char::from_u32(FIRST_ASCII + idx as u32).unwrap_or('?')
    } else {
        EXTRA_CHARS[idx - ASCII_COUNT]
    }
}

#[inline]
fn char_to_glyph_index(ch: char) -> usize {
    let code = ch as u32;
    if (FIRST_ASCII..=LAST_ASCII).contains(&code) {
        return (code - FIRST_ASCII) as usize;
    }
    match ch {
        '·' => ASCII_COUNT,
        '•' => ASCII_COUNT + 1,
        '–' => ASCII_COUNT + 2,
        '—' => ASCII_COUNT + 3,
        '\u{00A0}' | '\t' => 0, // space
        '‘' | '’' => ('\'' as u32 - FIRST_ASCII) as usize,
        '“' | '”' => ('"' as u32 - FIRST_ASCII) as usize,
        '×' => ('x' as u32 - FIRST_ASCII) as usize,
        '…' => ('.' as u32 - FIRST_ASCII) as usize,
        _ => ('?' as u32 - FIRST_ASCII) as usize,
    }
}

struct RasterGlyph {
    face: usize,
    glyph_idx: usize,
    w: u32,
    h: u32,
    xoff: f32,
    yoff: f32,
    adv: f32,
    alpha: Vec<u8>,
}

struct FaceSpec {
    candidates: &'static [&'static str],
    weight: i32,
    height_px: i32,
}

fn face_spec(face: FontFace) -> FaceSpec {
    match face {
        FontFace::Ui => FaceSpec {
            candidates: &["Segoe UI", "Arial"],
            weight: 700, // FW_BOLD
            height_px: 32,
        },
        FontFace::Display => FaceSpec {
            candidates: &["Impact", "Arial Black", "Arial"],
            weight: 400, // FW_NORMAL
            height_px: 64,
        },
        FontFace::Mono => FaceSpec {
            candidates: &["Consolas", "Courier New"],
            weight: 700, // FW_BOLD
            height_px: 24,
        },
    }
}

fn pack_atlas(
    faces: &mut [FaceMetrics; FACE_COUNT],
    raster_glyphs: &[RasterGlyph],
) -> (u32, Vec<u8>, [f32; 2], u64) {
    // Pack tallest inked glyphs first for tight shelf utilization.
    let mut order: Vec<usize> = raster_glyphs
        .iter()
        .enumerate()
        .filter(|(_, g)| g.w > 0 && g.h > 0)
        .map(|(i, _)| i)
        .collect();
    order.sort_by(|&a, &b| {
        raster_glyphs[b]
            .h
            .cmp(&raster_glyphs[a].h)
            .then_with(|| raster_glyphs[b].w.cmp(&raster_glyphs[a].w))
    });

    // Initialize every glyph's metrics (non-inked glyphs like space keep w=h=0 and adv).
    for g in raster_glyphs {
        faces[g.face].glyphs[g.glyph_idx] = Glyph {
            u0: 0.0,
            v0: 0.0,
            u1: 0.0,
            v1: 0.0,
            w: g.w as f32,
            h: g.h as f32,
            xoff: g.xoff,
            yoff: g.yoff,
            adv: g.adv,
        };
    }

    let mut chosen_size = DEFAULT_ATLAS_SIZE;
    let mut placements: Vec<(usize, u32, u32)> = Vec::with_capacity(order.len());

    loop {
        placements.clear();
        // Reserve top band [0..WHITE_BLOCK_SIZE] x [0..WHITE_BLOCK_SIZE] for the solid white quad.
        let mut cursor_x = GLYPH_PAD;
        let mut cursor_y = WHITE_BLOCK_SIZE + GLYPH_PAD;
        let mut shelf_h = 0u32;
        let mut fits = true;

        for &rg_idx in &order {
            let g = &raster_glyphs[rg_idx];
            if g.w + GLYPH_PAD * 2 > chosen_size || g.h + GLYPH_PAD * 2 > chosen_size {
                fits = false;
                break;
            }
            if cursor_x + g.w + GLYPH_PAD > chosen_size {
                cursor_x = GLYPH_PAD;
                cursor_y += shelf_h + GLYPH_PAD;
                shelf_h = 0;
            }
            if cursor_y + g.h + GLYPH_PAD > chosen_size {
                fits = false;
                break;
            }
            placements.push((rg_idx, cursor_x, cursor_y));
            cursor_x += g.w + GLYPH_PAD;
            if g.h > shelf_h {
                shelf_h = g.h;
            }
        }

        if fits || chosen_size >= MAX_ATLAS_SIZE {
            break;
        }
        chosen_size *= 2;
    }

    // Initialize entire texture to white with alpha 0 so bilinear filtering never produces dark fringes.
    let pixel_count = (chosen_size as usize) * (chosen_size as usize);
    let mut rgba = vec![0u8; pixel_count * 4];
    for px in rgba.chunks_exact_mut(4) {
        px[0] = 255;
        px[1] = 255;
        px[2] = 255;
        px[3] = 0;
    }

    // Stamp solid opaque white 6x6 block at (0, 0).
    for y in 0..WHITE_BLOCK_SIZE {
        for x in 0..WHITE_BLOCK_SIZE {
            let o = ((y * chosen_size + x) as usize) * 4;
            rgba[o + 3] = 255;
        }
    }

    let inv_size = 1.0 / chosen_size as f32;
    let white_center = (WHITE_BLOCK_SIZE as f32 * 0.5) * inv_size;
    let white_uv = [white_center, white_center];

    let mut used_area = (WHITE_BLOCK_SIZE + GLYPH_PAD) as u64 * (WHITE_BLOCK_SIZE + GLYPH_PAD) as u64;

    for &(rg_idx, dst_x, dst_y) in &placements {
        let g = &raster_glyphs[rg_idx];
        let gw = g.w;
        let gh = g.h;
        for row in 0..gh {
            let src_start = (row * gw) as usize;
            let dst_row_base = ((dst_y + row) * chosen_size + dst_x) as usize;
            for col in 0..gw {
                let a = g.alpha[src_start + col as usize];
                let o = (dst_row_base + col as usize) * 4;
                rgba[o + 3] = a;
            }
        }
        used_area += (gw + GLYPH_PAD) as u64 * (gh + GLYPH_PAD) as u64;

        let slot = &mut faces[g.face].glyphs[g.glyph_idx];
        slot.u0 = dst_x as f32 * inv_size;
        slot.v0 = dst_y as f32 * inv_size;
        slot.u1 = (dst_x + gw) as f32 * inv_size;
        slot.v1 = (dst_y + gh) as f32 * inv_size;
    }

    (chosen_size, rgba, white_uv, used_area)
}

#[cfg(windows)]
mod win32_gdi {
    use super::*;
    use core::ffi::c_void;
    use core::ptr;

    type Hdc = *mut c_void;
    type Hwnd = *mut c_void;
    type Hfont = *mut c_void;
    type Hbitmap = *mut c_void;
    type Hgdiobj = *mut c_void;
    type ColorRef = u32;
    type Bool = i32;

    const DEFAULT_CHARSET: u32 = 1;
    const OUT_TT_PRECIS: u32 = 4;
    const CLIP_DEFAULT_PRECIS: u32 = 0;
    const ANTIALIASED_QUALITY: u32 = 4;
    const DEFAULT_PITCH_DONTCARE: u32 = 0;
    const TRANSPARENT: i32 = 1;
    const TA_LEFT_TOP_NOUPDATECP: u32 = 0;
    const BI_RGB: u32 = 0;
    const DIB_RGB_COLORS: u32 = 0;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Size {
        cx: i32,
        cy: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Abc {
        abc_a: i32,
        abc_b: u32,
        abc_c: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BitmapInfo {
        bmi_header: BitmapInfoHeader,
        bmi_colors: [u32; 1],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct TextMetricW {
        tm_height: i32,
        tm_ascent: i32,
        tm_descent: i32,
        tm_internal_leading: i32,
        tm_external_leading: i32,
        tm_ave_char_width: i32,
        tm_max_char_width: i32,
        tm_weight: i32,
        tm_overhang: i32,
        tm_digitized_aspect_x: i32,
        tm_digitized_aspect_y: i32,
        tm_first_char: u16,
        tm_last_char: u16,
        tm_default_char: u16,
        tm_break_char: u16,
        tm_italic: u8,
        tm_underlined: u8,
        tm_struck_out: u8,
        tm_pitch_and_family: u8,
        tm_char_set: u8,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetDC(hwnd: Hwnd) -> Hdc;
        fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
        fn DeleteDC(hdc: Hdc) -> Bool;
        fn CreateDIBSection(
            hdc: Hdc,
            pbmi: *const BitmapInfo,
            usage: u32,
            ppv_bits: *mut *mut c_void,
            h_section: *mut c_void,
            offset: u32,
        ) -> Hbitmap;
        fn CreateFontW(
            c_height: i32,
            c_width: i32,
            c_escapement: i32,
            c_orientation: i32,
            c_weight: i32,
            b_italic: u32,
            b_underline: u32,
            b_strike_out: u32,
            i_char_set: u32,
            i_out_precision: u32,
            i_clip_precision: u32,
            i_quality: u32,
            i_pitch_and_family: u32,
            psz_face_name: *const u16,
        ) -> Hfont;
        fn SelectObject(hdc: Hdc, h: Hgdiobj) -> Hgdiobj;
        fn DeleteObject(ho: Hgdiobj) -> Bool;
        fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
        fn SetBkColor(hdc: Hdc, color: ColorRef) -> ColorRef;
        fn SetTextColor(hdc: Hdc, color: ColorRef) -> ColorRef;
        fn SetTextAlign(hdc: Hdc, align: u32) -> u32;
        fn TextOutW(hdc: Hdc, x: i32, y: i32, lp_string: *const u16, c: i32) -> Bool;
        fn GetTextMetricsW(hdc: Hdc, lptm: *mut TextMetricW) -> Bool;
        fn GetTextFaceW(hdc: Hdc, c: i32, lp_name: *mut u16) -> i32;
        fn GetCharABCWidthsW(hdc: Hdc, w_first: u32, w_last: u32, lp_abc: *mut Abc) -> Bool;
        fn GetTextExtentPoint32W(hdc: Hdc, lp_string: *const u16, c: i32, psizl: *mut Size) -> Bool;
        fn GdiFlush() -> Bool;
    }

    struct ScreenDc(Hdc);
    impl Drop for ScreenDc {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    ReleaseDC(ptr::null_mut(), self.0);
                }
            }
        }
    }

    struct MemDc(Hdc);
    impl Drop for MemDc {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    DeleteDC(self.0);
                }
            }
        }
    }

    struct DibSurface {
        dc: Hdc,
        bmp: Hbitmap,
        old_bmp: Hgdiobj,
        bits: *mut u8,
        width: usize,
        height: usize,
    }

    impl DibSurface {
        fn new(dc: Hdc, width: usize, height: usize) -> Option<Self> {
            let bmi = BitmapInfo {
                bmi_header: BitmapInfoHeader {
                    bi_size: core::mem::size_of::<BitmapInfoHeader>() as u32,
                    bi_width: width as i32,
                    bi_height: -(height as i32), // top-down DIB
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: BI_RGB,
                    bi_size_image: 0,
                    bi_x_pels_per_meter: 0,
                    bi_y_pels_per_meter: 0,
                    bi_clr_used: 0,
                    bi_clr_important: 0,
                },
                bmi_colors: [0],
            };
            let mut bits: *mut c_void = ptr::null_mut();
            let bmp = unsafe { CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0) };
            if bmp.is_null() || bits.is_null() {
                if !bmp.is_null() {
                    unsafe {
                        DeleteObject(bmp);
                    }
                }
                return None;
            }
            let old_bmp = unsafe { SelectObject(dc, bmp) };
            if old_bmp.is_null() {
                unsafe {
                    DeleteObject(bmp);
                }
                return None;
            }
            Some(Self {
                dc,
                bmp,
                old_bmp,
                bits: bits.cast::<u8>(),
                width,
                height,
            })
        }

        fn clear(&mut self) {
            let len = self.width * self.height * 4;
            unsafe {
                ptr::write_bytes(self.bits, 0, len);
            }
        }

        fn pixels(&self) -> &[u8] {
            unsafe { core::slice::from_raw_parts(self.bits, self.width * self.height * 4) }
        }
    }

    impl Drop for DibSurface {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.old_bmp);
                DeleteObject(self.bmp);
            }
        }
    }

    struct SelectedFont {
        dc: Hdc,
        font: Hfont,
        old_font: Hgdiobj,
    }

    impl SelectedFont {
        fn select(dc: Hdc, font: Hfont) -> Option<Self> {
            let old_font = unsafe { SelectObject(dc, font) };
            if old_font.is_null() {
                unsafe {
                    DeleteObject(font);
                }
                return None;
            }
            Some(Self { dc, font, old_font })
        }
    }

    impl Drop for SelectedFont {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.old_font);
                DeleteObject(self.font);
            }
        }
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(core::iter::once(0)).collect()
    }

    fn active_face_name(dc: Hdc) -> String {
        let mut buf = [0u16; 64];
        let n = unsafe { GetTextFaceW(dc, buf.len() as i32, buf.as_mut_ptr()) };
        if n <= 0 {
            return String::new();
        }
        let end = buf[..(n as usize).min(buf.len())]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or((n as usize).min(buf.len()));
        String::from_utf16_lossy(&buf[..end])
    }

    fn create_best_font(dc: Hdc, spec: &FaceSpec) -> Option<(SelectedFont, String)> {
        let last_idx = spec.candidates.len() - 1;
        for (i, &candidate) in spec.candidates.iter().enumerate() {
            let wide = to_wide_null(candidate);
            let font = unsafe {
                CreateFontW(
                    -spec.height_px,
                    0,
                    0,
                    0,
                    spec.weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_TT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    ANTIALIASED_QUALITY,
                    DEFAULT_PITCH_DONTCARE,
                    wide.as_ptr(),
                )
            };
            if font.is_null() {
                continue;
            }
            let Some(selected) = SelectedFont::select(dc, font) else {
                continue;
            };
            let actual = active_face_name(dc);
            if i == last_idx || actual.eq_ignore_ascii_case(candidate) {
                return Some((selected, actual));
            }
            // Drop restores previous font and deletes the mismatched candidate.
        }
        None
    }

    #[inline]
    fn boost_alpha(raw: u8) -> u8 {
        if raw == 0 {
            0
        } else {
            ((raw as f32 / 255.0).powf(0.88) * 255.0)
                .round()
                .clamp(1.0, 255.0) as u8
        }
    }

    pub(super) fn rasterize_all_faces() -> Option<([FaceMetrics; FACE_COUNT], Vec<RasterGlyph>)> {
        let screen_dc = ScreenDc(unsafe { GetDC(ptr::null_mut()) });
        if screen_dc.0.is_null() {
            return None;
        }
        let mem_dc = MemDc(unsafe { CreateCompatibleDC(screen_dc.0) });
        if mem_dc.0.is_null() {
            return None;
        }

        unsafe {
            SetBkMode(mem_dc.0, TRANSPARENT);
            SetBkColor(mem_dc.0, 0x0000_0000);
            SetTextColor(mem_dc.0, 0x00FF_FFFF);
            SetTextAlign(mem_dc.0, TA_LEFT_TOP_NOUPDATECP);
        }

        let mut faces = [
            FaceMetrics::empty(),
            FaceMetrics::empty(),
            FaceMetrics::empty(),
        ];
        let mut out = Vec::with_capacity(FACE_COUNT * GLYPHS_PER_FACE);

        // Reuse one generous top-down 32bpp scratch DIB across all three faces.
        // Stored in Option so any resize drops (deselects) the old DIB before selecting the new one.
        let mut dib_slot = Some(DibSurface::new(mem_dc.0, 320, 224)?);

        for face in FontFace::ALL {
            let spec = face_spec(face);
            let (_selected_font, resolved_name) = create_best_font(mem_dc.0, &spec)?;

            let mut tm = TextMetricW::default();
            if unsafe { GetTextMetricsW(mem_dc.0, &mut tm) } == 0 || tm.tm_height <= 0 {
                return None;
            }

            // Grow scratch surface if an unusually large fallback font reports bigger metrics.
            let need_w = (tm.tm_max_char_width.max(spec.height_px) * 3 + 128) as usize;
            let need_h = (tm.tm_height * 2 + 64) as usize;
            let cur_w = dib_slot.as_ref()?.width;
            let cur_h = dib_slot.as_ref()?.height;
            if need_w > cur_w || need_h > cur_h {
                drop(dib_slot.take());
                dib_slot = Some(DibSurface::new(
                    mem_dc.0,
                    need_w.max(cur_w),
                    need_h.max(cur_h),
                )?);
            }
            let dib = dib_slot.as_mut()?;

            let face_idx = face.index();
            faces[face_idx].line_height = tm.tm_height as f32;
            #[cfg(test)]
            {
                faces[face_idx].face_name = resolved_name;
                faces[face_idx].baked_px = spec.height_px;
            }
            #[cfg(not(test))]
            let _ = resolved_name;

            // Generous origin padding keeps negative A/C overhangs (Impact A/J/T/V/W/Y) inside the DIB.
            let draw_x = ((dib.width / 4) as i32).max(48);
            let draw_y = 32i32;

            for glyph_idx in 0..GLYPHS_PER_FACE {
                let ch = glyph_index_to_char(glyph_idx);
                let mut utf16 = [0u16; 2];
                let encoded = ch.encode_utf16(&mut utf16);
                let code_u32 = ch as u32;

                let mut abc = Abc::default();
                let adv_i32 = if encoded.len() == 1
                    && unsafe { GetCharABCWidthsW(mem_dc.0, code_u32, code_u32, &mut abc) } != 0
                {
                    abc.abc_a + abc.abc_b as i32 + abc.abc_c
                } else {
                    let mut sz = Size::default();
                    if unsafe {
                        GetTextExtentPoint32W(
                            mem_dc.0,
                            encoded.as_ptr(),
                            encoded.len() as i32,
                            &mut sz,
                        )
                    } != 0
                    {
                        sz.cx
                    } else {
                        tm.tm_ave_char_width.max(1)
                    }
                };
                let adv = adv_i32.max(1) as f32;

                if ch == ' ' {
                    out.push(RasterGlyph {
                        face: face_idx,
                        glyph_idx,
                        w: 0,
                        h: 0,
                        xoff: 0.0,
                        yoff: 0.0,
                        adv,
                        alpha: Vec::new(),
                    });
                    continue;
                }

                dib.clear();
                unsafe {
                    TextOutW(
                        mem_dc.0,
                        draw_x,
                        draw_y,
                        encoded.as_ptr(),
                        encoded.len() as i32,
                    );
                    GdiFlush();
                }

                let buf = dib.pixels();
                let sw = dib.width;
                let sh = dib.height;

                let mut min_x = sw;
                let mut min_y = sh;
                let mut max_x = 0usize;
                let mut max_y = 0usize;
                let mut found = false;

                for y in 0..sh {
                    let row_off = y * sw * 4;
                    for x in 0..sw {
                        let o = row_off + x * 4;
                        let cov = buf[o].max(buf[o + 1]).max(buf[o + 2]);
                        if cov != 0 {
                            if x < min_x {
                                min_x = x;
                            }
                            if x > max_x {
                                max_x = x;
                            }
                            if y < min_y {
                                min_y = y;
                            }
                            if y > max_y {
                                max_y = y;
                            }
                            found = true;
                        }
                    }
                }

                if !found {
                    // For extra punctuation not present in a font, map later to ASCII substitute.
                    out.push(RasterGlyph {
                        face: face_idx,
                        glyph_idx,
                        w: 0,
                        h: 0,
                        xoff: 0.0,
                        yoff: 0.0,
                        adv,
                        alpha: Vec::new(),
                    });
                    continue;
                }

                let gw = (max_x - min_x + 1) as u32;
                let gh = (max_y - min_y + 1) as u32;
                let mut alpha = Vec::with_capacity((gw * gh) as usize);
                for y in min_y..=max_y {
                    let row_off = y * sw * 4;
                    for x in min_x..=max_x {
                        let o = row_off + x * 4;
                        let cov = buf[o].max(buf[o + 1]).max(buf[o + 2]);
                        alpha.push(boost_alpha(cov));
                    }
                }

                out.push(RasterGlyph {
                    face: face_idx,
                    glyph_idx,
                    w: gw,
                    h: gh,
                    xoff: min_x as f32 - draw_x as f32,
                    yoff: min_y as f32 - draw_y as f32,
                    adv,
                    alpha,
                });
            }
        }

        // Fill any missing extra Unicode glyphs from clean ASCII equivalents of the same face.
        let base_count = out.len();
        for i in 0..base_count {
            if out[i].w == 0 && out[i].h == 0 && out[i].glyph_idx >= ASCII_COUNT {
                let fallback_ch = match EXTRA_CHARS[out[i].glyph_idx - ASCII_COUNT] {
                    '·' | '•' => '.',
                    '–' | '—' => '-',
                    _ => '?',
                };
                let sub_idx = (fallback_ch as u32 - FIRST_ASCII) as usize;
                let face_base = out[i].face * GLYPHS_PER_FACE;
                let src_idx = face_base + sub_idx;
                let (w, h, xoff, yoff, adv, alpha) = {
                    let src = &out[src_idx];
                    (src.w, src.h, src.xoff, src.yoff, src.adv, src.alpha.clone())
                };
                if w > 0 && h > 0 {
                    let dst = &mut out[i];
                    dst.w = w;
                    dst.h = h;
                    dst.xoff = xoff;
                    dst.yoff = yoff;
                    dst.adv = adv;
                    dst.alpha = alpha;
                }
            }
        }

        Some((faces, out))
    }
}

mod fallback {
    use super::*;

    // Compact 5x7 monochrome bitmap font for ASCII 32..=126 (7 rows per glyph, low 5 bits left-to-right).
    const FONT_5X7: [[u8; 7]; ASCII_COUNT] = [
        [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // ' '
        [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04], // '!'
        [0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00], // '"'
        [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A], // '#'
        [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04], // '$'
        [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03], // '%'
        [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D], // '&'
        [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00], // '\''
        [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02], // '('
        [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08], // ')'
        [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00], // '*'
        [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00], // '+'
        [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08], // ','
        [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00], // '-'
        [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C], // '.'
        [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10], // '/'
        [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E], // '0'
        [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E], // '1'
        [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F], // '2'
        [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E], // '3'
        [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02], // '4'
        [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E], // '5'
        [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E], // '6'
        [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08], // '7'
        [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E], // '8'
        [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C], // '9'
        [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00], // ':'
        [0x00, 0x0C, 0x0C, 0x00, 0x04, 0x04, 0x08], // ';'
        [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02], // '<'
        [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00], // '='
        [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08], // '>'
        [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04], // '?'
        [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E], // '@'
        [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // 'A'
        [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E], // 'B'
        [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E], // 'C'
        [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C], // 'D'
        [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F], // 'E'
        [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10], // 'F'
        [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F], // 'G'
        [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // 'H'
        [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // 'I'
        [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C], // 'J'
        [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11], // 'K'
        [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F], // 'L'
        [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11], // 'M'
        [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11], // 'N'
        [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // 'O'
        [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10], // 'P'
        [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D], // 'Q'
        [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11], // 'R'
        [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E], // 'S'
        [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // 'T'
        [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // 'U'
        [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04], // 'V'
        [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11], // 'W'
        [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11], // 'X'
        [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04], // 'Y'
        [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F], // 'Z'
        [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E], // '['
        [0x10, 0x10, 0x08, 0x04, 0x02, 0x01, 0x01], // '\\'
        [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E], // ']'
        [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00], // '^'
        [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F], // '_'
        [0x08, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00], // '`'
        [0x00, 0x00, 0x0E, 0x01, 0x0F, 0x11, 0x0F], // 'a'
        [0x10, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x1E], // 'b'
        [0x00, 0x00, 0x0E, 0x10, 0x10, 0x11, 0x0E], // 'c'
        [0x01, 0x01, 0x0F, 0x11, 0x11, 0x11, 0x0F], // 'd'
        [0x00, 0x00, 0x0E, 0x11, 0x1F, 0x10, 0x0E], // 'e'
        [0x06, 0x09, 0x08, 0x1C, 0x08, 0x08, 0x08], // 'f'
        [0x00, 0x0F, 0x11, 0x11, 0x0F, 0x01, 0x0E], // 'g'
        [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x11], // 'h'
        [0x04, 0x00, 0x0C, 0x04, 0x04, 0x04, 0x0E], // 'i'
        [0x02, 0x00, 0x06, 0x02, 0x02, 0x12, 0x0C], // 'j'
        [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12], // 'k'
        [0x0C, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // 'l'
        [0x00, 0x00, 0x1A, 0x15, 0x15, 0x11, 0x11], // 'm'
        [0x00, 0x00, 0x16, 0x19, 0x11, 0x11, 0x11], // 'n'
        [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E], // 'o'
        [0x00, 0x00, 0x1E, 0x11, 0x1E, 0x10, 0x10], // 'p'
        [0x00, 0x00, 0x0F, 0x11, 0x0F, 0x01, 0x01], // 'q'
        [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10], // 'r'
        [0x00, 0x00, 0x0F, 0x10, 0x0E, 0x01, 0x1E], // 's'
        [0x08, 0x08, 0x1C, 0x08, 0x08, 0x09, 0x06], // 't'
        [0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0D], // 'u'
        [0x00, 0x00, 0x11, 0x11, 0x11, 0x0A, 0x04], // 'v'
        [0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0A], // 'w'
        [0x00, 0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11], // 'x'
        [0x00, 0x00, 0x11, 0x11, 0x0F, 0x01, 0x0E], // 'y'
        [0x00, 0x00, 0x1F, 0x02, 0x04, 0x08, 0x1F], // 'z'
        [0x02, 0x04, 0x04, 0x08, 0x04, 0x04, 0x02], // '{'
        [0x04, 0x04, 0x04, 0x00, 0x04, 0x04, 0x04], // '|'
        [0x08, 0x04, 0x04, 0x02, 0x04, 0x04, 0x08], // '}'
        [0x00, 0x00, 0x08, 0x15, 0x02, 0x00, 0x00], // '~'
    ];

    pub(super) fn rasterize_all_faces() -> ([FaceMetrics; FACE_COUNT], Vec<RasterGlyph>) {
        let mut faces = [
            FaceMetrics::empty(),
            FaceMetrics::empty(),
            FaceMetrics::empty(),
        ];
        let mut out = Vec::with_capacity(FACE_COUNT * GLYPHS_PER_FACE);

        for face in FontFace::ALL {
            let scale: u32 = match face {
                FontFace::Ui => 4,
                FontFace::Display => 7,
                FontFace::Mono => 3,
            };
            let face_idx = face.index();
            let line_h = (8 * scale) as f32;
            faces[face_idx].line_height = line_h;
            #[cfg(test)]
            {
                faces[face_idx].face_name = "builtin-5x7-fallback".to_string();
                faces[face_idx].baked_px = (7 * scale) as i32;
            }

            let gw = 5 * scale;
            let gh = 7 * scale;
            let adv = (6 * scale) as f32;

            for glyph_idx in 0..GLYPHS_PER_FACE {
                let ch = glyph_index_to_char(glyph_idx);
                if ch == ' ' {
                    out.push(RasterGlyph {
                        face: face_idx,
                        glyph_idx,
                        w: 0,
                        h: 0,
                        xoff: 0.0,
                        yoff: 0.0,
                        adv,
                        alpha: Vec::new(),
                    });
                    continue;
                }

                let rows = match ch {
                    '·' => [0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00],
                    '•' => [0x00, 0x00, 0x0E, 0x0E, 0x0E, 0x00, 0x00],
                    '–' => [0x00, 0x00, 0x00, 0x0E, 0x00, 0x00, 0x00],
                    '—' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
                    _ => {
                        let code = ch as u32;
                        if (FIRST_ASCII..=LAST_ASCII).contains(&code) {
                            FONT_5X7[(code - FIRST_ASCII) as usize]
                        } else {
                            FONT_5X7[('?' as u32 - FIRST_ASCII) as usize]
                        }
                    }
                };

                let mut alpha = vec![0u8; (gw * gh) as usize];
                for ry in 0..7u32 {
                    let bits = rows[ry as usize];
                    for rx in 0..5u32 {
                        if ((bits >> (4 - rx)) & 1) != 0 {
                            for sy in 0..scale {
                                let dst_y = ry * scale + sy;
                                for sx in 0..scale {
                                    let dst_x = rx * scale + sx;
                                    alpha[(dst_y * gw + dst_x) as usize] = 255;
                                }
                            }
                        }
                    }
                }

                out.push(RasterGlyph {
                    face: face_idx,
                    glyph_idx,
                    w: gw,
                    h: gh,
                    xoff: 0.0,
                    yoff: (scale / 2) as f32,
                    adv,
                    alpha,
                });
            }
        }

        (faces, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph_has_ink(atlas: &FontAtlas, g: Glyph) -> bool {
        if g.w <= 0.0 || g.h <= 0.0 {
            return false;
        }
        let s = atlas.size as f32;
        let x0 = (g.u0 * s).round() as u32;
        let y0 = (g.v0 * s).round() as u32;
        let x1 = (g.u1 * s).round() as u32;
        let y1 = (g.v1 * s).round() as u32;
        for y in y0..y1 {
            for x in x0..x1 {
                let o = ((y * atlas.size + x) as usize) * 4;
                if atlas.rgba[o + 3] > 0 {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn builds_clean_atlas_and_validates_invariants() {
        let atlas = FontAtlas::build();
        let size = atlas.size;
        assert!(size == 1024 || size == 2048);
        assert_eq!(atlas.rgba.len(), (size as usize) * (size as usize) * 4);

        let fill_pct = atlas.used_area as f64 / (size as f64 * size as f64) * 100.0;
        println!(
            "FontAtlas size={}x{}, fill={:.2}% ({} / {} px)",
            size,
            size,
            fill_pct,
            atlas.used_area,
            size as u64 * size as u64
        );
        for face in FontFace::ALL {
            let m = &atlas.faces[face.index()];
            println!(
                "  {:?}: face='{}', baked_px={}px, line_height={:.1}px",
                face, m.face_name, m.baked_px, m.line_height
            );
        }

        // Verify white_uv lands inside the opaque white block.
        let wx = (atlas.white_uv[0] * size as f32) as u32;
        let wy = (atlas.white_uv[1] * size as f32) as u32;
        let wo = ((wy * size + wx) as usize) * 4;
        assert_eq!(&atlas.rgba[wo..wo + 4], &[255, 255, 255, 255]);

        // Verify RGB is always 255 (straight white alpha mask, no dark fringes).
        for px in atlas.rgba.chunks_exact(4) {
            assert_eq!(px[0], 255);
            assert_eq!(px[1], 255);
            assert_eq!(px[2], 255);
        }

        // Verify all 3 faces have non-zero ink on A, 0, g, W and valid UVs across ASCII + extras.
        for face in FontFace::ALL {
            assert!(atlas.line_height(face) > 0.0);

            for ch in ['A', '0', 'g', 'W'] {
                let g = atlas.glyph(face, ch);
                assert!(glyph_has_ink(&atlas, g), "missing ink for {face:?} '{ch}'");
            }

            for code in FIRST_ASCII..=LAST_ASCII {
                let ch = char::from_u32(code).unwrap();
                let g = atlas.glyph(face, ch);
                assert!(g.u0 >= 0.0 && g.u0 <= 1.0, "{face:?} '{ch}' u0={}", g.u0);
                assert!(g.v0 >= 0.0 && g.v0 <= 1.0, "{face:?} '{ch}' v0={}", g.v0);
                assert!(g.u1 >= 0.0 && g.u1 <= 1.0, "{face:?} '{ch}' u1={}", g.u1);
                assert!(g.v1 >= 0.0 && g.v1 <= 1.0, "{face:?} '{ch}' v1={}", g.v1);
                assert!(g.u1 >= g.u0 && g.v1 >= g.v0);
                assert!(g.adv > 0.0, "{face:?} '{ch}' adv={}", g.adv);
            }

            for ch in ['·', '•', '–', '—', 'é', '\u{1F600}'] {
                let g = atlas.glyph(face, ch);
                assert!(g.u0 >= 0.0 && g.u1 <= 1.0 && g.v0 >= 0.0 && g.v1 <= 1.0);
                assert!(g.adv > 0.0);
            }

            // Verify measure is positive and strictly monotonic.
            assert_eq!(atlas.measure(face, "", 24.0), 0.0);
            let m1 = atlas.measure(face, "A", 24.0);
            let m2 = atlas.measure(face, "AB", 24.0);
            let m3 = atlas.measure(face, "ABC", 24.0);
            assert!(m1 > 0.0 && m2 > m1 && m3 > m2, "{face:?}: {m1}, {m2}, {m3}");

            let m_big = atlas.measure(face, "ROAD THRASH", 48.0);
            let m_small = atlas.measure(face, "ROAD THRASH", 24.0);
            assert!((m_big - m_small * 2.0).abs() < 1e-3);
        }

        // Verify all 3 faces fit inside the requested 1024x1024 atlas.
        assert_eq!(size, 1024, "expected atlas to fit inside 1024x1024");
    }
}
