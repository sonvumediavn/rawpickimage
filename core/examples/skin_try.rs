//! Load an ONNX model with tract and time one run: skin_try model.onnx side
use std::time::Instant;
use tract_onnx::prelude::*;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let side: usize = a[2].parse()?;
    let t = Instant::now();
    let model = tract_onnx::onnx().model_for_path(&a[1])?.with_input_fact(0, f32::fact([1, 3, side, side]).into())?.into_optimized()?.into_runnable()?;
    eprintln!("load {:?}", t.elapsed());
    let input: Tensor = tract_ndarray::Array4::<f32>::from_shape_fn((1, 3, side, side), |(_, c, y, x)| ((x * 7 + y * 3 + c * 11) % 255) as f32 / 127.5 - 1.0).into();
    for k in 0..4 {
        let t = Instant::now();
        let out = if k % 2 == 1 {
            tract_linalg::multithread::multithread_tract_scope(tract_linalg::multithread::Executor::RayonGlobal, || model.run(tvec!(input.clone().into())))?
        } else {
            model.run(tvec!(input.clone().into()))?
        };
        eprint!("{} ", if k % 2 == 1 { "multi" } else { "single" });
        let v = out[0].to_plain_array_view::<f32>()?;
        eprintln!("run {:?} out {:?} mean {:.4}", t.elapsed(), v.shape(), v.iter().sum::<f32>() / v.len() as f32);
    }
    Ok(())
}
