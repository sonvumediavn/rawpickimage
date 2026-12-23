//! The develop sliders («Màu kiểu Camera Raw»: white balance, exposure, tone, presence, curves,
//! HSL, grading, sharpening, vignette, grain) on the graphics card: develop.rs
//! [`apply_colour`](crate::develop::apply_colour) and [`effects`](crate::develop::effects) in WGSL
//! (gpu.wgsl), through wgpu. Windows uses DirectX 12, which every card of the last ten years has a
//! driver for (Intel, built in or Arc; AMD; NVIDIA); Linux Vulkan, a Mac Metal. Photos from about a
//! megapixel up go to the card (saving at full size, the previews); smaller pictures (thumbnails,
//! colour tables) stay on the CPU, where they are done before the card would have started.
//!
//! The card is used only after a check at start: a test picture with every slider on is made on the
//! card and on the CPU, and the card is used if both agree (to rounding) and the card is not slower.
//! A card the computer imitates on its CPU (no driver, remote desktop) is never used. A photo that
//! fails on the card (out of memory, a driver reset) is made on the CPU, and a lost card sends every
//! later one there too. If the app dies while starting the card (a broken driver can take the whole
//! process down), the next start leaves the card out.
//!
//! Without [`configure`] (tests, the command line) everything stays on the CPU.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use image::RgbImage;

use crate::develop::Develop;

/// Pictures smaller than this stay on the CPU.
pub const MIN_PIXELS: usize = 1 << 20;

/// Where the colour steps run, for the settings.
#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// The card that makes the colours, when one does.
    pub gpu: Option<String>,
    /// Why no card does, or the last error on it (Vietnamese).
    pub note: Option<String>,
    /// The check: the test picture on the card and on the CPU, in ms.
    pub gpu_ms: Option<f32>,
    pub cpu_ms: Option<f32>,
    /// The check is still running.
    pub checking: bool,
}

#[derive(Clone, Debug)]
pub struct Setup {
    /// The card may be used (the app's switch «Dùng card đồ hoạ»).
    pub on: bool,
    /// The app's data folder, for the mark that tells the next start that this one died while
    /// starting the card.
    pub data: Option<PathBuf>,
}

static SETUP: OnceLock<Setup> = OnceLock::new();
static STATE: OnceLock<State> = OnceLock::new();
static LOST: AtomicBool = AtomicBool::new(false);
static JOBS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

const MARK: &str = "mau-card-do-hoa.dang-thu";

/// Whether the card may be used. Call once at start; cheap (the card starts in [`warm_up`]).
pub fn configure(setup: Setup) {
    let _ = SETUP.set(setup);
}

/// Start the card and check it (the app does it on a thread at start: until it is done, photos
/// are made on the CPU).
pub fn warm_up() -> Status {
    let _ = STATE.get_or_init(start);
    status()
}

pub fn status() -> Status {
    let Some(s) = STATE.get() else {
        return Status { checking: SETUP.get().is_some_and(|s| s.on), ..Default::default() };
    };
    let last = LAST_ERROR.lock().ok().and_then(|e| e.clone());
    Status {
        gpu: s.card.as_ref().filter(|_| !LOST.load(Ordering::Relaxed)).map(|c| c.name.clone()),
        note: last.or_else(|| s.note.clone()),
        gpu_ms: s.gpu_ms,
        cpu_ms: s.cpu_ms,
        checking: false,
    }
}

/// How many pictures the card has developed (for tests).
pub fn jobs() -> usize {
    JOBS.load(Ordering::Relaxed)
}

fn note_error(e: String) {
    eprintln!("Màu trên card đồ hoạ: {e}");
    if let Ok(mut l) = LAST_ERROR.lock() {
        *l = Some(e);
    }
}

/// A card the computer imitates on its CPU is allowed only for tests (as in infer.rs).
fn software_card() -> bool {
    std::env::var_os("SVM_GPU_SOFTWARE").is_some()
}

