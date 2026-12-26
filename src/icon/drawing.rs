// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Turns an SVG from an unknown source into one that is safe to draw, and finds out
//! whether it has its own colors.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{
    AnyElement, App, ImageSource, RenderImage, Rgba, Window, div, img, percentage, prelude::*, px,
    svg,
};
use image::imageops::{self, FilterType};
use image::{Frame, ImageFormat, ImageReader, RgbaImage};
use resvg::usvg::roxmltree::{Document, Node as Xml, ParsingOptions};
use resvg::{tiny_skia, usvg};

use crate::settings::IconColors;

/// Real icons are far below these limits. Small files can be made to grow without end.
const MAX_ELEMENTS: usize = 50_000;
const MAX_DEPTH: usize = 64;
/// How many `<use>` elements may point to each other in a row.
const MAX_USES: usize = 16;
const MAX_PIXELS: u64 = 4_000_000;
/// Pixels of icons that are kept, for one color picture 4 bytes each.
const MAX_CACHE: usize = 16_000_000;
/// PNG icons are made smaller than this when they are read.
const PNG_SIDE: u32 = 256;
const MAX_PNG_SIDE: u32 = 1024;

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";

/// An icon ready to be drawn.
#[derive(Debug, Clone)]
pub struct Drawing {
    svg: Arc<[u8]>,
    hash: u64,
    /// None: drawn in one color from the theme.
    own: Option<Own>,
}

#[derive(Debug, Clone, Copy)]
struct Own {
    /// Longest side of the pictures inside, 0 without any.
    pixels: u32,
}

impl Drawing {
    /// Only for bundled icons, which have one color and need no checks.
    pub fn bundled(svg: &str) -> Self {
        Self::of(svg, None)
    }

    pub fn new(text: &str, colors: IconColors) -> Result<Self, String> {
        let checked = check(text)?;
        // An icon in currentColor has no color of its own.
        let keep = match colors {
            IconColors::Auto => checked.colorful,
            IconColors::Theme => false,
            IconColors::Original => checked.colorful || !text.contains("currentColor"),
        };
        let own = keep.then_some(Own {
            pixels: checked.pixels,
        });
        Ok(Self::of(&checked.svg, own))
    }

    fn of(svg: &str, own: Option<Own>) -> Self {
        let mut hasher = DefaultHasher::new();
        svg.hash(&mut hasher);
        Self {
            svg: svg.as_bytes().into(),
            hash: hasher.finish(),
            own,
        }
    }

    pub fn draw(&self, size: f32, color: Rgba, quarter_turns: u8) -> AnyElement {
        let turns = quarter_turns % 4;
        let Some(own) = self.own else {
            let angle = percentage(f32::from(turns) / 4.);
            return svg()
                .data(&self.svg)
                .size(px(size))
                .flex_none()
                .text_color(color)
                .when(turns > 0, |svg| {
                    svg.with_transformation(gpui::Transformation::rotate(angle))
                })
                .into_any_element();
        };
        let (data, hash) = (self.svg.clone(), self.hash);
        // GPUI would draw an SVG in the size written in the file and stretch that.
        let load = move |window: &mut Window, cx: &mut App| {
            let side = (size * window.scale_factor()).round().clamp(1., 1024.) as u32;
            cached((hash, side, turns), cx, || {
                picture(&data, side, own.pixels, turns)
            })
            .map(Ok)
        };
        div()
            .size(px(size))
            .flex_none()
            .child(img(ImageSource::Custom(Arc::new(load))).size_full())
            .into_any_element()
    }

    #[cfg(test)]
    pub fn has_own_colors(&self) -> bool {
        self.own.is_some()
    }

    #[cfg(test)]
    pub fn svg(&self) -> &str {
        std::str::from_utf8(&self.svg).unwrap()
    }
}

type Key = (u64, u32, u8);

#[derive(Default)]
struct Cache {
    pictures: HashMap<Key, Option<Arc<RenderImage>>>,
    pixels: usize,
}

