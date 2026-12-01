//! Embedded, non-sewing reference artwork. Coordinates are raw design units.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    borrow::Cow,
    io::{Cursor, Read},
    sync::Arc,
};

// Keep original compressed artwork for lossless saving. Bound decoded previews
// separately: many small references should not cost the same as large photos.
pub const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: usize = 128 * 1024 * 1024;
pub const MAX_IMAGES: usize = 128;
pub const MAX_PIXELS: u64 = 32 * 1024 * 1024;
const MAX_SIDE: u32 = 8192;
const PREVIEW_PIXELS: u64 = 8 * 1024 * 1024;
const PREVIEW_SIDE: u32 = 4096;
const MAX_PREVIEW_BYTES: usize = 128 * 1024 * 1024;
pub(super) const ATTR: &str = "data-zigzag-references";

#[derive(Clone, Debug, PartialEq)]
pub struct ReferenceImage {
    bytes: Arc<Vec<u8>>,
    pixels: Arc<Vec<u8>>,
    pixel_size: [usize; 2],
    source_size: [u32; 2],
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Clockwise rotation about the image center, degrees.
    pub angle: f64,
    pub opacity: f64,
    pub name: String,
    pub visible: bool,
}
impl ReferenceImage {
    pub fn decode(bytes: Vec<u8>) -> Result<Self> {
        anyhow::ensure!(
            !bytes.is_empty() && bytes.len() <= MAX_FILE_BYTES,
            "reference image exceeds file size limit"
        );
        let mut reader = image::ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(MAX_PIXELS * 8);
        limits.max_image_width = Some(MAX_SIDE);
        limits.max_image_height = Some(MAX_SIDE);
        reader.limits(limits);
        let (w, h) = image::ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()?
            .into_dimensions()?;
        anyhow::ensure!(
            w > 0
                && h > 0
                && w <= MAX_SIDE
                && h <= MAX_SIDE
                && u64::from(w) * u64::from(h) <= MAX_PIXELS,
            "reference image exceeds pixel limit"
        );
        let decoded = reader.decode()?;
        anyhow::ensure!(
            (decoded.width(), decoded.height()) == (w, h),
            "inconsistent reference image dimensions"
        );
        let scale = (PREVIEW_PIXELS as f64 / (u64::from(w) * u64::from(h)) as f64)
            .sqrt()
            .min(PREVIEW_SIDE as f64 / w.max(h) as f64)
            .min(1.);
        let rgba = if scale < 1. {
            decoded
                .resize(
                    (w as f64 * scale).floor().max(1.) as u32,
                    (h as f64 * scale).floor().max(1.) as u32,
                    image::imageops::FilterType::Triangle,
                )
                .to_rgba8()
        } else {
            decoded.into_rgba8()
        };
        let pixel_size = [rgba.width() as usize, rgba.height() as usize];
        Ok(Self {
            bytes: Arc::new(bytes),
            pixels: Arc::new(rgba.into_raw()),
            pixel_size,
            source_size: [w, h],
            x: 0.,
            y: 0.,
            width: 500.,
            height: 500. * h as f64 / w as f64,
            angle: 0.,
            opacity: 0.5,
            name: String::new(),
            visible: true,
        })
    }
    pub fn bytes(&self) -> &Arc<Vec<u8>> {
        &self.bytes
    }
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    pub fn pixel_size(&self) -> [usize; 2] {
        self.pixel_size
    }
    /// Original aspect ratio, independent of preview rounding.
    pub fn aspect_ratio(&self) -> f64 {
        self.source_size[0] as f64 / self.source_size[1] as f64
    }
    pub fn memory_bytes(&self) -> usize {
        self.bytes.len() + self.pixels.len()
    }
    pub fn height(&self) -> f64 {
        self.height
    }
    pub fn center(&self) -> P {
        P::new(self.x + self.width / 2., self.y + self.height() / 2.)
    }

    pub fn corners(&self) -> [P; 4] {
        let center = self.center();
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let w = self.width / 2.;
        let h = self.height() / 2.;
        [(-w, -h), (w, -h), (w, h), (-w, h)]
            .map(|(x, y)| center + P::new(x * cos - y * sin, x * sin + y * cos))
    }

