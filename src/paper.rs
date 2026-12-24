use crate::cut::along;
use crate::picture::Color;
use crate::words::{flipped, mirror, Row};
use hayro::hayro_interpret::font::GlyphRun;
use hayro::hayro_interpret::{interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask};
use hayro::hayro_syntax::page::{Page, Rotation};
use hayro::kurbo::{Affine, BezPath, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
use lopdf::content::Content;
use lopdf::{dictionary, Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream};
use std::collections::BTreeMap;
use std::fmt::Write;

const WIDE: f32 = 2000.0;

#[derive(Default)]
struct Look {
    letters: usize,
    hidden: usize,
    covered: f64,
    fine: f64,
}

impl<'a> Device<'a> for Look {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, _: DrawProps<'a>, mode: &DrawMode) {
        if matches!(mode, DrawMode::Invisible) {
            self.hidden += run.glyphs().len();
        } else {
            self.letters += run.glyphs().iter().filter(|g| g.as_unicode().is_none_or(|t| letters(&t))).count();
        }
    }
    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        let area = props.transform.transform_rect_bbox(Rect::new(0.0, 0.0, image.width() as f64, image.height() as f64));
        if area.width() * area.height() > self.covered {
            self.covered = area.width() * area.height();
            self.fine = ((image.width() as f64 * image.height() as f64) / self.covered).sqrt();
        }
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

fn letters(text: &hayro::hayro_interpret::hayro_cmap::BfString) -> bool {
    use hayro::hayro_interpret::hayro_cmap::BfString;
    match text {
        BfString::Char(c) => c.is_alphabetic(),
        BfString::String(s) => s.chars().any(char::is_alphabetic),
    }
}

pub enum Kind {
    Typed,
    Scanned { hidden: bool, fine: Option<f64> },
}

pub fn look<'a>(page: &'a Page<'a>) -> Kind {
    let (cache, mut seen) = (InterpreterCache::new(), Look::default());
    let (w, h) = page.render_dimensions();
    let mut context = Context::new(Affine::IDENTITY, Rect::new(0.0, 0.0, w as f64, h as f64), &cache, page.xref(), InterpreterSettings::default());
    interpret_page(page, &mut context, &mut seen);
    let covered = seen.covered / (w as f64 * h as f64);
    if seen.letters > if covered > 0.5 { 200 } else { 20 } { Kind::Typed } else { Kind::Scanned { hidden: seen.hidden > 0, fine: (covered > 0.5).then_some(seen.fine) } }
}

pub fn picture<'a>(page: &'a Page<'a>, fine: Option<f64>) -> (Color, f64) {
    let (w, h) = page.render_dimensions();
    let most = (WIDE / w.min(h)).min(5200.0 / w.max(h));
    let scale = fine.map_or(most, |fine| most.min((fine as f32 * 1.0005).max(800.0 / w.min(h))));
    let drawing = RenderSettings { force_image_interpolation: true, ..RenderSettings::default() };
    let settings = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
    let made = render(page, &RenderCache::new(), &InterpreterSettings::default(), &drawing, &settings);
    let data = made.data().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    (Color { w: made.width() as usize, h: made.height() as usize, data }, scale as f64)
}

pub struct Corner {
    scale: f64,
    turn: u32,
    size: (f64, f64),
    sides: Rect,
    rotation: u32,
}

impl Corner {
    pub fn new(page: &Page, scale: f64, turn: u32) -> Self {
        let (w, h) = page.render_dimensions();
        let sides = page.intersected_crop_box();
        let rotation = match page.rotation() {
            Rotation::None => 0,
            Rotation::Horizontal => 90,
            Rotation::Flipped => 180,
            Rotation::FlippedHorizontal => 270,
        };
        Corner { scale, turn, size: (w as f64, h as f64), sides: Rect::new(sides.x0, sides.y0, sides.x1, sides.y1), rotation }
    }

    fn place(&self, x: f64, y: f64) -> (f64, f64) {
        let ((wide, tall), s) = (self.size, self.sides);
        let (x, y) = (x / self.scale, y / self.scale);
        let (x, y) = match self.turn {
            180 => (wide - x, tall - y),
            90 => (y, tall - x),
            270 => (wide - y, x),
            _ => (x, y),
        };
        match self.rotation {
            90 => (s.x0 + y, s.y0 + x),
            180 => (s.x1 - x, s.y0 + y),
            270 => (s.x1 - y, s.y1 - x),
            _ => (s.x0 + x, s.y1 - y),
        }
    }
}

