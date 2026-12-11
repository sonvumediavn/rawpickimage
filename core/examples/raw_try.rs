//! raw_try file.RAW out.jpg [long]: develop a RAW from its sensor data, timed.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let long = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(1600);
    let t = std::time::Instant::now();
    let d = rawpick_core::rawdev::develop(std::path::Path::new(&a[1]), long).expect("develop");
    eprintln!("{}x{} (full {}x{}) in {:?}", d.rgb.width(), d.rgb.height(), d.full_w, d.full_h, t.elapsed());
    d.rgb.save(&a[2]).unwrap();
}