    /// Fit the rotated artwork into the hoop, without changing its proportions.
    pub fn fit_to_hoop(&mut self, center: P, (w, h): (f64, f64)) {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let ratio = self.height / self.width;
        self.width = ((w * 10. / (cos.abs() + ratio * sin.abs()))
            .min(h * 10. / (sin.abs() + ratio * cos.abs()))
            * 0.95)
            .clamp(0.1_f64.max(0.1 / ratio), 100000_f64.min(100000. / ratio));
        self.height = self.width * ratio;
        self.center_at(center);
    }

    pub fn center_at(&mut self, center: P) {
        self.x = center.x - self.width / 2.;
        self.y = center.y - self.height() / 2.;
    }

    fn validate(&self) -> Result<()> {
        anyhow::ensure!(
            self.x.is_finite()
                && self.y.is_finite()
                && self.width.is_finite()
                && self.height.is_finite()
                && self.height >= 0.1
                && self.height <= 100000.
                && self.width >= 0.1
                && self.width <= 100000.
                && self.x.abs() <= 100000.
                && self.y.abs() <= 100000.
                && self.angle.is_finite()
                && (-360.0..=360.0).contains(&self.angle)
                && self.opacity.is_finite()
                && (0.0..=1.0).contains(&self.opacity),
            "invalid reference image placement"
        );
        Ok(())
    }
}
pub(super) struct LoadedReferences<'a> {
    pub images: Vec<ReferenceImage>,
    pub offset: Option<P>,
    pub xml: Cow<'a, str>,
}

pub(super) fn read(xml: &str) -> Result<LoadedReferences<'_>> {
    if !xml.contains(ATTR) {
        return Ok(LoadedReferences {
            images: Vec::new(),
            offset: None,
            xml: Cow::Borrowed(xml),
        });
    }
    let doc = roxmltree::Document::parse(xml)?;
    let mut out = Vec::new();
    let mut offset = None;
    let nodes: Vec<_> = doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("metadata") && n.attribute(ATTR).is_some())
        .collect();
    anyhow::ensure!(nodes.len() <= 1, "duplicate reference metadata");
    if let Some(n) = nodes.first() {
        anyhow::ensure!(
            n.attribute(ATTR) == Some("1"),
            "unsupported reference metadata version"
        );
        if let (Some(x), Some(y)) = (n.attribute("offset-x"), n.attribute("offset-y")) {
            let p = P::new(x.parse()?, y.parse()?);
            anyhow::ensure!(
                p.x.is_finite() && p.y.is_finite(),
                "invalid reference origin"
            );
            offset = Some(p);
        }
        let text = n.text().unwrap_or_default();
        anyhow::ensure!(
            text.len() <= MAX_TOTAL_BYTES * 2,
            "reference metadata exceeds size limit"
        );
        let values: serde_json::Value = serde_json::from_str(text)?;
        let rows = values
            .as_array()
            .ok_or_else(|| anyhow!("invalid reference metadata"))?;
        anyhow::ensure!(rows.len() <= MAX_IMAGES, "too many reference images");
        let mut total = 0;
        let mut previews = 0;
        for v in rows {
            let data = v["data"]
                .as_str()
                .ok_or_else(|| anyhow!("missing reference data"))?;
            let remaining = MAX_FILE_BYTES.min(MAX_TOTAL_BYTES - total);
            anyhow::ensure!(
                data.len() <= remaining.div_ceil(3) * 4,
                "reference image exceeds file size limit"
            );
            let bytes = STANDARD.decode(data)?;
            total += bytes.len();
            anyhow::ensure!(
                total <= MAX_TOTAL_BYTES,
                "reference images exceed total size limit"
            );
            let mut r = ReferenceImage::decode(bytes)?;
            previews += r.pixels.len();
            anyhow::ensure!(
                previews <= MAX_PREVIEW_BYTES,
                "reference previews exceed document memory limit"
            );
            let number = |k: &str| {
                v[k].as_f64()
                    .ok_or_else(|| anyhow!("invalid reference placement"))
            };
            r.x = number("x")?;
            r.y = number("y")?;
            r.width = number("width")?;
            r.height = if v.get("height").is_some() {
                number("height")?
            } else {
                r.width / r.aspect_ratio()
            };
            r.opacity = number("opacity")?;
            r.angle = if v.get("angle").is_some() {
                number("angle")?
            } else {
                0.
            };
            r.name = v["name"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(160)
                .collect();
            r.visible = v["visible"].as_bool().unwrap_or(true);
            r.validate()?;
            out.push(r);
        }
    }
    // Keep the encoded images out of the live SVG string and undo copies.
    let xml = if let Some(n) = nodes.first() {
        let range = n.range();
        let mut stripped = String::with_capacity(xml.len() - range.len());
        stripped.push_str(&xml[..range.start]);
        stripped.push_str(&xml[range.end..]);
        Cow::Owned(stripped)
    } else {
        Cow::Borrowed(xml)
    };
    Ok(LoadedReferences {
        images: out,
        offset,
        xml,
    })
}

