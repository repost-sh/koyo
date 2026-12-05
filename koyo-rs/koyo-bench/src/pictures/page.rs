//! The frames pictures are taken of: two pages as a pane shows them, two pixels a point, drawn
//! by Quartz and set by Core Text as the system sets a page's text. No browser is run for
//! them: the article is this repository's docs set as an encyclopedia's page (text, a column
//! of links and a box with a picture), and the store is a grid of photographs with headlines
//! on them, of the two pictures the repository has with a photograph's grain
//! (`koyo/icons/artwork.png`, `koyo/icons/icon.png`), shown at their own pixels. Each is made
//! once into `.superpowers/fixtures/pictures/` and read from there after.

mod corpus;

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFRange, CFRetained, CFString, CFType, CGPoint, CGRect,
    CGSize,
};
use objc2_core_graphics::{CGColor, CGContext, CGImage, CGPath};
use objc2_core_text::{CTFont, CTFramesetter, kCTFontAttributeName, kCTForegroundColorAttributeName};
use serde::Serialize;

use self::corpus::Corpus;
use super::frame::{Frame, Size};
use super::{image_io, quartz};
use crate::fixtures::{self, FIXTURES_DIR, checkout_root, fnv1a};

/// What a page shows, the two ways a page compresses differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Content {
    /// Text above all: set type on white, a column of links, one small picture.
    Article,
    /// Photographs above all, edge to edge, with headlines over them.
    Store,
}

impl Content {
    pub fn name(self) -> &'static str {
        match self {
            Content::Article => "article",
            Content::Store => "store",
        }
    }
}

/// Panes of 1600 by 1000 points and 1200 by 800, two pixels a point.
pub const SIZES: [Size; 2] = [
    Size {
        width: 3200,
        height: 2000,
    },
    Size {
        width: 2400,
        height: 1600,
    },
];

pub struct Page {
    pub content: Content,
    pub frame: Frame,
    pub file: String,
    pub hash: String,
}

impl Page {
    pub fn name(&self) -> String {
        format!(
            "{} {}x{}",
            self.content.name(),
            self.frame.size.width,
            self.frame.size.height
        )
    }
}

/// Every page, at every size, made first if it isn't there yet.
pub fn ensure() -> Result<Vec<Page>> {
    let dir = fixtures::in_checkout(FIXTURES_DIR).join("pictures");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut pages = Vec::new();
    for content in [Content::Article, Content::Store] {
        for size in SIZES {
            let path = dir.join(format!("{}-{}x{}.png", content.name(), size.width, size.height));
            if !path.exists() {
                let frame = draw(content, size)?;
                fixtures::write_atomically(&path, frame.png()?)?;
            }
            pages.push(read(content, &path)?);
        }
    }
    Ok(pages)
}

fn read(content: Content, path: &Path) -> Result<Page> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(Page {
        content,
        frame: Frame::read_png(path)?,
        file: path
            .strip_prefix(checkout_root())
            .unwrap_or(path)
            .display()
            .to_string(),
        hash: format!("{:016x}", fnv1a(&bytes)),
    })
}

fn draw(content: Content, size: Size) -> Result<Frame> {
    let pictures = Pictures::load()?;
    let corpus = Corpus::load(&checkout_root())?;
    let mut pixels = vec![0u8; size.pixels() * 4];
    quartz::drawing(&mut pixels, size, |context| {
        CGContext::scale_ctm(Some(context), 2., 2.);
        let painter = Painter {
            context,
            width: f64::from(size.width) / 2.,
            height: f64::from(size.height) / 2.,
        };
        match content {
            Content::Article => article(&painter, &corpus, &pictures),
            Content::Store => store(&painter, &pictures),
        }
    })??;
    Ok(Frame { size, pixels })
}

struct Pictures {
    artwork: CFRetained<CGImage>,
    icon: CFRetained<CGImage>,
}

impl Pictures {
    fn load() -> Result<Pictures> {
        let icons = checkout_root().join("koyo-rs/koyo/icons");
        Ok(Pictures {
            artwork: picture(&icons.join("artwork.png"))?,
            icon: picture(&icons.join("icon.png"))?,
        })
    }
}

fn picture(path: &PathBuf) -> Result<CFRetained<CGImage>> {
    let frame = image_io::decode(
        &std::fs::read(path).with_context(|| format!("reading {}", path.display()))?,
    )?;
    quartz::image(frame)
}

/// Draws in points from the page's top left, on a context two pixels a point whose own origin
/// is its bottom left.
struct Painter<'a> {
    context: &'a CGContext,
    width: f64,
    height: f64,
}

