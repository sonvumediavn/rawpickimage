//! dev_bench photo.jpg sample.jpg: how long the Camera Raw panels and the match take.
use rawpick_core::develop::{self, Develop};
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let img0 = image::open(&a[1]).unwrap().to_rgb8();
    for long in [1600u32, 800] {
        let img = image::imageops::resize(&img0, if img0.width() >= img0.height() { long } else { long * img0.width() / img0.height() }, if img0.width() >= img0.height() { long * img0.height() / img0.width() } else { long }, image::imageops::FilterType::Triangle);
        let heavy: Develop = serde_json::from_str(r#"{"temp":20,"exposure":0.3,"contrast":25,"highlights":-60,"shadows":50,"whites":15,"blacks":-15,"clarity":30,"texture":20,"dehaze":20,"vibrance":30,"sat":[-30,0,0,0,0,0,0,0],"lum":[0,20,0,0,0,0,0,0],"gradeShadows":[200,30,0],"gradeHighs":[40,25,0],"sharpen":60,"vignette":-30,"grain":20,"curve":[[0,0],[0.5,0.55],[1,1]]}"#).unwrap();
        let light = Develop { exposure: 0.3, contrast: 20.0, ..Default::default() };
        for (n, d) in [("light", &light), ("heavy", &heavy)] {
            let mut x = img.clone();
            let t = Instant::now();
            develop::apply(&mut x, d);
            eprintln!("{long} {n}: {:?}", t.elapsed());
        }
        let sample = image::open(&a[2]).unwrap().to_rgb8();
        let st = develop::measure(&sample, None);
        let t = Instant::now();
        let d = develop::fit(&img, &st, None);
        eprintln!("{long} fit: {:?}", t.elapsed());
        let mut x = img.clone();
        let t = Instant::now();
        develop::apply(&mut x, &d);
        eprintln!("{long} apply fit: {:?}", t.elapsed());
    }
}