pub(super) fn write(mut xml: String, refs: &[ReferenceImage], offset: P) -> Result<String> {
    if refs.is_empty() {
        return Ok(xml);
    }
    // Encode one row at a time rather than holding a second JSON copy of
    // every original image while constructing the SVG.
    let mut metadata = format!(
        "<metadata xmlns=\"http://www.w3.org/2000/svg\" {ATTR}=\"1\" offset-x=\"{}\" offset-y=\"{}\">[",
        offset.x, offset.y
    );
    for (i, r) in refs.iter().enumerate() {
        if i != 0 {
            metadata.push(',');
        }
        let row = serde_json::json!({
            "data": STANDARD.encode(r.bytes.as_slice()), "x":r.x, "y":r.y,
            "width":r.width, "height":r.height, "angle":r.angle, "opacity":r.opacity, "name":r.name, "visible":r.visible
        });
        metadata.push_str(&super::xml_escape(&serde_json::to_string(&row)?));
    }
    metadata.push_str("]</metadata>");
    let doc = roxmltree::Document::parse(&xml)?;
    let root = doc.root_element();
    if xml[..root.range().end].ends_with("/>") {
        let end = root.range().end;
        let qname = xml[root.range().start + 1..end]
            .split(|c: char| c.is_whitespace() || c == '/' || c == '>')
            .next()
            .unwrap_or("svg");
        let closing = format!(">{metadata}</{qname}>");
        xml.replace_range(end - 2..end, &closing);
    } else {
        let at = xml[..root.range().end]
            .rfind("</")
            .ok_or_else(|| anyhow!("missing SVG closing tag"))?;
        xml.insert_str(at, &metadata);
    }
    Ok(xml)
}

