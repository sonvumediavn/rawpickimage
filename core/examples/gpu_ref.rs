//! Dev check of the GPU preview (app/ui/gpu.js) against the CPU develop; driven by
//! scripts/kiem-tra-gpu/run.js.
//!   gpu_ref dump <photo> <out.src>               the photo as the app hands it to the GPU (1600 px)
//!   gpu_ref cpu <in.src> <develop.json> <out.rgb>  the CPU's colour panels + effects of it
use anyhow::{anyhow, Context, Result};
use rawpick_core::{develop, metrics, rawdev};
use std::path::Path;

const LONG: u32 = 1600;

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("dump") if a.len() == 4 => {
            let path = Path::new(&a[2]);
            let bytes = match rawdev::decode_linear(path, LONG) {
                Ok(lin) => {
                    let img = rawdev::render(&lin, &lin.color.look(0.0, 0.0, 0.0));
                    rawdev::gpu_source(Some(&lin), &img)
                }
                Err(_) => {
                    let img = image::open(path).with_context(|| format!("{}", path.display()))?.to_rgb8();
                    let k = LONG as f32 / img.width().max(img.height()) as f32;
                    let img = if k < 1.0 {
                        metrics::resize(&img, (img.width() as f32 * k).round() as u32, (img.height() as f32 * k).round() as u32)
                    } else {
                        img
                    };
                    rawdev::gpu_source(None, &img)
                }
            };
            std::fs::write(&a[3], bytes)?;
        }
        Some("cpu") if a.len() == 5 => {
            let src = std::fs::read(&a[2])?;
            let mut d: develop::Develop = serde_json::from_str(&std::fs::read_to_string(&a[3])?)?;
            let (lin, img) = rawdev::from_gpu_source(&src).ok_or_else(|| anyhow!("not a GPU source"))?;
            let mut img = match lin {
                // As the app does: the RAW develop takes white balance and exposure, the colour
                // panels then run without them.
                Some(lin) => {
                    let img = rawdev::render(&lin, &lin.color.look(d.temp, d.tint, d.exposure));
                    (d.temp, d.tint, d.exposure) = (0.0, 0.0, 0.0);
                    img
                }
                None => img,
            };
            develop::apply_colour(&mut img, &d);
            develop::effects(&mut img, &d);
            std::fs::write(&a[4], img.as_raw())?;
            println!("{}x{}", img.width(), img.height());
        }
        _ => return Err(anyhow!("gpu_ref dump <photo> <out.src> | gpu_ref cpu <in.src> <develop.json> <out.rgb>")),
    }
    Ok(())
}