/// Shared by all icon sets, because moving a slider makes a new set at every step.
fn cached(
    key: Key,
    cx: &mut App,
    make: impl FnOnce() -> Option<RgbaImage>,
) -> Option<Arc<RenderImage>> {
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let mut guard = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = guard.get_or_insert_default();
    if let Some(picture) = cache.pictures.get(&key) {
        return picture.clone();
    }
    if cache.pixels > MAX_CACHE {
        let old = std::mem::take(cache);
        // The frame that is being drawn may still use them.
        cx.defer(|cx| {
            for picture in old.pictures.into_values().flatten() {
                cx.drop_image(picture, None);
            }
        });
    }
    let picture = make().map(|image| Arc::new(RenderImage::new(vec![Frame::new(image)])));
    cache.pixels += (key.1 * key.1) as usize;
    cache.pictures.insert(key, picture.clone());
    picture
}

/// Draws the icon as a square in BGRA, which is what GPUI wants.
fn picture(svg: &[u8], side: u32, pixels: u32, turns: u8) -> Option<RgbaImage> {
    let draw = || {
        let tree = usvg::Tree::from_data(svg, &options()).ok()?;
        // Pictures look rough when they are made much smaller in one go.
        let first = side.max(pixels.min(PNG_SIDE));
        let mut pixmap = tiny_skia::Pixmap::new(first, first)?;
        let size = tree.size();
        let scale = first as f32 / size.width().max(size.height());
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        let mut image = RgbaImage::from_raw(first, first, pixmap.take())?;
        if first > side {
            image = imageops::resize(&image, side, side, FilterType::Triangle);
        }
        for pixel in image.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            // The colors are stored multiplied with alpha.
            let full = |c: u8| match a {
                0 => 0,
                a => (u32::from(c) * 255 / u32::from(a)).min(255) as u8,
            };
            pixel.0 = [full(b), full(g), full(r), a];
        }
        Some(match turns {
            1 => imageops::rotate90(&image),
            2 => imageops::rotate180(&image),
            3 => imageops::rotate270(&image),
            _ => image,
        })
    };
    catch_unwind(AssertUnwindSafe(draw)).ok().flatten()
}

struct Checked {
    /// Without scripts, links to other files, styles and text.
    svg: String,
    colorful: bool,
    pixels: u32,
}

fn check(text: &str) -> Result<Checked, String> {
    catch_unwind(AssertUnwindSafe(|| check_svg(text)))
        .unwrap_or_else(|_| Err("the drawing cannot be read".into()))
}

fn check_svg(text: &str) -> Result<Checked, String> {
    let mut text = text.trim_start_matches('\u{feff}').to_string();
    // Hand-written files often forget these.
    if !text.contains(SVG_NS) {
        text = text.replacen("<svg", &format!("<svg xmlns=\"{SVG_NS}\""), 1);
    }
    if text.contains("xlink:") && !text.contains("xmlns:xlink") {
        text = text.replacen("<svg", &format!("<svg xmlns:xlink=\"{XLINK_NS}\""), 1);
    }
    let parsing = ParsingOptions {
        // Illustrator writes its names into a DTD.
        allow_dtd: true,
        nodes_limit: 2 * MAX_ELEMENTS as u32,
        ..Default::default()
    };
    let xml = Document::parse_with_options(&text, parsing).map_err(|error| error.to_string())?;
    if !is_small(&xml) {
        return Err("the drawing is too complex for an icon".into());
    }
    let tree = usvg::Tree::from_xmltree(&xml, &options()).map_err(|error| error.to_string())?;

    let mut look = Look::default();
    look.add(tree.root());
    let svg = tree.to_string(&usvg::WriteOptions {
        indent: usvg::Indent::None,
        ..Default::default()
    });
    Ok(Checked {
        svg: square(svg, tree.size()),
        colorful: look.colorful(),
        pixels: look.pixels,
    })
}

