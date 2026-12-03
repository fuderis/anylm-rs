/// `f32` -> `f64` without the binary noise (`0.7` stays `0.7`, not `0.699999988...`).
pub fn f32_to_f64(v: f32) -> f64 {
    v.to_string().parse::<f64>().unwrap_or(v as f64)
}