fn colour(rgb: u32) -> CFRetained<CGColor> {
    let channel = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.;
    CGColor::new_srgb(channel(16), channel(8), channel(0), 1.)
}

fn font(name: &str, size: f64) -> CFRetained<CTFont> {
    // SAFETY: a font name, a size, and no matrix.
    unsafe { CTFont::with_name(&CFString::from_str(name), size, std::ptr::null()) }
}

impl Painter<'_> {
    fn rect(&self, x: f64, y: f64, width: f64, height: f64) -> CGRect {
        CGRect::new(
            CGPoint::new(x, self.height - y - height),
            CGSize::new(width, height),
        )
    }

    fn fill(&self, rect: CGRect, rgb: u32) {
        CGContext::set_fill_color_with_color(Some(self.context), Some(&colour(rgb)));
        CGContext::fill_rect(Some(self.context), rect);
    }

    fn stroke(&self, rect: CGRect, rgb: u32) {
        CGContext::set_stroke_color_with_color(Some(self.context), Some(&colour(rgb)));
        CGContext::set_line_width(Some(self.context), 1.);
        CGContext::stroke_rect(Some(self.context), rect);
    }

    /// `text` set in `rect` in `font` and `rgb`, wrapped to its width, cut off at its bottom.
    fn text(&self, rect: CGRect, text: &str, font: &CTFont, rgb: u32) -> Result<()> {
        let colour = colour(rgb);
        // SAFETY: constants Core Text defines.
        let keys: [&CFString; 2] =
            unsafe { [kCTFontAttributeName, kCTForegroundColorAttributeName] };
        let values: [&CFType; 2] = [font, &colour];
        let attributes = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
        // SAFETY: a string, and the attributes Core Text documents for it.
        let string = unsafe {
            CFAttributedString::new(
                None,
                Some(&CFString::from_str(text)),
                Some(attributes.as_opaque()),
            )
        }
        .context("CoreFoundation won't make an attributed string")?;
        // SAFETY: a live string, the whole of it, in a rectangle's path, with no options,
        // drawn into a live context.
        unsafe {
            let framesetter = CTFramesetter::with_attributed_string(&string);
            let path = CGPath::with_rect(rect, std::ptr::null());
            framesetter
                .frame(CFRange::new(0, 0), &path, None)
                .draw(self.context);
        }
        Ok(())
    }

    /// `image` filling `rect`, cut to its shape: `zoom` of the image's pixels to each of the
    /// page's, around the point `focus` of the way across and down it.
    fn photo(&self, rect: CGRect, image: &CGImage, zoom: f64, focus: (f64, f64)) {
        let (image_width, image_height) = (
            CGImage::width(Some(image)) as f64,
            CGImage::height(Some(image)) as f64,
        );
        let (pixels_wide, pixels_high) = (rect.size.width * 2., rect.size.height * 2.);
        let zoom = zoom
            .min(image_width / pixels_wide)
            .min(image_height / pixels_high);
        let (crop_width, crop_height) = (pixels_wide * zoom, pixels_high * zoom);
        let x = (focus.0 * image_width - crop_width / 2.).clamp(0., image_width - crop_width);
        let y = (focus.1 * image_height - crop_height / 2.).clamp(0., image_height - crop_height);
        let crop = CGRect::new(CGPoint::new(x, y), CGSize::new(crop_width, crop_height));
        if let Some(cropped) = CGImage::with_image_in_rect(Some(image), crop) {
            CGContext::draw_image(Some(self.context), rect, Some(&cropped));
        }
    }
}

const BLUE_LINK: u32 = 0x3366cc;
const INK: u32 = 0x202122;
const RULE: u32 = 0xa2a9b1;