/// `usvg` copies the target of every `<use>`, so a few of them can become billions of elements.
fn is_small(xml: &Document) -> bool {
    fn count<'a>(
        node: Xml<'a, 'a>,
        ids: &HashMap<&str, Xml<'a, 'a>>,
        known: &mut HashMap<&'a str, usize>,
        uses: usize,
    ) -> Option<usize> {
        let mut total = 0_usize;
        for node in node.descendants().filter(|node| node.is_element()) {
            total += 1;
            if node.tag_name().name() == "use" {
                let link = node
                    .attribute("href")
                    .or_else(|| node.attribute((XLINK_NS, "href")));
                let target = link
                    .and_then(|link| link.trim().strip_prefix('#'))
                    .and_then(|id| Some((id, *ids.get(id)?)));
                if let Some((id, target)) = target {
                    let size = match known.get(id) {
                        Some(size) => *size,
                        None if uses == 0 => return None,
                        None => {
                            let size = count(target, ids, known, uses - 1)?;
                            known.insert(id, size);
                            size
                        }
                    };
                    total += size;
                }
            }
            if total > MAX_ELEMENTS {
                return None;
            }
        }
        Some(total)
    }

    let mut depths: Vec<usize> = Vec::new();
    for node in xml.descendants() {
        let depth = match node.parent() {
            Some(parent) => depths[parent.id().get_usize()] + 1,
            None => 0,
        };
        // Nodes come in the order of their numbers.
        depths.push(depth);
        if depth > MAX_DEPTH {
            return false;
        }
    }
    let ids = xml
        .descendants()
        .filter_map(|node| Some((node.attribute("id")?, node)))
        .collect();
    count(xml.root(), &ids, &mut HashMap::new(), MAX_USES).is_some()
}

/// No fonts and no other files. Embedded pictures need a known, small size.
fn options() -> usvg::Options<'static> {
    let budget = AtomicU64::new(MAX_PIXELS);
    let load = usvg::ImageHrefResolver::default_data_resolver();
    usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(move |mime, data, options| {
                let (width, height) = dimensions(&data)?;
                let pixels = u64::from(width) * u64::from(height);
                let take = |left: u64| left.checked_sub(pixels);
                budget
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, take)
                    .ok()?;
                load(mime, data, options)
            }),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    }
}

/// None when it is not a picture made of pixels.
fn dimensions(data: &[u8]) -> Option<(u32, u32)> {
    let reader = ImageReader::new(Cursor::new(data));
    reader.with_guessed_format().ok()?.into_dimensions().ok()
}

/// Icons are drawn in a square, so others get empty space on two sides.
fn square(svg: String, size: usvg::Size) -> String {
    let (width, height) = (size.width(), size.height());
    let side = width.max(height);
    let rest = svg.split_once('>').filter(|(root, _)| !root.ends_with('/'));
    match rest {
        Some((_, rest)) if (width - height).abs() > 0.01 * side => format!(
            "<svg width=\"{side}\" height=\"{side}\" viewBox=\"{} {} {side} {side}\" \
             xmlns=\"{SVG_NS}\" xmlns:xlink=\"{XLINK_NS}\">{rest}",
            (width - side) / 2.,
            (height - side) / 2.,
        ),
        _ => svg,
    }
}

/// What the drawing is painted with.
#[derive(Default)]
struct Look {
    first: Option<[u8; 3]>,
    /// More than flat black, gray or white.
    rich: bool,
    pixels: u32,
}

impl Look {
    fn add(&mut self, group: &usvg::Group) {
        for node in group.children() {
            match node {
                usvg::Node::Group(group) => self.add(group),
                usvg::Node::Path(path) if path.is_visible() => {
                    if let Some(fill) = path.fill().filter(|fill| fill.opacity().get() > 0.) {
                        self.paint(fill.paint());
                    }
                    if let Some(stroke) = path.stroke().filter(|line| line.opacity().get() > 0.) {
                        self.paint(stroke.paint());
                    }
                }
                usvg::Node::Image(image) => {
                    self.rich = true;
                    let size = image.size();
                    let side = size.width().max(size.height()) as u32;
                    self.pixels = self.pixels.max(side);
                }
                _ => {}
            }
        }
    }

    fn paint(&mut self, paint: &usvg::Paint) {
        // Shades this close are meant to be the same.
        const NEAR: u8 = 16;
        let usvg::Paint::Color(color) = paint else {
            self.rich = true;
            return;
        };
        let color = [color.red, color.green, color.blue];
        let gray = color.iter().max().unwrap() - color.iter().min().unwrap() <= NEAR;
        let first = *self.first.get_or_insert(color);
        let same = first.iter().zip(color).all(|(a, b)| a.abs_diff(b) <= NEAR);
        self.rich |= !gray || !same;
    }

    fn colorful(&self) -> bool {
        self.rich
    }
}

