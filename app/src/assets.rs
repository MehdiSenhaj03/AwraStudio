//! Decoded audio of the project's assets, loaded in the background, with
//! waveform overviews for drawing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::{unbounded, Receiver, Sender};
use studio_dsp::graph::AssetStore;
use studio_dsp::{AudioBuffer, Peaks};

mod disk;

pub struct Prepared {
    pub buf: Arc<AudioBuffer>,
    peaks: Arc<Peaks>,
    cached: bool,
}

impl Prepared {
    fn new(buf: AudioBuffer, cached: bool) -> Self {
        let peaks = Arc::new(Peaks::of(&buf));
        Self {
            buf: Arc::new(buf),
            peaks,
            cached,
        }
    }

    fn load(
        path: &Path,
        rate: u32,
        cache: Option<&Path>,
    ) -> anyhow::Result<(Self, Option<disk::Entry>)> {
        // Keep large sources streaming through the decoder. Never rely on
        // filenames, project-supplied IDs or dates to decide cache validity.
        if let Some(dir) = cache.filter(|_| {
            std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 128 * 1024 * 1024)
        }) {
            let bytes = std::fs::read(path)?;
            let entry = disk::Entry::new(dir, &bytes, rate);
            if let Some(buf) = entry.read() {
                return Ok((Self::new(buf, true), None));
            }
            let buf = studio_dsp::io::load_bytes(path, bytes, rate)?;
            return Ok((Self::new(buf, false), Some(entry)));
        }
        Ok((Self::new(studio_dsp::io::load(path, rate)?, false), None))
    }
}

/// Runs only on a loader thread. Publish before writing so disk space,
/// cache maintenance and slow writes can never delay playback.
pub fn prepare(
    path: &Path,
    rate: u32,
    import: bool,
    publish: impl FnOnce(Result<Prepared, String>),
) {
    let cache = if import { disk::root() } else { None };
    match Prepared::load(path, rate, cache.as_deref()) {
        Ok((audio, entry)) => {
            let samples = audio.buf.clone();
            publish(Ok(audio));
            if let Some(entry) = entry {
                let _ = entry.save(&samples);
            }
        }
        Err(e) => publish(Err(e.to_string())),
    }
}

pub struct AssetCache {
    pub store: AssetStore,
    pub peaks: HashMap<String, Arc<Peaks>>,
    loading: HashSet<String>,
    tx: Sender<(String, Result<Prepared, String>)>,
    rx: Receiver<(String, Result<Prepared, String>)>,
    pub errors: Vec<String>,
    /// When each asset's audio arrived (its waveform fades in).
    pub loaded_at: HashMap<String, f64>,
}

impl AssetCache {
    pub fn new() -> AssetCache {
        let (tx, rx) = unbounded();
        AssetCache {
            store: AssetStore::new(),
            peaks: HashMap::new(),
            loading: HashSet::new(),
            tx,
            rx,
            errors: Vec::new(),
            loaded_at: HashMap::new(),
        }
    }

    pub fn is_loading(&self) -> bool {
        !self.loading.is_empty()
    }

    /// Starts decoding a file (no-op when loaded or loading).
    pub fn request(&mut self, id: &str, path: PathBuf, rate: u32, import: bool) {
        if self.store.contains_key(id) || self.loading.contains(id) {
            return;
        }
        self.loading.insert(id.to_string());
        let tx = self.tx.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            prepare(&path, rate, import, |result| {
                let _ = tx.send((id, result));
            })
        });
    }

    pub fn insert_prepared(&mut self, id: &str, audio: Prepared) {
        self.peaks.insert(id.to_string(), audio.peaks);
        if !audio.cached {
            self.loaded_at.insert(id.to_string(), awra::now_ms());
        } else {
            self.loaded_at.remove(id);
        }
        self.store.insert(id.to_string(), audio.buf);
    }

    /// Inserts an already decoded buffer (a fresh take).
    pub fn insert(&mut self, id: &str, buf: AudioBuffer) {
        self.insert_prepared(id, Prepared::new(buf, false));
    }

    /// Collects finished loads; true when something new arrived.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok((id, r)) = self.rx.try_recv() {
            self.loading.remove(&id);
            match r {
                Ok(buf) => {
                    self.insert_prepared(&id, buf);
                    any = true;
                }
                Err(e) => self.errors.push(e),
            }
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use studio_dsp::io::{write_wav, WavFormat};

    #[test]
    fn reopening_reuses_the_pcm_and_falls_back_to_the_source() {
        let dir = std::env::temp_dir().join(format!("awra-load-{}", studio_core::model::new_id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("beat.wav");
        let source =
            AudioBuffer::from_mono(8000, (0..81000).map(|i| (i as f32 * 0.02).sin()).collect());
        write_wav(&path, &source, WavFormat::Float32).unwrap();
        let (cold, key) = Prepared::load(&path, 16000, Some(&dir)).unwrap();
        assert!(!cold.cached);
        let entry = key.unwrap();
        entry.save(&cold.buf).unwrap();
        let (warm, key) = Prepared::load(&path, 16000, Some(&dir)).unwrap();
        assert!(warm.cached && key.is_none());
        assert_eq!(cold.buf, warm.buf);
        assert_eq!(cold.peaks.levels, warm.peaks.levels);
        let (same_rate, _) = Prepared::load(&path, 8000, Some(&dir)).unwrap();
        assert!(!same_rate.cached);
        assert_eq!(*same_rate.buf, source);
        let file = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|s| s == "pcm"))
            .unwrap();
        fs::write(&file, b"broken").unwrap();
        let (recovered, key) = Prepared::load(&path, 16000, Some(&dir)).unwrap();
        assert_eq!(recovered.buf, cold.buf);
        key.unwrap().save(&recovered.buf).unwrap();
        write_wav(&path, &AudioBuffer::new(8000, 1, 81000), WavFormat::Float32).unwrap();
        let (changed, _) = Prepared::load(&path, 16000, Some(&dir)).unwrap();
        assert!(!changed.cached);
        assert_eq!(changed.buf.peak(), 0.);
        fs::remove_file(path.clone()).unwrap();
        assert!(Prepared::load(&path, 16000, Some(&dir)).is_err());
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "Set AWRA_BENCH_AUDIO to a long import to measure and prime its local cache"]
    fn measure_reopen() {
        let path = PathBuf::from(std::env::var_os("AWRA_BENCH_AUDIO").unwrap());
        let rate = std::env::var("AWRA_BENCH_RATE")
            .unwrap_or_else(|_| "48000".into())
            .parse()
            .unwrap();
        let cache = disk::root().unwrap();
        let start = std::time::Instant::now();
        let (original, _) = Prepared::load(&path, rate, None).unwrap();
        println!("decode and waveform {:?}", start.elapsed());
        for i in 0..4 {
            let start = std::time::Instant::now();
            let (loaded, write) = Prepared::load(&path, rate, Some(&cache)).unwrap();
            println!("load {i} cached={} {:?}", loaded.cached, start.elapsed());
            if i > 0 {
                assert!(loaded.cached);
            }
            assert_eq!(loaded.buf.frames(), original.buf.frames());
            assert!(loaded.buf == original.buf && loaded.peaks.levels == original.peaks.levels);
            if let Some(entry) = write {
                entry.save(&loaded.buf).unwrap();
            }
        }
    }
}
