/// This build of the app (the commit on GitHub's build machines): marks left by a start that died
/// in a risky step (infer.rs, gpu.rs) are only trusted by the same build, so an update tries again.
pub const BUILD: &str = match option_env!("GITHUB_SHA") {
    Some(s) => s,
    None => env!("CARGO_PKG_VERSION"),
};

pub mod exif;
pub mod rating;
pub mod crop;
pub mod metrics;
pub mod preview;
#[cfg(feature = "faces")]
pub mod infer;
pub mod faces;
pub mod eyes;
pub mod faceid;
pub mod pose;
pub mod aesthetic;
pub mod scene;
pub mod keypeople;
pub mod visual;
pub mod clip;
pub mod analyze;
pub mod cull;
pub mod learn;
pub mod options;
pub mod export;
pub mod ingest;
pub mod pipeline;
pub mod lesson;
pub mod selftune;
pub mod webref;
pub mod xmp;
pub mod loupe;
pub mod convert;
pub mod meta;
pub mod retouch;
pub mod denoise;
pub mod fabric;
pub mod lut;
pub mod develop;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod rawdev;
pub mod rawcolor;
pub mod recipe;
pub mod people;
pub mod post;
pub mod mesh;
pub mod chat;
