//! The develop sliders on the graphics card (gpu.rs) against the CPU (develop.rs), slider by
//! slider. Needs a card: a real one, or one imitated on the CPU with SVM_GPU_SOFTWARE=1 (Linux:
//! lavapipe from mesa-vulkan-drivers; GitHub's Windows machines: WARP). Without one the test says
//! so and passes, unless RAWPICK_REQUIRE_GPU is set.

use image::{imageops::FilterType, RgbImage};
use rawpick_core::develop::{self, Develop};
use rawpick_core::gpu;
use std::time::Instant;

fn card() -> bool {
    gpu::configure(gpu::Setup { on: true, data: None });
    let s = gpu::warm_up();
    println!("card: {s:?}");
    if s.gpu.is_none() {
        assert!(std::env::var_os("RAWPICK_REQUIRE_GPU").is_none(), "no graphics card: {:?}", s.note);
        println!("no graphics card ({:?}): skipped", s.note);
        return false;
    }
    true
}

fn photos() -> Vec<(&'static str, RgbImage)> {
    let nasa = image::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/chan-dung.jpg")).unwrap().to_rgb8();
    let k = (1_300_000.0 / (nasa.width() * nasa.height()) as f64).sqrt().max(1.0);
    let nasa = image::imageops::resize(&nasa, (nasa.width() as f64 * k) as u32, (nasa.height() as f64 * k) as u32, FilterType::CatmullRom);
    // An odd size: the last word of the photo holds less than four pixels.
    vec![("test", gpu::test_picture(1601, 1013)), ("nasa", nasa)]
}

fn cases() -> Vec<(&'static str, Develop)> {
    let d = Develop::default;
    let curve = vec![[0.0, 0.05], [0.3, 0.25], [0.7, 0.78], [1.0, 0.97]];
    vec![
        ("exposure", Develop { exposure: 0.8, ..d() }),
        ("exposure-", Develop { exposure: -1.2, ..d() }),
        ("temp tint", Develop { temp: 30.0, tint: -20.0, ..d() }),
        ("contrast", Develop { contrast: 40.0, ..d() }),
        ("contrast-", Develop { contrast: -35.0, ..d() }),
        ("highlights", Develop { highlights: -70.0, ..d() }),
        ("shadows", Develop { shadows: 60.0, ..d() }),
        ("whites blacks", Develop { whites: 30.0, blacks: -25.0, ..d() }),
        ("texture", Develop { texture: 50.0, ..d() }),
        ("texture-", Develop { texture: -60.0, ..d() }),
        ("clarity", Develop { clarity: 45.0, ..d() }),
        ("clarity-", Develop { clarity: -50.0, ..d() }),
        ("dehaze", Develop { dehaze: 40.0, ..d() }),
        ("dehaze-", Develop { dehaze: -40.0, ..d() }),
        ("vibrance", Develop { vibrance: 50.0, ..d() }),
        ("saturation", Develop { saturation: -40.0, ..d() }),
        ("curve", Develop { curve: curve.clone(), ..d() }),
        ("curve rgb", Develop { curve_r: curve.clone(), curve_b: vec![[0.0, 0.0], [0.5, 0.42], [1.0, 1.0]], ..d() }),
        ("hsl", Develop { hue: [20.0, -15.0, 10.0, 25.0, -20.0, 15.0, -10.0, 5.0], sat: [30.0, -20.0, 15.0, -30.0, 25.0, 10.0, -15.0, 20.0], lum: [-15.0, 20.0, -10.0, 15.0, -20.0, 10.0, 25.0, -5.0], ..d() }),
        ("grading", Develop { grade_shadows: [210.0, 40.0, -10.0], grade_highs: [40.0, 30.0, 10.0], grade_global: [120.0, 10.0, 5.0], grade_balance: -20.0, grade_blending: 80.0, ..d() }),
        ("sharpen", Develop { sharpen: 100.0, ..d() }),
        ("vignette", Develop { vignette: -50.0, ..d() }),
        ("vignette+", Develop { vignette: 40.0, ..d() }),
        ("grain", Develop { grain: 40.0, ..d() }),
        ("every slider", gpu::every_slider()),
    ]
}

#[test]
fn the_card_develops_like_the_cpu() {
    if !card() {
        return;
    }
    let mut worst = 0f64;
    for (pn, img) in photos() {
        for (cn, d) in cases() {
            let mut cpu = img.clone();
            develop::apply_on_cpu(&mut cpu, &d);
            let before = gpu::jobs();
            let mut on = img.clone();
            develop::apply(&mut on, &d);
            assert_eq!(gpu::jobs(), before + 1, "{pn} {cn}: not developed on the card");
            let (mean, far, max) = gpu::difference(&cpu, &on);
            println!("{pn:5} {cn:14} mean {mean:.4}/255  >2: {:.4}%  max {max}", far * 100.0);
            assert!(mean < 0.05 && far < 0.001, "{pn} {cn}: card and CPU differ (mean {mean}, {far} of values > 2/255, max {max})");
            worst = worst.max(mean);
        }
    }
    println!("worst mean {worst:.4}/255");
}

/// The colour steps and the effects one after the other (the render pipeline: skin work between).
#[test]
fn colour_then_effects() {
    if !card() {
        return;
    }
    let img = gpu::test_picture(1500, 1000);
    let d = gpu::every_slider();
    let mut cpu = img.clone();
    develop::apply_on_cpu(&mut cpu, &d);
    let before = gpu::jobs();
    let mut on = img.clone();
    develop::apply_colour(&mut on, &d);
    develop::effects(&mut on, &d);
    assert_eq!(gpu::jobs(), before + 2);
    let (mean, far, max) = gpu::difference(&cpu, &on);
    println!("colour, then effects: mean {mean:.4}/255  >2: {:.4}%  max {max}", far * 100.0);
    assert!(mean < 0.05 && far < 0.001);
    // A small picture stays on the CPU, and comes out the same.
    let small = gpu::test_picture(600, 400);
    let (mut a, mut b) = (small.clone(), small.clone());
    let before = gpu::jobs();
    develop::apply(&mut a, &d);
    develop::apply_on_cpu(&mut b, &d);
    assert_eq!(gpu::jobs(), before);
    assert_eq!(a, b);
}

/// How long a 24 MP photo takes, card against CPU (printed; a software card is slow).
#[test]
fn time_a_big_photo() {
    if !card() {
        return;
    }
    let img = gpu::test_picture(6000, 4000);
    let d = gpu::every_slider();
    let mut cpu = img.clone();
    let t = Instant::now();
    develop::apply_on_cpu(&mut cpu, &d);
    let cpu_s = t.elapsed().as_secs_f32();
    let mut on = img.clone();
    let t = Instant::now();
    develop::apply(&mut on, &d);
    let gpu_s = t.elapsed().as_secs_f32();
    let (mean, far, max) = gpu::difference(&cpu, &on);
    println!("24 MP, every slider: card {gpu_s:.2} s, CPU {cpu_s:.2} s; mean {mean:.4}/255  >2: {:.4}%  max {max}", far * 100.0);
    assert!(mean < 0.05 && far < 0.001);
}
