//! How long a frame's parts take, written to standard error when the `RUSTGIS_FRAME_TIMES`
//! environment variable is set (not in the browser): for finding where a slow frame's time goes.
//! Off, a lap costs a look at a flag.

/// Whether the times are written.
#[cfg(not(target_arch = "wasm32"))]
pub fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RUSTGIS_FRAME_TIMES").is_some())
}

#[cfg(target_arch = "wasm32")]
pub fn on() -> bool {
    false
}

/// A part being timed: its time is written when it ends (is dropped).
pub struct Lap {
    #[cfg(not(target_arch = "wasm32"))]
    start: Option<(std::time::Instant, String)>,
}

/// Starts timing the part `what` (when the times are written).
pub fn lap(what: impl FnOnce() -> String) -> Lap {
    #[cfg(not(target_arch = "wasm32"))]
    return Lap { start: on().then(|| (std::time::Instant::now(), what())) };
    #[cfg(target_arch = "wasm32")]
    {
        let _ = what;
        Lap {}
    }
}

impl Drop for Lap {
    fn drop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((at, what)) = self.start.take() {
            eprintln!("frame time: {what}: {:.1} ms", at.elapsed().as_secs_f64() * 1000.0);
        }
    }
}
