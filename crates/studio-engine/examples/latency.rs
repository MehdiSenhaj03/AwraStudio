//! Opens the real sound devices and prints how fast the voice comes back,
//! shared then exclusive (microphone, then microphone and output):
//! `cargo run -p studio-engine --example latency --release`
//! (AWRA_STUDIO_NO_WASAPI_LL=1 to compare with cpal's streams on Windows).

use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use studio_core::model::Project;
use studio_dsp::graph::{AssetStore, MixGraph};
use studio_engine::{DeviceChoice, Engine};

fn main() {
    for exclusive in [0u8, 1, 2] {
        let g = MixGraph::build(&Project::new("t"), &AssetStore::new(), None, true);
        let choice = DeviceChoice { exclusive, ..Default::default() };
        let t0 = Instant::now();
        let mut e = Engine::with_devices(48000, g, &choice);
        let opened = t0.elapsed();
        std::thread::sleep(Duration::from_secs(3));
        let s = &e.shared;
        println!(
            "exclusive {exclusive} (got in {} out {}) | opened in {} ms | in {:?} {} frames | out « {} » {} frames | ring {} | dropouts in {} out {} | monitoring ≈ {:.1} ms{}",
            e.exclusive_in,
            e.exclusive_out,
            opened.as_millis(),
            e.input_name,
            s.in_period.load(Relaxed),
            e.output_name,
            s.out_period.load(Relaxed),
            s.mon_queued.load(Relaxed),
            s.mon_short.load(Relaxed),
            s.out_glitches.load(Relaxed),
            e.monitor_latency_ms(0).unwrap_or(f64::NAN),
            e.last_error.as_deref().map(|x| format!(" | {x}")).unwrap_or_default(),
        );
        e.close();
    }
}
