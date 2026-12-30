//! Running the app's ONNX models (faces, eyes, people, skin, the person's outline, fills…).
//!
//! ONNX Runtime (Microsoft, MIT licence) is loaded at run time from the DLLs shipped with the app;
//! nothing is linked or downloaded when building. On Windows 10/11 it runs the models on the
//! graphics card through DirectML, which works on any DirectX 12 card: Intel (built in or Arc),
//! AMD and NVIDIA. Without a usable card the big retouch models ([`Use::Alone`]) run in ONNX
//! Runtime on the CPU, 3 to 8 times faster than tract with the same results (to 1e-5), and the
//! culling models ([`Use::Shared`]), which run on every core at once (one photo per core), stay
//! in tract as before. When ONNX Runtime can't be loaded at all (a file missing, a damaged
//! install), everything runs in tract.
//!
//! The card is checked once per card and driver: a small model runs on the card and on the CPU,
//! and the card is used only if both agree and the card is not slower. A run that fails on the
//! card (driver reset, out of memory) is done again on the CPU, and that model stays there. If the
//! app ever dies while loading ONNX Runtime or checking the card (a broken driver can take the
//! whole process down), the next start notices and leaves that part out.
//!
//! Without [`configure`] (tests, the command line) everything runs in tract.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use tract_onnx::prelude::*;

/// The ONNX Runtime the app ships (scripts/fetch-ort.sh); part of the key of the card check.
pub const ORT_VERSION: &str = "1.24.4";

/// How a model is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// One run at a time that should have the whole machine (the retouch models): the card, else
    /// ONNX Runtime on every CPU core, else tract on every core.
    Alone,
    /// Runs from many threads at once, each on one core (culling: one photo per core): the card,
    /// else tract as before.
    Shared,
}

/// Where the models run, for the settings («AI chạy trên»).
#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// ONNX Runtime could be loaded.
    pub runtime: bool,
    /// The graphics card running the AI, when one does.
    pub gpu: Option<String>,
    /// The card found but not used, or the last error on it (Vietnamese).
    pub note: Option<String>,
    /// The check: one run of the small model on the card and on the CPU, in ms.
    pub gpu_ms: Option<f32>,
    pub cpu_ms: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Setup {
    /// The folder with onnxruntime.dll (libonnxruntime.so elsewhere), DirectML.dll and the C++ runtime.
    pub dir: PathBuf,
    /// The card may be used (the app's switch «Dùng card đồ hoạ cho AI»).
    pub gpu: bool,
    /// The small model the card is checked with (selfie multiclass, 16 MB).
    pub probe: Option<PathBuf>,
    /// The app's data folder: the outcome of the check is remembered there, and the marks that
    /// tell the next start that this one died while loading the runtime or checking the card.
    pub data: Option<PathBuf>,
}

/// Marks left in [`Setup::data`] while a step that could take the process down runs.
const LOADING: &str = "onnxruntime.dang-nap";
const CHECKING: &str = "card-do-hoa.dang-thu";
const MEMO: &str = "card-do-hoa.json";

/// Run `f` with the mark `name` on disk; Err when a mark from an earlier start is still there
/// (that start died inside the same step). The mark carries the app's version: an update tries
/// again.
fn guarded<T>(name: &str, f: impl FnOnce() -> T) -> Result<T, ()> {
    let Some(dir) = SETUP.get().and_then(|s| s.data.clone()) else {
        return Ok(f());
    };
    let mark = dir.join(name);
    let stamp = format!("{} {}", crate::BUILD, ORT_VERSION);
    if std::fs::read_to_string(&mark).is_ok_and(|v| v == stamp) {
        return Err(());
    }
    let _ = std::fs::write(&mark, &stamp);
    let r = f();
    let _ = std::fs::remove_file(&mark);
    Ok(r)
}