fn article(p: &Painter<'_>, corpus: &Corpus, pictures: &Pictures) -> Result<()> {
    let (w, h) = (p.width, p.height);
    p.fill(p.rect(0., 0., w, h), 0xffffff);
    p.photo(p.rect(20., 8., 44., 44.), &pictures.icon, 1., (0.5, 0.5));
    p.text(p.rect(74., 16., 300., 30.), "Koyo Wiki", &font("Georgia", 22.), INK)?;
    p.stroke(p.rect(w * 0.32, 14., w * 0.32, 32.), RULE);
    p.text(p.rect(w * 0.32 + 12., 21., 300., 20.), "Search Koyo Wiki", &font("Helvetica", 14.), 0x72777d)?;
    p.text(p.rect(w - 250., 22., 240., 20.), "Create account   Log in", &font("Helvetica", 13.), BLUE_LINK)?;
    p.fill(p.rect(0., 60., w, 1.), 0xeaecf0);
    p.text(p.rect(20., 80., 180., 20.), "Contents", &font("Helvetica-Bold", 14.), INK)?;
    let contents = corpus.headings.join("\n");
    p.text(p.rect(20., 106., 180., h - 126.), &contents, &font("Helvetica", 13.), BLUE_LINK)?;
    let title = corpus.headings.first().map_or("Koyo", String::as_str);
    p.text(p.rect(220., 74., w - 240., 44.), title, &font("Georgia", 30.), INK)?;
    p.fill(p.rect(220., 122., w - 240., 1.), RULE);
    p.text(p.rect(220., 130., 400., 18.), "From Koyo Wiki, the free encyclopedia", &font("Helvetica", 12.), 0x54595d)?;
    let (box_x, box_w) = (w - 340., 320.);
    p.fill(p.rect(box_x, 156., box_w, 470.), 0xf8f9fa);
    p.stroke(p.rect(box_x, 156., box_w, 470.), RULE);
    p.text(p.rect(box_x + 12., 166., box_w - 24., 22.), "Koyo", &font("Helvetica-Bold", 16.), INK)?;
    p.photo(p.rect(box_x + 10., 196., box_w - 20., 220.), &pictures.artwork, 1., (0.45, 0.5));
    p.text(p.rect(box_x + 12., 422., box_w - 24., 36.), "The artwork Koyo's icon is made of: a brush circle and a maple leaf.", &font("Helvetica", 12.), 0x54595d)?;
    let facts = "Developer\tKoyo\nWritten in\tRust\nPlatform\tmacOS 14 and later\nRenderer\tGPUI on Metal\nBrowser engine\tChromium (CEF)\nLicence\tApache 2.0\nPictures kept\tone a tab";
    p.text(p.rect(box_x + 12., 466., box_w - 24., 150.), facts, &font("Helvetica", 13.), INK)?;
    let body = corpus.body(12_000);
    p.text(p.rect(220., 156., w - 580., h - 176.), &body, &font("Helvetica", 15.), INK)?;
    Ok(())
}

/// A tile of the store's page: its picture, how far it's zoomed and where on it it's centred,
/// its title, and the title's colour.
type Tile<'a> = (&'a CGImage, f64, (f64, f64), &'static str, u32);

fn store(p: &Painter<'_>, pictures: &Pictures) -> Result<()> {
    let (w, h) = (p.width, p.height);
    p.fill(p.rect(0., 0., w, h), 0xf5f5f7);
    p.fill(p.rect(0., 0., w, 44.), 0x1d1d1f);
    let nav = "Store      Mac      iPad      iPhone      Watch      Vision      AirPods      TV & Home      Entertainment      Accessories      Support";
    p.text(p.rect(w * 0.12, 14., w * 0.8, 20.), nav, &font("Helvetica", 12.), 0xf5f5f7)?;
    let gap = 12.;
    let (tile_w, tile_h) = ((w - 4. * gap) / 3., (h - 44. - 3. * gap) / 2.);
    let tiles: [Tile<'_>; 6] = [
        (&pictures.artwork, 1., (0.75, 0.62), "Autumn", 0x1d1d1f),
        (&pictures.icon, 1., (0.5, 0.5), "Koyo", 0xf5f5f7),
        (&pictures.artwork, 1.2, (0.3, 0.5), "Brush", 0x1d1d1f),
        (&pictures.icon, 1., (0.35, 0.65), "Ink", 0xf5f5f7),
        (&pictures.artwork, 1., (0.5, 0.12), "Paper", 0x1d1d1f),
        (&pictures.artwork, 1.2, (0.62, 0.78), "Leaf", 0x1d1d1f),
    ];
    for (index, (image, zoom, focus, title, ink)) in tiles.into_iter().enumerate() {
        let (column, row) = ((index % 3) as f64, (index / 3) as f64);
        let left = gap + column * (tile_w + gap);
        let top = 44. + gap + row * (tile_h + gap);
        p.photo(p.rect(left, top, tile_w, tile_h), image, zoom, focus);
        p.text(p.rect(left + 28., top + 26., tile_w - 56., 40.), title, &font("Helvetica-Bold", 32.), ink)?;
        p.text(p.rect(left + 28., top + 70., tile_w - 56., 48.), "Made by hand, kept for good.\nLearn more   Buy", &font("Helvetica", 17.), ink)?;
    }
    Ok(())
}
