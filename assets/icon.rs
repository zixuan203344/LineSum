//! A rounded summation sign and two result bars, independent of the product
//! name. Work in a 64-unit square and supersample each target size.
use std::{fs, path::Path};

type Color = [u8; 3];
fn mix(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| {
        (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t.clamp(0., 1.)).round() as u8
    })
}

fn mark(x: f32, y: f32, doc: bool) -> Option<Color> {
    // Reflect across the midline and project onto the diagonal from the
    // apex to the left end of the arm. Rounded caps join both strokes.
    let dy = (y - 32.).abs();
    let dx = x - 29.;
    let t = ((16. * dy - 14. * dx) / (16. * 16. + 14. * 14.)).clamp(0., 1.);
    let diagonal = (dx + 14. * t).hypot(dy - 16. * t);
    let arm = (x - x.clamp(15., 37.)).hypot(dy - 16.);
    if diagonal.min(arm) <= 4. {
        return Some(if doc { [48, 54, 138] } else { [249, 252, 255] });
    }
    // A full pixel of clear space remains between the two bars at 16 px.
    let bar = x - x.clamp(40., 52.);
    if bar.hypot(dy - 6.) <= 3.5 {
        return Some(if doc {
            [0, 135, 135]
        } else {
            mix([134, 255, 221], [50, 220, 212], (y - 22.5) / 19.)
        });
    }
    None
}

fn sample(x: f32, y: f32, doc: bool) -> Option<Color> {
    if doc {
        if x - y > 35. {
            return None;
        }
        let r = (x - x.clamp(14., 50.)).hypot(y - y.clamp(9., 55.));
        if r > 7. {
            return None;
        }
        if r > 5.4 || x - y > 33.5 {
            return Some([77, 91, 167]);
        }
        if x > 37. && y < 22. {
            return Some(mix([88, 98, 199], [122, 157, 238], (x - 37.) / 20.));
        }
        mark((x - 32.) / 0.72 + 32., (y - 38.) / 0.72 + 32., true)
            .or_else(|| Some(mix([255, 255, 255], [210, 229, 255], y / 64.)))
    } else {
        let r = (x - x.clamp(16., 48.)).hypot(y - y.clamp(16., 48.));
        if r > 14.5 {
            return None;
        }
        if let Some(color) = mark(x, y, false) {
            return Some(color);
        }
        let t = (x * 0.42 + y * 0.77) / 68.;
        let base = mix([96, 93, 225], [32, 34, 99], t);
        let soft = mix(
            base,
            [34, 109, 172],
            (1. - (x - 58.).hypot(y - 57.) / 43.) * 0.76,
        );
        Some(mix(soft, [192, 232, 255], (r - 13.3).max(0.) * 0.28))
    }
}

fn raster(size: u32, doc: bool) -> ico::IconImage {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut c = [0_u32; 3];
            let mut n = 0;
            for j in 0..4 {
                for i in 0..4 {
                    let pos =
                        |v: u32, k: u32| (v as f32 + (k as f32 + 0.5) * 0.25) * 64. / size as f32;
                    if let Some(rgb) = sample(pos(x, i), pos(y, j), doc) {
                        for k in 0..3 {
                            c[k] += u32::from(rgb[k]);
                        }
                        n += 1;
                    }
                }
            }
            out.extend(c.map(|v| (v / n.max(1)) as u8));
            out.push(((n * 255 + 8) / 16) as u8);
        }
    }
    ico::IconImage::from_rgba_data(size, size, out)
}

pub fn generate(out: &Path, name: &str) {
    let document = format!("{name}-document");
    for (stem, doc) in [(name, false), (document.as_str(), true)] {
        let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
        for size in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
            let image = raster(size, doc);
            if size == 64 && !doc {
                fs::write(out.join(format!("{stem}.rgba")), image.rgba_data()).unwrap();
            }
            if size == 256 {
                image
                    .write_png(fs::File::create(out.join(format!("{stem}.png"))).unwrap())
                    .unwrap();
            }
            dir.add_entry(ico::IconDirEntry::encode(&image).unwrap());
        }
        dir.write(fs::File::create(out.join(format!("{stem}.ico"))).unwrap())
            .unwrap();
    }
}