static SETUP: OnceLock<Setup> = OnceLock::new();
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Where ONNX Runtime is. Call once at start, before any model is loaded; cheap (the runtime is
/// loaded on first use, or by [`warm_up`]).
pub fn configure(setup: Setup) {
    let _ = SETUP.set(setup);
}

/// Load the runtime and check the card now (the app does it on a thread at start, so the first
/// photo does not wait for it).
pub fn warm_up() -> Status {
    let _ = gpu();
    status()
}

pub fn status() -> Status {
    let Some(rt) = runtime() else {
        let last = LAST_ERROR.lock().ok().and_then(|e| e.clone());
        return Status { note: SETUP.get().map(|_| last.unwrap_or_else(|| "không nạp được ONNX Runtime".to_string())), ..Default::default() };
    };
    let check = rt.card.as_ref().and_then(|_| CHECK.get());
    let last = LAST_ERROR.lock().ok().and_then(|e| e.clone());
    Status {
        runtime: true,
        gpu: match (&rt.card, check) {
            (Some(c), Some(k)) if k.ok => Some(c.name.clone()),
            _ => None,
        },
        note: last.or_else(|| check.and_then(|k| k.note.clone())).or_else(|| rt.note.clone()),
        gpu_ms: check.filter(|k| k.gpu_ms > 0.0).map(|k| k.gpu_ms),
        cpu_ms: check.filter(|k| k.cpu_ms > 0.0).map(|k| k.cpu_ms),
    }
}

fn note_error(e: String) {
    eprintln!("AI trên card đồ hoạ: {e}");
    if let Ok(mut l) = LAST_ERROR.lock() {
        *l = Some(e);
    }
}

// ------------------------------------------------------------------ the runtime and the card

struct Runtime {
    env: ort::environment::Environment,
    /// The card to use, if it passes the check.
    card: Option<Card>,
    /// Why there is none.
    note: Option<String>,
}

#[derive(Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Card {
    /// Index in DXGI's adapter list (DirectML's device id).
    index: i32,
    name: String,
    vendor: u32,
    device: u32,
    /// Its own memory, MB (0 for most built-in cards).
    memory: u64,
    driver: String,
}

fn runtime() -> Option<&'static Runtime> {
    static RT: OnceLock<Option<Runtime>> = OnceLock::new();
    let setup = SETUP.get()?;
    RT.get_or_init(|| match guarded(LOADING, || open(setup)) {
        Ok(Ok(r)) => Some(r),
        Ok(Err(e)) => {
            eprintln!("ONNX Runtime: {e:#}");
            None
        }
        Err(()) => {
            note_error("lần trước app dừng đột ngột khi nạp ONNX Runtime".to_string());
            None
        }
    })
    .as_ref()
}

fn library(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        dir.join("onnxruntime.dll")
    } else if cfg!(target_os = "macos") {
        dir.join("libonnxruntime.dylib")
    } else {
        dir.join("libonnxruntime.so")
    }
}

fn open(s: &Setup) -> anyhow::Result<Runtime> {
    let lib = library(&s.dir);
    anyhow::ensure!(lib.exists(), "không có {}", lib.display());
    #[cfg(windows)]
    preload(&s.dir);
    let env = ort::init_from(&lib)?.with_name("son-vu-media").with_telemetry(false).build()?;
    let (card, note) = if s.gpu { pick_card() } else { (None, Some("đã tắt dùng card đồ hoạ".to_string())) };
    Ok(Runtime { env, card, note })
}

/// What ONNX Runtime links to, from the app's own folder: DirectML always (Windows carries an old
/// DirectML 1.0 in System32 that would be picked otherwise); the Visual C++ runtime only when the
/// machine lacks part of it, and then all four files, so they match each other. A DLL already in
/// the process is what later loads by name get.
#[cfg(windows)]
fn preload(dir: &Path) {
    const CRT: [&str; 4] = ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll"];
    let system = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32"));
    if !system.is_some_and(|s| CRT.iter().all(|n| s.join(n).exists())) {
        for n in CRT {
            let _ = ort::util::preload_dylib(dir.join(n));
        }
    }
    if let Err(e) = ort::util::preload_dylib(dir.join("DirectML.dll")) {
        eprintln!("DirectML: {e}");
    }
}

/// Tests only: let Windows' software adapter (WARP) count as a card, to run DirectML on a machine
/// without one (the build servers), and skip the speed part of the check.
fn software_card() -> bool {
    std::env::var_os("SVM_GPU_SOFTWARE").is_some()
}

/// The card for the AI: a real one (not Windows' software adapter), the one with the most memory
/// of its own (the separate card in a laptop that also has a built-in one).
#[cfg(windows)]
fn pick_card() -> (Option<Card>, Option<String>) {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIDevice, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
    use windows::core::Interface;
    let mut cards = vec![];
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return (None, Some("không đọc được danh sách card đồ hoạ".to_string()));
        };
        let mut i = 0u32;
        while let Ok(a) = factory.EnumAdapters1(i) {
            if let Ok(d) = a.GetDesc1() {
                let name = String::from_utf16_lossy(&d.Description).trim_end_matches('\0').trim().to_string();
                // 0x1414: Microsoft (the software «Basic Render Driver», remote desktop adapters).
                let soft = d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || d.VendorId == 0x1414;
                if !soft || software_card() {
                    let driver = a
                        .CheckInterfaceSupport(&IDXGIDevice::IID)
                        .map(|v| {
                            let v = v as u64;
                            format!("{}.{}.{}.{}", v >> 48, (v >> 32) & 0xffff, (v >> 16) & 0xffff, v & 0xffff)
                        })
                        .unwrap_or_default();
                    cards.push(Card { index: i as i32, name, vendor: d.VendorId, device: d.DeviceId, memory: d.DedicatedVideoMemory as u64 >> 20, driver });
                }
            }
            i += 1;
        }
    }
    match cards.into_iter().max_by_key(|c| (c.memory, std::cmp::Reverse(c.index))) {
        Some(c) => (Some(c), None),
        None => (None, Some("máy không có card đồ hoạ dùng được (chỉ có card ảo của Windows)".to_string())),
    }
}