/// Develop `img` on the card: the colour steps, the effects, or both in one go. False when the
/// card is not used for it (none, not ready yet, a small picture, an error): the CPU does it then.
pub(crate) fn develop(img: &mut RgbImage, d: &Develop, colour: bool, fx: bool) -> bool {
    let n = img.width() as usize * img.height() as usize;
    if n < MIN_PIXELS || LOST.load(Ordering::Relaxed) {
        return false;
    }
    let Some(card) = STATE.get().and_then(|s| s.card.as_ref()) else {
        return false;
    };
    let colour = colour && !crate::develop::colour_is_identity(d);
    let fx = fx && crate::develop::has_effects(d);
    if !colour && !fx {
        return true;
    }
    match card.run(img, d, colour, fx) {
        Ok(()) => {
            JOBS.fetch_add(1, Ordering::Relaxed);
            true
        }
        Err(e) => {
            note_error(format!("lỗi trên card {} ({e}), ảnh đó làm bằng CPU", card.name));
            false
        }
    }
}

// ------------------------------------------------------------------ starting and checking

struct State {
    card: Option<Card>,
    note: Option<String>,
    gpu_ms: Option<f32>,
    cpu_ms: Option<f32>,
}

impl State {
    fn off(note: Option<String>) -> State {
        State { card: None, note, gpu_ms: None, cpu_ms: None }
    }
}

fn start() -> State {
    let Some(setup) = SETUP.get() else {
        return State::off(None);
    };
    if !setup.on {
        return State::off(Some("đã tắt dùng card đồ hoạ".to_string()));
    }
    let run = || match Card::open() {
        Ok(card) => check(card),
        Err(e) => State::off(Some(e)),
    };
    let Some(dir) = setup.data.clone() else {
        return run();
    };
    // The mark carries the build: a new app tries the card again.
    let mark = dir.join(MARK);
    let stamp = format!("{} wgpu 31", crate::BUILD);
    if std::fs::read_to_string(&mark).is_ok_and(|v| v == stamp) {
        return State::off(Some("lần trước app dừng đột ngột khi thử card cho bước màu".to_string()));
    }
    let _ = std::fs::write(&mark, &stamp);
    let s = run();
    let _ = std::fs::remove_file(&mark);
    s
}

/// The test picture: every hue at every lightness and colourfulness, the ends of the range
/// (pure black, blown white), fine detail and noise.
pub fn test_picture(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let fx = x as f32 / w as f32;
        let fy = y as f32 / h as f32;
        let hue = fx * 6.0;
        let sat = ((fy * 5.0).fract() * 1.2).min(1.0);
        let val = (fy * 1.15).min(1.0);
        let k = |n: f32| {
            let t = (n + hue) % 6.0;
            val * (1.0 - sat * (t.min(4.0 - t).clamp(0.0, 1.0)))
        };
        let mut hsh = x.wrapping_mul(2654435761) ^ y.wrapping_mul(40503);
        hsh ^= hsh >> 15;
        let noise = (hsh & 31) as f32 - 15.5;
        let detail = if (x / 3 + y / 3) % 2 == 0 { 6.0 } else { -6.0 };
        let v = |c: f32| (c * 255.0 + noise + detail).round().clamp(0.0, 255.0) as u8;
        image::Rgb([v(k(5.0)), v(k(3.0)), v(k(1.0))])
    })
}