fn drawn(text: &str) -> Vec<char> {
    let arabic = text.chars().any(|c| ('\u{590}'..='\u{8ff}').contains(&c));
    if !arabic && text.chars().any(char::is_alphanumeric) {
        return text.chars().collect();
    }
    let mut turned: Vec<char> = text.chars().rev().map(mirror).collect();
    flipped(&mut turned);
    turned
}

fn spans(row: &Row) -> Vec<(f64, f64, Vec<char>)> {
    let mut found: Vec<(f64, f64, Vec<char>)> = row
        .words
        .iter()
        .map(|word| {
            let (a, b) = (along(&row.baseline, word.start).0, along(&row.baseline, word.end).0);
            (a.min(b), a.max(b), drawn(&word.text))
        })
        .collect();
    found.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
    for n in 1..found.len() {
        let (a, b) = (found[n - 1].1, found[n].0);
        let half = (b - a).max(0.34 * row.height).min(0.46 * row.height) / 2.0;
        (found[n - 1].1, found[n].0) = ((a + b) / 2.0 - half, (a + b) / 2.0 + half);
    }
    found.iter_mut().filter(|s| s.1 - s.0 < 1.0).for_each(|s| s.1 = s.0 + 1.0);
    found
}

fn hidden(rows: &[Row], corner: &Corner) -> Vec<u8> {
    let mut out = String::from("q\nBT 3 Tr\n");
    for row in rows {
        let words = spans(row);
        let (Some(first), Some(last)) = (words.first(), words.last()) else { continue };
        let (start, end) = (first.0, last.1);
        let many = row.baseline.len() as f64;
        let (middle, level) = row.baseline.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0 / many, s.1 + p.1 / many));
        let (rise, spread) = row.baseline.iter().fold((0.0, 0.0), |s, p| (s.0 + (p.0 - middle) * (p.1 - level), s.1 + (p.0 - middle).powi(2)));
        let mut slope = if spread > 0.0 { rise / spread } else { 0.0 };
        let mut base = level - slope * middle;
        if (slope * (end - start)).abs() < 1.2 * row.height {
            (base, slope) = (base + slope * (start + end) / 2.0, 0.0);
        }
        let on = |x: f64| base + slope * x;
        let (a, b, u) = (corner.place(start, on(start)), corner.place(end, on(end)), corner.place(start, on(start) - row.height));
        let (wide, size) = ((b.0 - a.0).hypot(b.1 - a.1), (u.0 - a.0).hypot(u.1 - a.1));
        if wide < 0.1 || size < 0.1 {
            continue;
        }
        let scale = 200.0 * wide / (end - start) / size;
        let (cos, sin) = ((b.0 - a.0) / wide, (b.1 - a.1) / wide);
        let _ = writeln!(out, "/Kashf {size:.2} Tf {cos:.5} {sin:.5} {:.5} {cos:.5} {:.2} {:.2} Tm", -sin, a.0, a.1);
        for (n, (left, right, text)) in words.iter().enumerate() {
            if n > 0 {
                let _ = writeln!(out, "{:.3} Tz <0020> Tj", (left - words[n - 1].1) * scale);
            }
            let shown: String = text.iter().collect::<String>().encode_utf16().map(|u| format!("{u:04x}")).collect();
            let _ = writeln!(out, "{:.3} Tz <{shown}> Tj", (right - left) * scale / text.len() as f64);
        }
    }
    out.push_str("ET\nQ\n");
    out.into_bytes()
}

const MAP: &str = "/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def
/CMapName /Adobe-Identity-UCS def
/CMapType 2 def
1 begincodespacerange
<0000> <FFFF>
endcodespacerange
1 beginbfrange
<0000> <FFFF> <0000>
endbfrange
endcmap
CMapName currentdict /CMap defineresource pop
end
end";

fn packed(data: Vec<u8>) -> Stream {
    let mut stream = Stream::new(dictionary! {}, data);
    let _ = stream.compress();
    stream
}