/// Packs a PNG into an SVG, so that everything else only has to know SVG.
pub fn wrap_png(data: &[u8]) -> Result<String, String> {
    let (width, height) = dimensions(data).ok_or("it is not a PNG picture")?;
    if width.max(height) > MAX_PNG_SIDE {
        return Err(format!("it is larger than {MAX_PNG_SIDE} pixels"));
    }
    let image = image::load_from_memory_with_format(data, ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    let mut small = Vec::new();
    let data = if width.max(height) > PNG_SIDE {
        image
            .resize(PNG_SIDE, PNG_SIDE, FilterType::Triangle)
            .write_to(&mut Cursor::new(&mut small), ImageFormat::Png)
            .map_err(|error| error.to_string())?;
        &small
    } else {
        data
    };
    Ok(format!(
        "<svg xmlns=\"{SVG_NS}\" width=\"{width}\" height=\"{height}\">\
         <image width=\"{width}\" height=\"{height}\" href=\"data:image/png;base64,{}\"/></svg>",
        base64(data)
    ))
}

fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for part in data.chunks(3) {
        let byte = |ix: usize| u32::from(part.get(ix).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for ix in 0..4 {
            out.push(if ix <= part.len() {
                char::from(LETTERS[(bits >> (18 - 6 * ix) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(body: &str) -> String {
        format!("<svg xmlns=\"{SVG_NS}\" viewBox=\"0 0 16 16\">{body}</svg>")
    }

    fn own_colors(body: &str, colors: IconColors) -> bool {
        Drawing::new(&svg(body), colors).unwrap().has_own_colors()
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut data = Vec::new();
        RgbaImage::from_pixel(width, height, image::Rgba([200, 100, 50, 255]))
            .write_to(&mut Cursor::new(&mut data), ImageFormat::Png)
            .unwrap();
        data
    }

    #[test]
    fn finds_colorful_icons() {
        let auto = |body: &str| own_colors(body, IconColors::Auto);
        let shape = "d=\"M0 0h9v9z\"";
        // One color, in all the ways to write it.
        assert!(!auto(&format!("<path {shape}/>")));
        assert!(!auto(&format!("<path fill=\"currentColor\" {shape}/>")));
        assert!(!auto(&format!("<path fill=\"#fff\" {shape}/>")));
        assert!(!auto(&format!(
            "<path stroke=\"#000\" fill=\"none\" {shape}/><path opacity=\".2\" {shape}/>"
        )));
        assert!(!auto(&format!(
            "<path fill=\"red\" opacity=\"0\" fill-opacity=\"0\" {shape}/>"
        )));
        let breeze = |class: &str| {
            format!(
                "<style>.ColorScheme-Text {{color:#232629}} .ColorScheme-Highlight {{color:#3daee9}}\
                 </style><path class=\"{class}\" style=\"fill:currentColor\" {shape}/>"
            )
        };
        assert!(!auto(&breeze("ColorScheme-Text")));
        assert!(auto(&breeze("ColorScheme-Highlight")));

        assert!(auto(&format!("<path fill=\"#3daee9\" {shape}/>")));
        assert!(auto(&format!("<path style=\"stroke:teal\" {shape}/>")));
        // Several grays are a drawing with light and shadow.
        assert!(auto(&format!(
            "<path fill=\"#727272\" {shape}/><path fill=\"#e4e4e4\" {shape}/>"
        )));
        assert!(auto(&format!(
            "<linearGradient id=\"a\"><stop stop-color=\"#000\"/><stop offset=\"1\" \
             stop-color=\"#999\"/></linearGradient><path fill=\"url(#a)\" {shape}/>"
        )));
        assert!(
            Drawing::new(&wrap_png(&png(4, 4)).unwrap(), IconColors::Auto)
                .unwrap()
                .has_own_colors()
        );
    }

    #[test]
    fn color_setting_wins() {
        let red = "<path fill=\"red\" d=\"M0 0h9v9z\"/>";
        assert!(!own_colors(red, IconColors::Theme));
        assert!(own_colors(red, IconColors::Original));
        let black = "<path d=\"M0 0h9v9z\"/>";
        assert!(own_colors(black, IconColors::Original));
        let theme = "<path fill=\"currentColor\" d=\"M0 0h9v9z\"/>";
        assert!(!own_colors(theme, IconColors::Original));
    }

    #[test]
    fn draws_colors_and_turns() {
        // Red on the left, and wider than high.
        let text =
            "<svg viewBox=\"0 0 20 10\"><rect width=\"10\" height=\"10\" fill=\"red\"/></svg>";
        let checked = check(text).unwrap();
        assert!(checked.colorful);
        let picture = |turns| picture(checked.svg.as_bytes(), 20, 0, turns).unwrap();
        let red = image::Rgba([0, 0, 255, 255]);
        let (straight, turned) = (picture(0), picture(1));
        assert_eq!(straight.dimensions(), (20, 20));
        assert_eq!(*straight.get_pixel(4, 10), red);
        assert_eq!(straight.get_pixel(15, 10).0[3], 0);
        assert_eq!(straight.get_pixel(4, 1).0[3], 0);
        assert_eq!(*turned.get_pixel(10, 4), red);
        assert_eq!(turned.get_pixel(10, 15).0[3], 0);
    }

    #[test]
    fn draws_png_icons() {
        let text = wrap_png(&png(600, 300)).unwrap();
        let checked = check(&text).unwrap();
        assert_eq!(checked.pixels, 256);
        let picture = picture(checked.svg.as_bytes(), 24, checked.pixels, 0).unwrap();
        assert_eq!(picture.get_pixel(12, 12).0, [50, 100, 200, 255]);
        assert_eq!(picture.get_pixel(12, 1).0[3], 0);
        assert!(wrap_png(&png(1025, 2)).is_err());
        assert!(wrap_png(b"\x89PNG\r\n\x1a\nnope").is_err());
    }

    #[test]
    fn encodes_base64() {
        let all = ["", "f", "fo", "foo", "foob"].map(|text| base64(text.as_bytes()));
        assert_eq!(all, ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
    }

    #[test]
    fn removes_everything_that_is_not_a_drawing() {
        let file = std::env::temp_dir().join(format!("usrfm-secret-{}.png", std::process::id()));
        std::fs::write(&file, png(4, 4)).unwrap();
        let file_text = file.display();
        let body = format!(
            "<script>alert(1)</script><image width=\"9\" height=\"9\" href=\"{file_text}\"/>\
             <image width=\"9\" height=\"9\" href=\"https://example.org/a.png\"/>\
             <use href=\"https://example.org/a.svg#a\"/><foreignObject><p>x</p></foreignObject>\
             <path d=\"M0 0h9v9z\" onclick=\"alert(1)\"/>"
        );
        let checked = check(&svg(&body)).unwrap();
        std::fs::remove_file(&file).unwrap();
        for word in [
            "script",
            "alert",
            "image",
            "example",
            "foreign",
            "usrfm-secret",
        ] {
            assert!(!checked.svg.contains(word), "{word}: {}", checked.svg);
        }
        assert!(checked.svg.contains("<path") && !checked.colorful);
    }

    #[test]
    fn broken_and_exploding_files_are_errors() {
        assert!(check("").is_err());
        assert!(check("<svg").is_err());
        assert!(check("<html></html>").is_err());
        assert!(check(&svg("<path d=\"M0 0h9\"")).is_err());

        let mut bomb = "<g id=\"g0\"><path d=\"M0 0h9v9z\"/></g>".to_string();
        for ix in 1..15 {
            let link = format!("<use href=\"#g{}\"/>", ix - 1);
            bomb += &format!("<g id=\"g{ix}\">{}</g>", link.repeat(10));
        }
        assert!(check(&svg(&bomb)).is_err());
        let circle = "<g id=\"a\"><use href=\"#b\"/></g><g id=\"b\"><use href=\"#a\"/></g>";
        assert!(check(&svg(circle)).is_err());
        let deep = format!("{}{}", "<g>".repeat(20_000), "</g>".repeat(20_000));
        assert!(check(&svg(&deep)).is_err());
        let entities = "<!DOCTYPE svg [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;\">\
             <!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;\"><!ENTITY d \"&c;&c;&c;&c;&c;&c;&c;&c;\">\
             <!ENTITY e \"&d;&d;&d;&d;&d;&d;&d;&d;\">]>";
        let _ = check(&format!("{entities}{}", svg("<text>&e;&e;&e;</text>")));
    }
}