/// Every slider of the colour panels and the effects on at once, for the check.
pub fn every_slider() -> Develop {
    Develop {
        temp: 12.0,
        tint: -6.0,
        exposure: 0.3,
        contrast: 25.0,
        highlights: -45.0,
        shadows: 35.0,
        whites: 15.0,
        blacks: -12.0,
        texture: 20.0,
        clarity: 25.0,
        dehaze: 20.0,
        vibrance: 30.0,
        saturation: 10.0,
        curve: vec![[0.0, 0.0], [0.25, 0.22], [0.75, 0.8], [1.0, 1.0]],
        curve_r: vec![[0.0, 0.0], [0.5, 0.53], [1.0, 1.0]],
        curve_g: vec![[0.0, 0.02], [1.0, 0.98]],
        curve_b: vec![[0.0, 0.0], [0.5, 0.47], [1.0, 1.0]],
        hue: [10.0, -8.0, 5.0, 0.0, -12.0, 15.0, 0.0, 6.0],
        sat: [-10.0, 12.0, 0.0, 20.0, -5.0, 10.0, 8.0, 0.0],
        lum: [5.0, 8.0, -6.0, 0.0, 10.0, -10.0, 0.0, 4.0],
        grade_shadows: [220.0, 25.0, -5.0],
        grade_mids: [30.0, 10.0, 0.0],
        grade_highs: [45.0, 20.0, 5.0],
        grade_global: [0.0, 0.0, 0.0],
        grade_blending: 50.0,
        grade_balance: 10.0,
        sharpen: 60.0,
        vignette: -20.0,
        grain: 15.0,
    }
}

/// How far two developed pictures are apart: the mean difference (in 1/255) and the share of
/// values more than 2/255 apart.
pub fn difference(a: &RgbImage, b: &RgbImage) -> (f64, f64, u8) {
    let mut sum = 0u64;
    let mut far = 0u64;
    let mut max = 0u8;
    for (x, y) in a.as_raw().iter().zip(b.as_raw()) {
        let d = x.abs_diff(*y);
        sum += d as u64;
        far += (d > 2) as u64;
        max = max.max(d);
    }
    let n = a.as_raw().len().max(1) as f64;
    (sum as f64 / n, far as f64 / n, max)
}

fn check(card: Card) -> State {
    let img = test_picture(1536, 1024);
    let d = every_slider();
    let t = Instant::now();
    let mut cpu = img.clone();
    crate::develop::apply_on_cpu(&mut cpu, &d);
    let cpu_ms = t.elapsed().as_secs_f32() * 1000.0;
    // The first run on the card also makes its shaders ready: time the second.
    let mut gpu = img.clone();
    if let Err(e) = card.run(&mut gpu, &d, true, true) {
        return State::off(Some(format!("không chạy được trên card {}: {e}", card.name)));
    }
    let t = Instant::now();
    let mut gpu = img.clone();
    if let Err(e) = card.run(&mut gpu, &d, true, true) {
        return State::off(Some(format!("không chạy được trên card {}: {e}", card.name)));
    }
    let gpu_ms = t.elapsed().as_secs_f32() * 1000.0;
    let (mean, far, max) = difference(&cpu, &gpu);
    eprintln!("Màu trên card {}: {gpu_ms:.0} ms (CPU {cpu_ms:.0} ms), lệch trung bình {mean:.4}/255, {:.4}% lệch quá 2/255, nhiều nhất {max}/255", card.name, far * 100.0);
    let mut s = State { card: None, note: None, gpu_ms: Some(gpu_ms), cpu_ms: Some(cpu_ms) };
    if mean > 0.05 || far > 0.001 {
        s.note = Some(format!("card {} tính màu lệch bản CPU (trung bình {mean:.3}/255)", card.name));
    } else if gpu_ms > cpu_ms && !card.software {
        s.note = Some(format!("card {} chậm hơn CPU ({gpu_ms:.0} ms so với {cpu_ms:.0} ms)", card.name));
    } else {
        s.card = Some(card);
    }
    s
}

// ------------------------------------------------------------------ the card

/// The shader's grid: 1024 workgroups across (gpu.wgsl GX), as one dimension holds at most 65535.
const GX: usize = 1024;

const F_DEHAZE: u32 = 2;
const F_TONE: u32 = 4;
const F_LOCAL: u32 = 8;
const F_CLAR: u32 = 16;
const F_TEX: u32 = 32;
const F_LAB: u32 = 64;
const F_HSL: u32 = 128;
/// The master curve; the red, green and blue ones are the next three bits.
const F_CM: u32 = 256;
const F_SHARP: u32 = 4096;
const F_VIG: u32 = 8192;
const F_GRAIN: u32 = 16384;