fn font(pdf: &mut Document) -> ObjectId {
    let blank = include_bytes!("../data/blank.ttf").to_vec();
    let file = pdf.add_object(Stream::new(dictionary! { "Length1" => blank.len() as i64 }, blank));
    let about = pdf.add_object(dictionary! { "Type" => "FontDescriptor", "FontName" => "Kashf", "Flags" => 4, "FontBBox" => vec![0.into(), (-200).into(), 500.into(), 800.into()], "ItalicAngle" => 0, "Ascent" => 800, "Descent" => -200, "CapHeight" => 700, "StemV" => 80, "FontFile2" => file });
    let places = pdf.add_object(packed([0u8, 1].repeat(65536)));
    let system = dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 };
    let inner = pdf.add_object(dictionary! { "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "Kashf", "CIDSystemInfo" => system, "FontDescriptor" => about, "DW" => 500, "CIDToGIDMap" => places });
    let map = pdf.add_object(packed(MAP.as_bytes().to_vec()));
    pdf.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "Kashf", "Encoding" => "Identity-H", "DescendantFonts" => vec![inner.into()], "ToUnicode" => map })
}

fn bare(old: &Document, page: ObjectId) -> Option<Vec<u8>> {
    let mut content = Content::decode(&old.get_page_content(page)).ok()?;
    let (mut mode, mut stack) = (0, Vec::new());
    content.operations.retain(|step| {
        match step.operator.as_str() {
            "q" => stack.push(mode),
            "Q" => mode = stack.pop().unwrap_or(mode),
            "Tr" => mode = step.operands.first().and_then(|v| v.as_i64().ok()).unwrap_or(0),
            "Tj" | "TJ" | "'" | "\"" => return mode != 3,
            _ => {}
        }
        true
    });
    content.encode().ok()
}

fn inherited(old: &Document, mut id: ObjectId) -> Dictionary {
    for _ in 0..50 {
        let Ok(node) = old.get_dictionary(id) else { break };
        if let Ok((_, Object::Dictionary(own))) = node.get(b"Resources").and_then(|r| old.dereference(r)) {
            return own.clone();
        }
        let Ok(parent) = node.get(b"Parent").and_then(Object::as_reference) else { break };
        id = parent;
    }
    Dictionary::new()
}

pub struct Layer {
    pub rows: Vec<Row>,
    pub corner: Corner,
    pub hidden: bool,
}

pub fn write(source: Vec<u8>, layers: &BTreeMap<usize, Layer>) -> Result<Vec<u8>, lopdf::Error> {
    let old = Document::load_mem(&source)?;
    let ids: Vec<ObjectId> = old.page_iter().collect();
    let mut pdf = IncrementalDocument::create_from(source, old);
    let letters = font(&mut pdf.new_document);
    let open = pdf.new_document.add_object(Stream::new(dictionary! {}, b"q\n".to_vec()));
    let close = pdf.new_document.add_object(Stream::new(dictionary! {}, b"\nQ\n".to_vec()));
    for (&number, layer) in layers {
        let Some(&id) = ids.get(number) else { continue };
        let old = pdf.get_prev_documents();
        let mut page = old.get_dictionary(id)?.clone();
        let mut resources = inherited(old, id);
        let mut fonts = resources.get(b"Font").and_then(|f| old.dereference(f)).ok().and_then(|(_, f)| f.as_dict().ok()).cloned().unwrap_or_default();
        let cleaned = if layer.hidden { bare(old, id) } else { None };
        let kept: Vec<Object> = match page.get(b"Contents").and_then(|c| old.dereference(c)) {
            Ok((_, Object::Array(all))) => all.clone(),
            Ok((Some(own), Object::Stream(_))) => vec![own.into()],
            _ => Vec::new(),
        };
        fonts.set("Kashf", letters);
        resources.set("Font", fonts);
        let new = &mut pdf.new_document;
        let kept = cleaned.map_or(kept, |data| vec![new.add_object(packed(data)).into()]);
        let ours = new.add_object(packed(hidden(&layer.rows, &layer.corner)));
        let all: Vec<Object> = std::iter::once(open.into()).chain(kept).chain([close.into(), ours.into()]).collect();
        page.set("Contents", all);
        page.set("Resources", resources);
        new.set_object(id, page);
    }
    let mut out = Vec::new();
    pdf.save_to(&mut out)?;
    Ok(out)
}