impl Document {
    pub fn import_reference(&mut self, path: &Path) -> Result<()> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take((MAX_FILE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().chars().take(160).collect())
            .unwrap_or_default();
        self.add_named_reference(bytes, name)
    }
    pub fn add_reference(&mut self, bytes: Vec<u8>) -> Result<()> {
        self.add_named_reference(bytes, String::new())
    }
    fn add_named_reference(&mut self, bytes: Vec<u8>, name: String) -> Result<()> {
        anyhow::ensure!(
            self.references.len() < MAX_IMAGES
                && self.references.iter().map(|r| r.bytes.len()).sum::<usize>() + bytes.len()
                    <= MAX_TOTAL_BYTES,
            "reference image limit exceeded"
        );
        let mut r = ReferenceImage::decode(bytes)?;
        r.name = name;
        let (w, h) = self.settings.hoop;
        r.width = (w * 10.).min(h * 10. * r.aspect_ratio()) * 0.8;
        r.height = r.width / r.aspect_ratio();
        r.x = self.offset.x - r.width / 2.;
        r.y = self.offset.y - r.height() / 2.;
        let mut refs = self.references.clone();
        refs.push(r);
        self.set_references(refs)
    }
    pub fn set_references(&mut self, refs: Vec<ReferenceImage>) -> Result<()> {
        anyhow::ensure!(
            refs.len() <= MAX_IMAGES
                && refs.iter().map(|r| r.bytes.len()).sum::<usize>() <= MAX_TOTAL_BYTES,
            "reference image limit exceeded"
        );
        anyhow::ensure!(
            refs.iter().map(|r| r.pixels.len()).sum::<usize>() <= MAX_PREVIEW_BYTES,
            "reference previews exceed document memory limit"
        );
        for r in &refs {
            r.validate()?;
        }
        if refs != self.references {
            self.references = refs;
            self.rev = next_rev();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub fn png() -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 2, image::Rgba([255, 20, 30, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }
    #[test]
    fn import_save_reopen_keeps_raw_coordinates_and_plan() {
        let mut d = Document::from_svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm"><path d="M100 100L120 110" fill="none" stroke="red"/></svg>"#, "test", None).unwrap();
        let before = d.clone();
        let plan = format!("{:?}", d.plan());
        d.add_reference(png()).unwrap();
        assert_eq!(format!("{:?}", d.shapes), format!("{:?}", before.shapes));
        assert_eq!(format!("{:?}", d.plan()), plan);
        assert_eq!(d.xml, before.xml);
        assert!(Arc::ptr_eq(
            &d.references[0].pixels,
            &d.clone().references[0].pixels
        ));
        for ext in ["pes", "dst"] {
            assert_eq!(
                crate::formats::write_format(&before.plan(), ext).unwrap(),
                crate::formats::write_format(&d.plan(), ext).unwrap(),
            );
        }
        let mut refs = d.references.clone();
        refs[0].x += 25.;
        refs[0].width = 300.;
        refs[0].height = 240.;
        refs[0].opacity = 0.7;
        refs[0].angle = 37.;
        refs[0].visible = false;
        refs[0].name = "A & B.png".into();
        d.set_references(refs).unwrap();
        let path =
            std::env::temp_dir().join(format!("zigzag-reference-{}.svg", std::process::id()));
        d.save(Some(&path)).unwrap();
        let mut reopened = Document::open(&path).unwrap();
        reopened.name = before.name.clone();
        std::fs::remove_file(path).unwrap();
        assert_eq!(reopened.references[0].bytes, d.references[0].bytes);
        assert_eq!(
            reopened.references[0].x - reopened.offset.x,
            d.references[0].x - d.offset.x
        );
        assert_eq!(reopened.references[0].width, 300.);
        assert_eq!(reopened.references[0].height, 240.);
        assert_eq!(reopened.references[0].opacity, 0.7);
        assert_eq!(reopened.references[0].angle, 37.);
        assert!(!reopened.references[0].visible);
        assert_eq!(reopened.references[0].name, "A & B.png");
        assert!(!d.xml.contains(ATTR));
        assert!(!reopened.xml.contains(ATTR));
        assert_eq!(format!("{:?}", reopened.plan()), plan);
        for ext in ["pes", "dst"] {
            assert_eq!(
                crate::formats::write_format(&before.plan(), ext).unwrap(),
                crate::formats::write_format(&reopened.plan(), ext).unwrap(),
            );
        }
        assert!(!d.to_svg().unwrap().contains("<image"));
    }
    #[test]
    fn reference_only_reopens_at_same_position() {
        let mut d = Document::empty();
        d.add_reference(png()).unwrap();
        let reopened = Document::from_svg(&d.to_svg().unwrap(), "test", None).unwrap();
        assert_eq!(
            d.references[0].x - d.offset.x,
            reopened.references[0].x - reopened.offset.x
        );
        assert!(reopened.shapes.is_empty());
    }
    #[test]
    fn foreign_empty_svg_keeps_reference_origin() {
        let mut d=Document::from_svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="-50 -50 100 100"></svg>"#,"foreign",None).unwrap();
        d.add_reference(png()).unwrap();
        let expected = d.references[0].center() - d.offset;
        let reopened = Document::from_svg(&d.to_svg().unwrap(), "foreign", None).unwrap();
        assert_eq!(reopened.references[0].center() - reopened.offset, expected);
        assert!(reopened.shapes.is_empty());
    }

    #[test]
    fn resizing_hoop_keeps_reference_position_and_proportions() {
        let mut d = Document::empty();
        d.add_reference(png()).unwrap();
        let x = d.references[0].x - d.offset.x;
        let y = d.references[0].y - d.offset.y;
        let width = d.references[0].width;
        d.settings.hoop = (180., 130.);
        let reopened = Document::from_svg(&d.to_svg().unwrap(), "test", None).unwrap();
        d.sync().unwrap();
        for doc in [&d, &reopened] {
            assert_eq!(doc.references[0].x - doc.offset.x, x);
            assert_eq!(doc.references[0].y - doc.offset.y, y);
            assert_eq!(doc.references[0].width, width);
        }
    }

    #[test]
    fn rotated_fit_stays_inside_hoop_and_preserves_aspect() {
        let mut r = ReferenceImage::decode(png()).unwrap();
        let center = P::new(321., 456.);
        for angle in [0., 27., 90., 135., -180.] {
            r.angle = angle;
            r.fit_to_hoop(center, (70., 130.));
            assert!((r.center().x - center.x).abs() < 1e-9);
            assert!((r.center().y - center.y).abs() < 1e-9);
            assert!((r.width / r.height() - 2.).abs() < 1e-9);
            for p in r.corners() {
                assert!((p.x - center.x).abs() <= 350.);
                assert!((p.y - center.y).abs() <= 650.);
            }
            let [a, b, c, _] = r.corners();
            assert!(((b - a).len() - r.width).abs() < 1e-8);
            assert!(((c - b).len() - r.height()).abs() < 1e-8);
        }
    }

    #[test]
    fn legacy_reference_without_height_preserves_native_aspect() {
        let mut d = Document::empty();
        d.add_reference(png()).unwrap();
        let svg = d.to_svg().unwrap();
        let old = svg.replace(
            &format!("&quot;height&quot;:{:?},", d.references[0].height),
            "",
        );
        assert_ne!(svg, old);
        let reopened = Document::from_svg(&old, "legacy", None).unwrap();
        assert_eq!(reopened.references[0].width, d.references[0].width);
        assert_eq!(reopened.references[0].height, d.references[0].height);
    }

    #[test]
    fn high_resolution_original_is_preserved_with_bounded_preview() {
        let mut bytes = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(5000, 1000, image::Rgba([12, 34, 56, 255]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let bytes = bytes.into_inner();
        let mut d = Document::empty();
        d.add_reference(bytes.clone()).unwrap();
        let r = &d.references[0];
        assert_eq!(r.source_size, [5000, 1000]);
        assert!(r.pixel_size[0] <= PREVIEW_SIDE as usize);
        assert!(r.pixel_size[0] * r.pixel_size[1] <= PREVIEW_PIXELS as usize);
        assert_eq!(r.aspect_ratio(), 5.);
        assert_eq!(r.bytes.as_slice(), bytes);
        let reopened = Document::from_svg(&d.to_svg().unwrap(), "large", None).unwrap();
        assert_eq!(reopened.references[0].bytes, r.bytes);
        assert_eq!(reopened.references[0].pixel_size, r.pixel_size);
    }

    #[test]
    fn many_references_roundtrip_in_stack_order() {
        let mut d = Document::empty();
        for _ in 0..32 {
            d.add_reference(png()).unwrap();
        }
        let mut refs = d.references.clone();
        for (i, r) in refs.iter_mut().enumerate() {
            r.name = format!("Reference {i}");
        }
        d.set_references(refs).unwrap();
        let reopened = Document::from_svg(&d.to_svg().unwrap(), "many", None).unwrap();
        assert_eq!(reopened.references, d.references);
    }

    #[test]
    fn invalid_images_and_limits_are_atomic() {
        let mut d = Document::empty();
        let xml = d.xml.clone();
        assert!(d.add_reference(vec![0; 100]).is_err());
        assert!(d.add_reference(vec![0; MAX_FILE_BYTES + 1]).is_err());
        assert_eq!(d.xml, xml);
        for _ in 0..MAX_IMAGES {
            d.add_reference(png()).unwrap();
        }
        let xml = d.xml.clone();
        assert!(d.add_reference(png()).is_err());
        assert_eq!(d.xml, xml);
        let mut refs = d.references.clone();
        refs[0].width = f64::NAN;
        assert!(d.set_references(refs).is_err());
        assert_eq!(d.xml, xml);
        let mut bytes = Cursor::new(Vec::new());
        image::RgbaImage::new(8193, 1)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        assert!(ReferenceImage::decode(bytes.into_inner()).is_err());
    }
}