struct Pipes {
    dark: wgpu::ComputePipeline,
    gather: wgpu::ComputePipeline,
    l0: wgpu::ComputePipeline,
    local: wgpu::ComputePipeline,
    clarity: wgpu::ComputePipeline,
    texture: wgpu::ComputePipeline,
    colour: wgpu::ComputePipeline,
    luma: wgpu::ComputePipeline,
    effects: wgpu::ComputePipeline,
    blur_h: wgpu::ComputePipeline,
    blur_v: wgpu::ComputePipeline,
}

struct Card {
    device: wgpu::Device,
    queue: wgpu::Queue,
    name: String,
    software: bool,
    main: wgpu::BindGroupLayout,
    blur: wgpu::BindGroupLayout,
    pipes: Pipes,
    /// Largest buffer, and largest part of one a shader may see, in bytes.
    max_buffer: u64,
    max_binding: u64,
    /// Offsets into a uniform buffer are multiples of this.
    align: u64,
    /// One photo at a time on the card: its memory is not shared out.
    one: Mutex<()>,
}

/// Errors of the calls made while `f` runs (wgpu reports them on the side).
fn caught<T>(device: &wgpu::Device, f: impl FnOnce() -> T) -> Result<T, String> {
    let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let valid = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let r = f();
    let internal = pollster::block_on(internal.pop());
    let valid = pollster::block_on(valid.pop());
    let oom = pollster::block_on(oom.pop());
    match oom.or(valid).or(internal) {
        Some(wgpu::Error::OutOfMemory { .. }) => Err("hết bộ nhớ card".to_string()),
        Some(e) => Err(e.to_string()),
        None => Ok(r),
    }
}

fn storage(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn uniform(binding: u32, dynamic: bool, size: u64) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: dynamic, min_binding_size: wgpu::BufferSize::new(size) },
        count: None,
    }
}

/// Size of the shader's uniform (struct U).
const U_SIZE: u64 = 272;

