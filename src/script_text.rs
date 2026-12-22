//! Small shaped-text rasterizer for Indic track metadata.
//!
//! egui's default glyph layout is intentionally lightweight. Rendering Bengali and
//! Devanagari through a shaping engine before rasterizing their glyphs preserves the
//! conjuncts and reordered vowel marks that a character-by-character layout can miss.

use ab_glyph::{point, Font, FontArc, GlyphId, OutlinedGlyph, PxScale, ScaleFont};
use eframe::egui::{self, Color32, Pos2, Rect, TextureHandle, Vec2};
use rustybuzz::{Face, UnicodeBuffer};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use unicode_segmentation::UnicodeSegmentation;

const BENGALI_FONT: &[u8] = include_bytes!("../assets/fonts/NotoSansBengali.ttf");
const DEVANAGARI_FONT: &[u8] = include_bytes!("../assets/fonts/NotoSansDevanagari.ttf");
const ELLIPSIS: &str = "…";
const MAX_CACHED_TEXTURES: usize = 1_024;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum RunScript {
    Bengali,
    Devanagari,
    Latin,
}

#[derive(Clone, Copy)]
struct TextRun<'a> {
    script: RunScript,
    text: &'a str,
}

struct GlyphPlacement {
    script: RunScript,
    id: u16,
    x: f32,
    y_offset: f32,
}

struct ShapedLine {
    glyphs: Vec<GlyphPlacement>,
    advance: f32,
    ascent: f32,
    descent: f32,
}

struct CacheKey {
    text: String,
    font_size_px: u32,
    max_width_px: u32,
}

impl PartialEq for CacheKey {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
            && self.font_size_px == other.font_size_px
            && self.max_width_px == other.max_width_px
    }
}

impl Eq for CacheKey {}

impl Hash for CacheKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.text.hash(state);
        self.font_size_px.hash(state);
        self.max_width_px.hash(state);
    }
}

struct CachedTexture {
    texture: TextureHandle,
    size_px: [usize; 2],
}

/// Per-window texture cache for read-only Bengali and Devanagari labels.
pub struct ScriptTextCache {
    bengali_font: FontArc,
    devanagari_font: FontArc,
    textures: HashMap<CacheKey, CachedTexture>,
    next_texture_id: u64,
}

impl ScriptTextCache {
    pub fn new() -> Self {
        Self {
            bengali_font: FontArc::try_from_slice(BENGALI_FONT)
                .expect("embedded Noto Sans Bengali font must be valid"),
            devanagari_font: FontArc::try_from_slice(DEVANAGARI_FONT)
                .expect("embedded Noto Sans Devanagari font must be valid"),
            textures: HashMap::new(),
            next_texture_id: 0,
        }
    }

    /// Draw an Indic label in the normal UI flow. Returns false for text that should use egui's
    /// standard renderer (including text without Bengali or Devanagari characters).
    pub fn label(
        &mut self,
        ui: &mut egui::Ui,
        text: &str,
        font_size: f32,
        color: Color32,
        max_width: f32,
    ) -> bool {
        let Some((texture, size)) = self.prepare(
            ui.ctx(),
            text,
            font_size,
            max_width,
        ) else {
            return false;
        };

        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        paint_texture(ui, &texture, rect, color);
        true
    }

    /// Draw an Indic label aligned to the left and vertically centered at `position`.
    pub fn paint_left_center(
        &mut self,
        ui: &egui::Ui,
        text: &str,
        font_size: f32,
        color: Color32,
        position: Pos2,
        max_width: f32,
    ) -> bool {
        let Some((texture, size)) = self.prepare(
            ui.ctx(),
            text,
            font_size,
            max_width,
        ) else {
            return false;
        };

        let rect = Rect::from_min_size(
            Pos2::new(position.x, position.y - size.y * 0.5),
            size,
        );
        paint_texture(ui, &texture, rect, color);
        true
    }

    fn prepare(
        &mut self,
        ctx: &egui::Context,
        text: &str,
        font_size: f32,
        max_width: f32,
    ) -> Option<(TextureHandle, Vec2)> {
        if !contains_indic(text) {
            return None;
        }

        let pixels_per_point = ctx.pixels_per_point().max(0.5);
        let font_size_px = (font_size.max(1.0) * pixels_per_point)
            .round()
            .clamp(1.0, 256.0);
        let max_width_px = (max_width.max(1.0) * pixels_per_point)
            .round()
            .clamp(1.0, 4_096.0) as u32;
        let key = CacheKey {
            text: text.to_owned(),
            font_size_px: font_size_px as u32,
            max_width_px,
        };

        if let Some(cached) = self.textures.get(&key) {
            return Some((
                cached.texture.clone(),
                Vec2::new(
                    cached.size_px[0] as f32 / pixels_per_point,
                    cached.size_px[1] as f32 / pixels_per_point,
                ),
            ));
        }

        let (display_text, shaped) = self.fit_to_width(
            text,
            font_size_px,
            max_width_px as f32,
        )?;
        if display_text.is_empty() {
            return None;
        }

        let image = self.rasterize(&shaped, font_size_px)?;
        let size_px = image.size;

        if self.textures.len() >= MAX_CACHED_TEXTURES {
            self.textures.clear();
        }

        let texture = ctx.load_texture(
            format!("aurora-indic-text-{}", self.next_texture_id),
            image,
            egui::TextureOptions::LINEAR,
        );
        self.next_texture_id = self.next_texture_id.wrapping_add(1);
        self.textures.insert(
            key,
            CachedTexture {
                texture: texture.clone(),
                size_px,
            },
        );

        Some((
            texture,
            Vec2::new(
                size_px[0] as f32 / pixels_per_point,
                size_px[1] as f32 / pixels_per_point,
            ),
        ))
    }