#[cfg(not(windows))]
fn pick_card() -> (Option<Card>, Option<String>) {
    (None, Some("card đồ hoạ chỉ dùng được trên Windows".to_string()))
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Check {
    key: String,
    ok: bool,
    gpu_ms: f32,
    cpu_ms: f32,
    note: Option<String>,
}

static CHECK: OnceLock<Check> = OnceLock::new();

/// The card, once it passed the check (done on first call, or read back from the memo).
fn gpu() -> Option<(&'static Runtime, &'static Card)> {
    let rt = runtime()?;
    let card = rt.card.as_ref()?;
    CHECK
        .get_or_init(|| {
            guarded(CHECKING, || check(rt, card)).unwrap_or_else(|()| Check {
                key: String::new(),
                ok: false,
                gpu_ms: 0.0,
                cpu_ms: 0.0,
                note: Some(format!("lần trước app dừng đột ngột khi thử card {}", card.name)),
            })
        })
        .ok
        .then_some((rt, card))
}

fn check(rt: &Runtime, card: &Card) -> Check {
    let setup = SETUP.get();
    let key = format!("{}|{:04x}:{:04x}|{}|{}|{}", card.name, card.vendor, card.device, card.driver, ORT_VERSION, crate::BUILD);
    let memo = setup.and_then(|s| s.data.as_ref()).map(|d| d.join(MEMO));
    if let Some(k) = memo.as_ref().and_then(|m| std::fs::read(m).ok()).and_then(|b| serde_json::from_slice::<Check>(&b).ok()) {
        if k.key == key {
            return k;
        }
    }
    let k = match setup.and_then(|s| s.probe.clone()).filter(|p| p.exists()) {
        Some(probe) => match compare(rt, card, &probe) {
            Ok((diff, gpu_ms, cpu_ms)) => {
                let (ok, note) = if !diff.is_finite() || diff > 0.02 {
                    (false, Some(format!("card {} tính sai (lệch {diff:.3})", card.name)))
                } else if gpu_ms > cpu_ms * 1.5 && !software_card() {
                    (false, Some(format!("card {} chậm hơn CPU ({gpu_ms:.0} ms so với {cpu_ms:.0} ms)", card.name)))
                } else {
                    (true, None)
                };
                Check { key, ok, gpu_ms, cpu_ms, note }
            }
            Err(e) => Check { key, ok: false, gpu_ms: 0.0, cpu_ms: 0.0, note: Some(format!("không chạy được trên card {}: {}", card.name, short(&format!("{e:#}")))) },
        },
        // Nothing to check with: trust the card (a failed run still falls back).
        None => Check { key, ok: true, gpu_ms: 0.0, cpu_ms: 0.0, note: None },
    };
    if let Some(m) = memo {
        let _ = std::fs::write(m, serde_json::to_vec_pretty(&k).unwrap_or_default());
    }
    k
}

/// An ONNX Runtime error without the source path in front: "…dml_provider_factory.cc(520)\
/// onnxruntime.dll!…: (caller: …) Exception(1) tid(990) C0262002 Specified display adapter handle
/// is invalid." → "C0262002 Specified display adapter handle is invalid."
fn short(e: &str) -> String {
    let line = e.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let tail = match line.find("Exception(") {
        Some(i) => line[i..].rsplit_once(") ").map_or(line, |(_, t)| t),
        None => line,
    };
    let mut t: String = tail.chars().take(160).collect();
    if tail.chars().count() > 160 {
        t.push('…');
    }
    t
}

/// The probe on the card and on the CPU: largest difference (relative to the output's size),
/// and the time of a second run on each.
fn compare(rt: &Runtime, card: &Card, probe: &Path) -> anyhow::Result<(f32, f32, f32)> {
    let mut gpu = gpu_session(rt, card, probe)?;
    let mut cpu = cpu_session(rt, probe)?;
    let shape = gpu.inputs().first().map(|i| fixed_shape(&i.dtype())).unwrap_or_default();
    anyhow::ensure!(!shape.is_empty(), "mô hình kiểm tra không có đầu vào cố định");
    let n: usize = shape.iter().product();
    // A smooth picture with some detail, 0–1.
    let x: Vec<f32> = (0..n).map(|i| (((i / 3) % 256) as f32 / 255.0 * 0.6 + ((i * 2654435761) >> 24 & 0xff) as f32 / 255.0 * 0.4).min(1.0)).collect();
    let input = Tensor::from_shape(&shape, &x)?;
    let timed = |s: &mut Session| -> anyhow::Result<(Vec<Tensor>, f32)> {
        run_ort(s, &[input.clone()])?;
        let t = Instant::now();
        let out = run_ort(s, &[input.clone()])?;
        Ok((out.into_vec(), t.elapsed().as_secs_f32() * 1000.0))
    };
    let (a, gpu_ms) = timed(&mut gpu)?;
    let (b, cpu_ms) = timed(&mut cpu)?;
    let mut worst = 0f32;
    for (p, q) in a.iter().zip(&b) {
        let (p, q) = (floats(p)?, floats(q)?);
        anyhow::ensure!(p.len() == q.len(), "kết quả khác kích thước");
        let span = q.iter().fold(1f32, |m, v| m.max(v.abs()));
        let d = p.iter().zip(&q).fold(0f32, |m, (u, v)| if (u - v).is_nan() { f32::INFINITY } else { m.max((u - v).abs()) });
        worst = worst.max(d / span);
    }
    Ok((worst, gpu_ms, cpu_ms))
}

fn fixed_shape(t: &ort::value::ValueType) -> Vec<usize> {
    match t {
        ort::value::ValueType::Tensor { shape, .. } if shape.iter().all(|d| *d > 0) => shape.iter().map(|d| *d as usize).collect(),
        _ => vec![],
    }
}

fn err<T>(e: ort::Error<T>) -> anyhow::Error {
    anyhow::anyhow!("{e}")
}

fn gpu_session(rt: &Runtime, card: &Card, path: &Path) -> anyhow::Result<Session> {
    let dml = ort::ep::DirectML::default().with_device_id(card.index).build().error_on_failure();
    // DirectML wants no memory pattern and one node at a time; the CPU threads only run the odd
    // node DirectML lacks.
    let mut b = Session::builder(&rt.env)?
        .with_execution_providers([dml])
        .map_err(err)?
        .with_memory_pattern(false)
        .map_err(err)?
        .with_parallel_execution(false)
        .map_err(err)?
        .with_intra_threads(2)
        .map_err(err)?
        .with_intra_op_spinning(false)
        .map_err(err)?;
    Ok(b.commit_from_file(path)?)
}

fn cpu_session(rt: &Runtime, path: &Path) -> anyhow::Result<Session> {
    let mut b = Session::builder(&rt.env)?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(err)?
        // Threads wait without spinning: the rest of the app runs on the same cores.
        .with_intra_op_spinning(false)
        .map_err(err)?;
    Ok(b.commit_from_file(path)?)
}

fn floats(t: &Tensor) -> anyhow::Result<Vec<f32>> {
    let v = t.to_plain_array_view::<f32>()?;
    Ok(match v.as_slice() {
        Some(s) => s.to_vec(),
        None => v.iter().copied().collect(),
    })
}

fn run_ort(s: &mut Session, inputs: &[Tensor]) -> anyhow::Result<TVec<Tensor>> {
    let mut vals: Vec<ort::session::SessionInputValue> = Vec::with_capacity(inputs.len());
    for t in inputs {
        let v = ort::value::Tensor::from_array((t.shape().to_vec(), floats(t)?))?;
        vals.push(v.into());
    }
    let out = s.run(vals.as_slice())?;
    let mut res = TVec::new();
    for i in 0..out.len() {
        let (shape, data) = out[i].try_extract_tensor::<f32>()?;
        let dims: Vec<usize> = shape.iter().map(|d| (*d).max(0) as usize).collect();
        res.push(Tensor::from_shape(&dims, data)?);
    }
    Ok(res)
}

// ------------------------------------------------------------------ a model

enum Cpu {
    Ort(Mutex<Session>),
    Tract(Arc<TypedRunnableModel>),
}

/// One ONNX model, on the card when there is one that passed the check.
pub struct Net {
    path: PathBuf,
    shape: Vec<usize>,
    how: Use,
    /// On the card: made on the first run (so starting the app never waits for the card).
    gpu: OnceLock<Option<Mutex<Session>>>,
    /// A run on the card failed: this model stays on the CPU.
    gpu_broken: AtomicBool,
    cpu: OnceLock<Result<Cpu, String>>,
}

impl Net {
    /// The model at `path`, fed one input of `shape` (tract needs it up front).
    pub fn load(path: &Path, shape: &[usize], how: Use) -> anyhow::Result<Net> {
        anyhow::ensure!(path.exists(), "không có mô hình {}", path.display());
        let net = Net { path: path.to_path_buf(), shape: shape.to_vec(), how, gpu: OnceLock::new(), gpu_broken: AtomicBool::new(false), cpu: OnceLock::new() };
        // Without a card, open it now, so a damaged file shows at start as it always did.
        if !net.wants_gpu() {
            net.cpu_engine()?;
        }
        Ok(net)
    }

    fn wants_gpu(&self) -> bool {
        runtime().is_some_and(|r| r.card.is_some())
    }

    fn cpu_engine(&self) -> anyhow::Result<&Cpu> {
        let c = self.cpu.get_or_init(|| {
            let ort = match (self.how, runtime()) {
                (Use::Alone, Some(rt)) => match cpu_session(rt, &self.path) {
                    Ok(s) => Some(Cpu::Ort(Mutex::new(s))),
                    Err(e) => {
                        eprintln!("ONNX Runtime ({}): {e:#}", self.path.display());
                        None
                    }
                },
                _ => None,
            };
            match ort {
                Some(c) => Ok(c),
                None => tract_model(&self.path, &self.shape).map(Cpu::Tract).map_err(|e| format!("{e:#}")),
            }
        });
        c.as_ref().map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// Where the next run goes.
    pub fn on_gpu(&self) -> bool {
        self.wants_gpu() && !self.gpu_broken.load(Ordering::Relaxed) && CHECK.get().is_some_and(|k| k.ok)
    }

    /// One run; the outputs in the model's order, as plain f32 tensors.
    pub fn run(&self, inputs: TVec<Tensor>) -> anyhow::Result<TVec<Tensor>> {
        if self.wants_gpu() && !self.gpu_broken.load(Ordering::Relaxed) {
            if let Some((rt, card)) = gpu() {
                let s = self.gpu.get_or_init(|| match gpu_session(rt, card, &self.path) {
                    Ok(s) => Some(Mutex::new(s)),
                    Err(e) => {
                        note_error(format!("lỗi trên card ({}): {e:#}", self.name()));
                        None
                    }
                });
                if let Some(s) = s {
                    let r = s.lock().map_err(|_| anyhow::anyhow!("mô hình đang lỗi")).and_then(|mut s| run_ort(&mut s, &inputs));
                    match r {
                        Ok(out) => return Ok(out),
                        Err(e) => note_error(format!("lỗi trên card ({}): {e:#}", self.name())),
                    }
                }
                self.gpu_broken.store(true, Ordering::Relaxed);
            }
        }
        match self.cpu_engine()? {
            Cpu::Ort(s) => {
                let mut s = s.lock().map_err(|_| anyhow::anyhow!("mô hình đang lỗi"))?;
                run_ort(&mut s, &inputs)
            }
            Cpu::Tract(m) => {
                let vals: TVec<TValue> = inputs.into_iter().map(|t| t.into()).collect();
                let out = if self.how == Use::Alone {
                    tract_linalg::multithread::multithread_tract_scope(tract_linalg::multithread::Executor::RayonGlobal, || m.run(vals))?
                } else {
                    m.run(vals)?
                };
                Ok(out.into_iter().map(|v| v.into_tensor()).collect())
            }
        }
    }

    fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
    }
}

fn tract_model(path: &Path, shape: &[usize]) -> anyhow::Result<Arc<TypedRunnableModel>> {
    Ok(tract_onnx::onnx().model_for_path(path)?.with_input_fact(0, f32::fact(shape).into())?.into_optimized()?.into_runnable()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without `configure` a model runs in tract, as the app always did.
    #[test]
    fn without_the_runtime_models_run_in_tract() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../models").join(crate::eyes::MODEL);
        if !p.exists() {
            return;
        }
        let net = Net::load(&p, &[1, 3, 32, 32], Use::Shared).unwrap();
        assert!(!net.on_gpu());
        let x = Tensor::from_shape(&[1, 3, 32, 32], &vec![0.5f32; 3 * 32 * 32]).unwrap();
        let out = net.run(tvec!(x)).unwrap();
        assert!(!out.is_empty());
        assert!(floats(&out[0]).unwrap().iter().all(|v| v.is_finite()));
    }
}