impl Card {
    fn open() -> Result<Card, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = if cfg!(windows) {
            wgpu::Backends::DX12
        } else if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        desc.flags = wgpu::InstanceFlags::empty();
        // The compiler that comes with Windows (no DLL to ship).
        desc.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
        let instance = wgpu::Instance::new(desc);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|_| "không có card đồ hoạ dùng được".to_string())?;
        let info = adapter.get_info();
        let software = info.device_type == wgpu::DeviceType::Cpu;
        if software && !software_card() {
            return Err(format!("chỉ có card giả lập bằng CPU: {}", info.name.trim()));
        }
        let name = info.name.trim().to_string();
        let limits = adapter.limits();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Son Vu Media"),
            required_limits: limits.clone(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| format!("không mở được card {name}: {e}"))?;
        // wgpu panics on an error nobody catches: note it instead (the photo goes to the CPU).
        device.on_uncaptured_error(Arc::new(|e: wgpu::Error| note_error(format!("lỗi trên card: {e}"))));
        let lost = name.clone();
        device.set_device_lost_callback(move |_, msg| {
            LOST.store(true, Ordering::Relaxed);
            note_error(format!("mất card {lost}: {msg}"));
        });
        let made = caught(&device, || {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("develop"), source: wgpu::ShaderSource::Wgsl(include_str!("gpu.wgsl").into()) });
            let main = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("develop"),
                entries: &[uniform(0, false, U_SIZE), storage(1, false), storage(2, false), storage(3, false), storage(4, false), storage(5, true), storage(6, false)],
            });
            let blur = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("blur"), entries: &[uniform(7, true, 16), storage(8, true), storage(9, false)] });
            let pipe = |layout: &wgpu::BindGroupLayout, entry: &str| {
                let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(entry), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pl),
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
            };
            let pipes = Pipes {
                dark: pipe(&main, "cs_dark"),
                gather: pipe(&main, "cs_gather"),
                l0: pipe(&main, "cs_l0"),
                local: pipe(&main, "cs_local"),
                clarity: pipe(&main, "cs_clarity"),
                texture: pipe(&main, "cs_texture"),
                colour: pipe(&main, "cs_colour"),
                luma: pipe(&main, "cs_luma"),
                effects: pipe(&main, "cs_effects"),
                blur_h: pipe(&blur, "cs_blur_h"),
                blur_v: pipe(&blur, "cs_blur_v"),
            };
            (main, blur, pipes)
        });
        let (main, blur, pipes) = made.map_err(|e| format!("card {name} không dịch được shader: {e}"))?;
        Ok(Card {
            device,
            queue,
            name,
            software,
            main,
            blur,
            pipes,
            max_buffer: limits.max_buffer_size,
            max_binding: limits.max_storage_buffer_binding_size as u64,
            align: (limits.min_uniform_buffer_offset_alignment as u64).max(16),
            one: Mutex::new(()),
        })
    }

    /// Wait for the card, at most a minute (a card that takes longer has hung).
    fn wait(&self, at: Option<wgpu::SubmissionIndex>) -> Result<(), String> {
        self.device
            .poll(wgpu::PollType::Wait { submission_index: at, timeout: Some(Duration::from_secs(60)) })
            .map(|_| ())
            .map_err(|e| format!("card không trả lời ({e})"))
    }

    /// Map `buf` (a MAP_READ buffer the submission `at` writes) once the card is done.
    fn map(&self, buf: &wgpu::Buffer, at: Option<wgpu::SubmissionIndex>) -> Result<(), String> {
        let (tx, rx) = std::sync::mpsc::channel();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.wait(at)?;
        match rx.try_recv() {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(format!("không đọc được kết quả ({e})")),
            Err(_) => Err("không đọc được kết quả".to_string()),
        }
    }

    /// The bytes of `buf`, as [`map`](Self::map).
    fn read(&self, buf: &wgpu::Buffer, at: Option<wgpu::SubmissionIndex>, f: impl FnOnce(&[u8])) -> Result<(), String> {
        self.map(buf, at)?;
        {
            let view = buf.get_mapped_range(..).map_err(|e| e.to_string())?;
            f(&view);
        }
        buf.unmap();
        Ok(())
    }

    /// The photo is changed only once the card has finished without any error.
    fn run(&self, img: &mut RgbImage, d: &Develop, colour: bool, fx: bool) -> Result<(), String> {
        let _one = self.one.lock().unwrap_or_else(|e| e.into_inner());
        let back = caught(&self.device, || self.job(img, d, colour, fx))??;
        let len = img.as_raw().len();
        {
            let view = back.get_mapped_range(..).map_err(|e| e.to_string())?;
            if view.len() < len {
                return Err("kết quả thiếu".to_string());
            }
            img.as_mut().copy_from_slice(&view[..len]);
        }
        back.unmap();
        Ok(())
    }

    /// Develop on the card; the result waits in the returned buffer, mapped.
    fn job(&self, img: &RgbImage, d: &Develop, colour: bool, fx: bool) -> Result<wgpu::Buffer, String> {
        let (w, h) = (img.width() as usize, img.height() as usize);
        let n = w * h;
        let long = w.max(h);
        let quads = n.div_ceil(4);
        let words = quads * 3;
        let local = colour && d.local_tone();
        let tone = colour && (d.contrast != 0.0 || d.whites != 0.0 || d.blacks != 0.0 || local || d.clarity != 0.0 || d.texture != 0.0);
        let dehaze = colour && d.dehaze != 0.0;
        let clarity = tone && d.clarity != 0.0;
        let texture = tone && d.texture != 0.0;
        let sharpen = fx && d.sharpen > 0.0;
        let blurs = dehaze || local || clarity || texture || sharpen;
        let plane = n as u64 * 4;
        let photo = words as u64 * 4;
        if plane.max(photo) > self.max_binding.min(self.max_buffer) {
            return Err(format!("ảnh {w}×{h} quá lớn cho card"));
        }
        let curves = [&d.curve, &d.curve_r, &d.curve_g, &d.curve_b].map(|c| crate::develop::curve_table(c));
        let mut flags = 0u32;
        if colour {
            if dehaze {
                flags |= F_DEHAZE;
            }
            if tone {
                flags |= F_TONE;
            }
            if local {
                flags |= F_LOCAL;
            }
            if clarity {
                flags |= F_CLAR;
            }
            if texture {
                flags |= F_TEX;
            }
            if d.needs_lab() {
                flags |= F_LAB;
            }
            if d.hue.iter().chain(&d.sat).chain(&d.lum).any(|v| *v != 0.0) {
                flags |= F_HSL;
            }
            for (k, c) in curves.iter().enumerate() {
                if c.is_some() {
                    flags |= F_CM << k;
                }
            }
        }
        if sharpen {
            flags |= F_SHARP;
        }
        if fx && d.vignette != 0.0 {
            flags |= F_VIG;
        }
        if fx && d.grain > 0.0 {
            flags |= F_GRAIN;
        }
        // The airlight is picked from every step-th value of the haze, as develop.rs does.
        let step = (n / 50_000).max(1);
        let samples = n.div_ceil(step);
        let mut uni = uniform_data([w as u32, h as u32, flags, n as u32], [step as u32, samples as u32, quads as u32, 0], d, long);

        let dev = &self.device;
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| dev.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size.max(16), usage, mapped_at_creation: false });
        use wgpu::BufferUsages as B;
        let ubuf = buffer("u", U_SIZE, B::UNIFORM | B::COPY_DST);
        let px = buffer("px", photo, B::STORAGE | B::COPY_DST | B::COPY_SRC);
        let pa = buffer("pa", if dehaze || sharpen { plane } else { 16 }, B::STORAGE);
        let pb = buffer("pb", if blurs { plane } else { 16 }, B::STORAGE);
        let pc = buffer("pc", if blurs { plane } else { 16 }, B::STORAGE);
        let pd = buffer("pd", if tone { plane } else { 16 }, B::STORAGE);
        let tabs = buffer("tabs", 8449 * 4, B::STORAGE | B::COPY_DST);
        let samp = buffer("samp", if dehaze { samples as u64 * 4 } else { 16 }, B::STORAGE | B::COPY_SRC);
        let bpbuf = buffer("bp", self.align * 5, B::UNIFORM | B::COPY_DST);

        // The photo's bytes, padded to whole words (four pixels to three words).
        let raw = img.as_raw();
        let whole = raw.len() / 4 * 4;
        self.queue.write_buffer(&px, 0, &raw[..whole]);
        let mut tail = raw[whole..].to_vec();
        tail.resize(photo as usize - whole, 0);
        if !tail.is_empty() {
            self.queue.write_buffer(&px, whole as u64, &tail);
        }
        let t = crate::develop::tables();
        let mut tab = vec![0f32; 8449];
        for (k, c) in curves.iter().enumerate() {
            if let Some(c) = c {
                tab[k * 1024..(k + 1) * 1024].copy_from_slice(c);
            }
        }
        tab[4096..4352].copy_from_slice(&t.to_lin);
        tab[4352..].copy_from_slice(&t.to_srgb);
        self.queue.write_buffer(&tabs, 0, &f32_bytes(&tab));
        // Blur radii (develop.rs px, retouch.rs soft_blur), one slot each.
        let r3 = |r: usize| ((r as f32 / 1.6).round().max(1.0)) as u32;
        let radii = [
            r3(crate::develop::px(long, 0.02)),
            r3(crate::develop::px(long, 0.025)),
            r3(crate::develop::px(long, 0.012)),
            r3(crate::develop::px(long, 0.0025)),
            r3(((long as f32 / 6000.0).round() as usize).max(1)),
        ];
        let mut bp = vec![0u8; (self.align * 5) as usize];
        for (k, r) in radii.iter().enumerate() {
            let at = k * self.align as usize;
            bp[at..at + 16].copy_from_slice(&u32_bytes(&[w as u32, h as u32, *r, 0]));
        }
        self.queue.write_buffer(&bpbuf, 0, &bp);
        self.queue.write_buffer(&ubuf, 0, &u32_bytes(&uni));

        let main = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("develop"),
            layout: &self.main,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: px.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: pa.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: pc.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: pd.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: tabs.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 6, resource: samp.as_entire_binding() },
            ],
        });
        let pair = |a: &wgpu::Buffer, b: &wgpu::Buffer| {
            dev.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blur"),
                layout: &self.blur,
                entries: &[
                    wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &bpbuf, offset: 0, size: wgpu::BufferSize::new(16) }) },
                    wgpu::BindGroupEntry { binding: 8, resource: a.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 9, resource: b.as_entire_binding() },
                ],
            })
        };
        // A blur of plane a or d into a or c (retouch.rs soft_blur: three box blurs, each across
        // then down): across into b, down into c, twice more, the last one down into the target.
        let (ab, db, bc, cb, ba) = if blurs { (Some(pair(&pa, &pb)), tone.then(|| pair(&pd, &pb)), Some(pair(&pb, &pc)), Some(pair(&pc, &pb)), Some(pair(&pb, &pa))) } else { (None, None, None, None, None) };
        #[derive(PartialEq)]
        enum Plane {
            A,
            C,
            D,
        }
        let blur = |pass: &mut wgpu::ComputePass, from: Plane, to: Plane, slot: usize| {
            let off = (slot as u64 * self.align) as u32;
            let first = if from == Plane::A { ab.as_ref() } else { db.as_ref() };
            let last = if to == Plane::A { ba.as_ref() } else { bc.as_ref() };
            let steps = [(first, true), (bc.as_ref(), false), (cb.as_ref(), true), (bc.as_ref(), false), (cb.as_ref(), true), (last, false)];
            for (g, across) in steps {
                let Some(g) = g else { continue };
                pass.set_pipeline(if across { &self.pipes.blur_h } else { &self.pipes.blur_v });
                pass.set_bind_group(0, g, &[off]);
                pass.dispatch_workgroups(if across { h } else { w }.div_ceil(64) as u32, 1, 1);
            }
        };
        let per = |pass: &mut wgpu::ComputePass, pipe: &wgpu::ComputePipeline, items: usize| {
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &main, &[]);
            let g = items.div_ceil(256);
            if g <= GX {
                pass.dispatch_workgroups(g as u32, 1, 1);
            } else {
                pass.dispatch_workgroups(GX as u32, g.div_ceil(GX) as u32, 1);
            }
        };

        // Dehaze first: the airlight is picked on the CPU from the haze.
        if dehaze {
            let back = buffer("samp-read", samples as u64 * 4, B::MAP_READ | B::COPY_DST);
            let mut enc = dev.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("haze") });
            {
                let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("haze"), timestamp_writes: None });
                per(&mut pass, &self.pipes.dark, n);
                blur(&mut pass, Plane::A, Plane::A, 0);
                per(&mut pass, &self.pipes.gather, samples);
            }
            enc.copy_buffer_to_buffer(&samp, 0, &back, 0, samples as u64 * 4);
            let at = self.queue.submit([enc.finish()]);
            let mut hs: Vec<f32> = Vec::new();
            self.read(&back, at, |b| hs = b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())?;
            if hs.len() != samples || hs.iter().any(|v| !v.is_finite()) {
                return Err("độ mờ sương tính sai".to_string());
            }
            hs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let air = hs[(hs.len() as f32 * 0.98) as usize].clamp(0.3, 1.0);
            uni[11] = air.to_bits();
            self.queue.write_buffer(&ubuf, 0, &u32_bytes(&uni));
        }
        let back = buffer("px-read", photo, B::MAP_READ | B::COPY_DST);
        let mut enc = dev.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("develop") });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("develop"), timestamp_writes: None });
            if tone {
                per(&mut pass, &self.pipes.l0, n);
                if local {
                    blur(&mut pass, Plane::D, Plane::C, 1);
                    per(&mut pass, &self.pipes.local, n);
                }
                if clarity {
                    blur(&mut pass, Plane::D, Plane::C, 2);
                    per(&mut pass, &self.pipes.clarity, n);
                }
                if texture {
                    blur(&mut pass, Plane::D, Plane::C, 3);
                    per(&mut pass, &self.pipes.texture, n);
                }
            }
            if colour {
                per(&mut pass, &self.pipes.colour, quads);
            }
            if fx {
                if sharpen {
                    if !colour {
                        per(&mut pass, &self.pipes.luma, n);
                    }
                    blur(&mut pass, Plane::A, Plane::C, 4);
                }
                per(&mut pass, &self.pipes.effects, quads);
            }
        }
        enc.copy_buffer_to_buffer(&px, 0, &back, 0, photo);
        let at = self.queue.submit([enc.finish()]);
        self.map(&back, at)?;
        Ok(back)
    }
}