    fn fit_to_width(
        &self,
        text: &str,
        font_size_px: f32,
        max_width_px: f32,
    ) -> Option<(String, ShapedLine)> {
        let full = self.shape_line(text, font_size_px)?;
        let safe_width = (max_width_px - 2.0).max(0.0);
        if full.advance <= safe_width {
            return Some((text.to_owned(), full));
        }

        let mut prefix = String::new();
        let mut best = None;
        for grapheme in text.graphemes(true) {
            let mut candidate = prefix.clone();
            candidate.push_str(grapheme);
            candidate.push_str(ELLIPSIS);
            let shaped = self.shape_line(&candidate, font_size_px)?;
            if shaped.advance > safe_width {
                break;
            }
            prefix.push_str(grapheme);
            best = Some((candidate, shaped));
        }

        if let Some(best) = best {
            return Some(best);
        }

        let ellipsis = self.shape_line(ELLIPSIS, font_size_px)?;
        if ellipsis.advance <= safe_width {
            Some((ELLIPSIS.to_owned(), ellipsis))
        } else {
            Some((String::new(), ellipsis))
        }
    }

    fn shape_line(&self, text: &str, font_size_px: f32) -> Option<ShapedLine> {
        if text.is_empty() {
            return None;
        }

        let mut shaped_line = ShapedLine {
            glyphs: Vec::new(),
            advance: 0.0,
            ascent: 0.0,
            descent: 0.0,
        };
        let mut pen_x = 0.0;

        for run in script_runs(text) {
            let (font_bytes, font) = self.font_for(run.script);
            let face = Face::from_slice(font_bytes, 0)?;
            let font_height = font.height_unscaled();
            if font_height <= 0.0 {
                return None;
            }
            let scale = font_size_px / font_height;
            let scaled_font = font.as_scaled(PxScale::from(font_size_px));
            shaped_line.ascent = shaped_line.ascent.max(scaled_font.ascent());
            shaped_line.descent = shaped_line.descent.min(scaled_font.descent());

            for character in run.text.chars() {
                if !is_default_ignorable(character)
                    && face.glyph_index(character).is_none()
                {
                    // Keep unsupported symbols and emoji on egui's regular renderer instead of
                    // replacing them with an empty glyph in a script-font texture.
                    return None;
                }
            }

            let mut buffer = UnicodeBuffer::new();
            buffer.push_str(run.text);
            buffer.guess_segment_properties();
            let glyph_buffer = rustybuzz::shape(&face, &[], buffer);

            for (info, position) in glyph_buffer
                .glyph_infos()
                .iter()
                .zip(glyph_buffer.glyph_positions())
            {
                let id = u16::try_from(info.glyph_id).ok()?;
                shaped_line.glyphs.push(GlyphPlacement {
                    script: run.script,
                    id,
                    x: pen_x + position.x_offset as f32 * scale,
                    y_offset: position.y_offset as f32 * scale,
                });
                pen_x += position.x_advance as f32 * scale;
            }
        }

        shaped_line.advance = pen_x.max(0.0);
        Some(shaped_line)
    }