fn f32_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn u32_bytes(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// The shader's struct U for `d`, word by word (gpu.wgsl).
fn uniform_data(size: [u32; 4], misc: [u32; 4], d: &Develop, long: usize) -> Vec<u32> {
    let mut u = vec![0u32; (U_SIZE / 4) as usize];
    u[0..4].copy_from_slice(&size);
    u[4..8].copy_from_slice(&misc);
    let mut f = |at: usize, v: &[f32]| {
        for (k, x) in v.iter().enumerate() {
            u[at + k] = x.to_bits();
        }
    };
    let g = crate::develop::gains(d);
    f(8, &[g[0], g[1], g[2], 1.0]);
    f(12, &[d.contrast / 100.0, d.highlights / 100.0, d.shadows / 100.0, d.whites / 100.0]);
    f(16, &[d.blacks / 100.0, d.clarity / 100.0, d.texture / 100.0, d.dehaze / 100.0]);
    f(20, &[d.vibrance / 100.0, d.saturation / 100.0, 0.5 + d.grade_balance / 100.0 * 0.22, 0.12 + d.grade_blending / 100.0 * 0.3]);
    f(24, &[d.sharpen / 100.0 * 1.2, d.vignette / 100.0, d.grain / 100.0 * 0.07, (long as f32 / 1500.0).max(1.0)]);
    for (k, z) in [d.grade_shadows, d.grade_mids, d.grade_highs, d.grade_global].iter().enumerate() {
        let a = crate::develop::wheel_to_ok(z[0]).to_radians();
        let s = z[1] / 100.0 * 0.07;
        let on = z[0] != 0.0 || z[1] != 0.0 || z[2] != 0.0;
        f(28 + k * 4, &[s * a.cos(), s * a.sin(), z[2] / 100.0 * 0.12, if on { 1.0 } else { 0.0 }]);
    }
    f(44, &d.hue);
    f(52, &d.sat);
    f(60, &d.lum);
    u
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_is_the_shaders_size() {
        let u = uniform_data([1, 1, 0, 1], [1, 1, 1, 0], &every_slider(), 1);
        assert_eq!(u.len() * 4, U_SIZE as usize);
    }

    #[test]
    fn without_configure_the_cpu_does_it() {
        let mut img = test_picture(1100, 1000);
        let mut cpu = img.clone();
        assert!(!develop(&mut img, &every_slider(), true, true));
        crate::develop::apply_on_cpu(&mut cpu, &every_slider());
        crate::develop::apply(&mut img, &every_slider());
        assert_eq!(img, cpu);
    }
}