    fn rasterize(&self, shaped: &ShapedLine, font_size_px: f32) -> Option<egui::ColorImage> {
        let baseline = shaped.ascent.ceil();
        let mut outlines: Vec<OutlinedGlyph> = Vec::new();
        let mut min_x = 0.0_f32;
        let mut max_x = shaped.advance;
        let mut min_y = -shaped.ascent;
        let mut max_y = -shaped.descent;

        for glyph in &shaped.glyphs {
            let (_, font) = self.font_for(glyph.script);
            let positioned = GlyphId(glyph.id).with_scale_and_position(
                PxScale::from(font_size_px),
                point(glyph.x, baseline - glyph.y_offset),
            );
            if let Some(outline) = font.outline_glyph(positioned) {
                let bounds = outline.px_bounds();
                min_x = min_x.min(bounds.min.x);
                max_x = max_x.max(bounds.max.x);
                min_y = min_y.min(bounds.min.y);
                max_y = max_y.max(bounds.max.y);
                outlines.push(outline);
            }
        }

        let left = min_x.floor();
        let top = min_y.floor();
        let width = (max_x.ceil() - left + 2.0).clamp(1.0, 4_096.0) as usize;
        let height = (max_y.ceil() - top + 2.0).clamp(1.0, 512.0) as usize;
        let mut image = egui::ColorImage::new(
            [width, height],
            vec![Color32::TRANSPARENT; width * height],
        );

        for outline in outlines {
            let bounds = outline.px_bounds();
            let glyph_left = bounds.min.x.floor() - left + 1.0;
            let glyph_top = bounds.min.y.floor() - top + 1.0;
            outline.draw(|x, y, coverage| {
                let pixel_x = glyph_left as usize + x as usize;
                let pixel_y = glyph_top as usize + y as usize;
                if pixel_x >= image.size[0] || pixel_y >= image.size[1] {
                    return;
                }

                let index = pixel_y * image.size[0] + pixel_x;
                let alpha = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
                let previous = image.pixels[index].a();
                let combined = alpha.saturating_add(
                    ((u16::from(previous) * u16::from(255 - alpha)) / 255) as u8,
                );
                image.pixels[index] = Color32::from_rgba_unmultiplied(
                    255,
                    255,
                    255,
                    combined,
                );
            });
        }

        Some(image)
    }

    fn font_for(&self, script: RunScript) -> (&'static [u8], &FontArc) {
        match script {
            RunScript::Devanagari => (DEVANAGARI_FONT, &self.devanagari_font),
            RunScript::Bengali | RunScript::Latin => (BENGALI_FONT, &self.bengali_font),
        }
    }
}

fn paint_texture(ui: &egui::Ui, texture: &TextureHandle, rect: Rect, tint: Color32) {
    ui.painter().image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        tint,
    );
}

fn contains_indic(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(character as u32, 0x0900..=0x097F | 0x0980..=0x09FF)
    })
}

fn script_runs(text: &str) -> Vec<TextRun<'_>> {
    let default_script = text
        .graphemes(true)
        .find_map(script_for_grapheme)
        .unwrap_or(RunScript::Bengali);
    let mut current_script = default_script;
    let mut run_start = 0;
    let mut runs = Vec::new();

    for (start, grapheme) in text.grapheme_indices(true) {
        let script = script_for_grapheme(grapheme).unwrap_or(current_script);
        if script != current_script {
            if run_start < start {
                runs.push(TextRun {
                    script: current_script,
                    text: &text[run_start..start],
                });
            }
            current_script = script;
            run_start = start;
        }
    }

    if run_start < text.len() {
        runs.push(TextRun {
            script: current_script,
            text: &text[run_start..],
        });
    }

    runs
}

fn script_for_grapheme(grapheme: &str) -> Option<RunScript> {
    grapheme.chars().find_map(|character| {
        let codepoint = character as u32;
        if (0x0980..=0x09FF).contains(&codepoint) {
            Some(RunScript::Bengali)
        } else if (0x0900..=0x097F).contains(&codepoint) {
            Some(RunScript::Devanagari)
        } else if is_latin(character) {
            Some(RunScript::Latin)
        } else {
            None
        }
    })
}

fn is_latin(character: char) -> bool {
    character.is_ascii_alphabetic()
        || matches!(
            character as u32,
            0x00C0..=0x02AF | 0x1E00..=0x1EFF
        )
}

fn is_default_ignorable(character: char) -> bool {
    matches!(
        character as u32,
        0x200C..=0x200F | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_bengali_and_devanagari_with_the_embedded_fonts() {
        let cache = ScriptTextCache::new();
        let bengali = cache.shape_line("বাংলা গান", 20.0).unwrap();
        let devanagari = cache.shape_line("हिंदी गीत", 20.0).unwrap();

        assert!(bengali.advance > 0.0);
        assert!(devanagari.advance > 0.0);
        assert!(!bengali.glyphs.is_empty());
        assert!(!devanagari.glyphs.is_empty());

        let image = cache.rasterize(&bengali, 20.0).unwrap();
        assert!(image.pixels.iter().any(|pixel| pixel.a() > 0));
    }

    #[test]
    fn shaped_truncation_returns_a_complete_grapheme_prefix() {
        let cache = ScriptTextCache::new();
        let (shortened, _) = cache
            .fit_to_width("ক্ষুদ্র বাংলা সঙ্গীত", 20.0, 72.0)
            .unwrap();

        assert!(shortened.ends_with(ELLIPSIS));
        assert!(shortened.graphemes(true).count() >= 2);
    }

    #[test]
    fn runs_split_when_switching_between_indic_scripts() {
        let runs = script_runs("বাংলা Hindi हिंदी");
        assert!(runs.iter().any(|run| run.script == RunScript::Bengali));
        assert!(runs.iter().any(|run| run.script == RunScript::Latin));
        assert!(runs.iter().any(|run| run.script == RunScript::Devanagari));
    }
}
