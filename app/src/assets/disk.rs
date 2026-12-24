//! Disposable, local-only working copies of long imports. Files contain
//! planar f32 samples at the project rate, never project or undo state.
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use studio_dsp::AudioBuffer;

const MIB: u64 = 1024 * 1024;
const MAX_FILE: u64 = 256 * MIB;
const BUDGET: u64 = 1024 * MIB;

pub(super) fn root() -> Option<PathBuf> {
    let base = std::env::var_os("AWRA_STUDIO_CONFIG")
        .map(PathBuf::from)
        .or_else(|| dirs::cache_dir().map(|d| d.join("awra-studio")))?;
    Some(base.join("audio-cache"))
}

pub(super) struct Entry {
    path: PathBuf,
    rate: u32,
}

impl Entry {
    pub(super) fn new(dir: &Path, source: &[u8], rate: u32) -> Self {
        // Bump the format tag when the decoder or resampling filter changes.
        let mut h = blake3::Hasher::new();
        h.update(b"awra-pcm-v1");
        h.update(&rate.to_le_bytes());
        h.update(source);
        let path = dir.join(format!("{}.pcm", h.finalize().to_hex()));
        Self { path, rate }
    }

    fn digest(&self, buf: &AudioBuffer) -> blake3::Hash {
        let mut h = blake3::Hasher::new();
        h.update(self.path.file_name().unwrap().as_encoded_bytes());
        h.update(&[buf.channel_count() as u8]);
        for channel in &buf.channels {
            h.update(bytemuck::cast_slice(channel));
        }
        h.finalize()
    }

    pub(super) fn read(&self) -> Option<AudioBuffer> {
        let mut f = File::open(&self.path).ok()?;
        let mut header = [0u8; 33];
        f.read_exact(&mut header).ok()?;
        let channels = header[0] as u64;
        let size = f.metadata().ok()?.len().checked_sub(header.len() as u64)?;
        if !(1..=2).contains(&channels)
            || size == 0
            || size > MAX_FILE
            || size % (channels * 4) != 0
        {
            return None;
        }
        let mut buf =
            AudioBuffer::new(self.rate, channels as usize, (size / channels / 4) as usize);
        for ch in &mut buf.channels {
            f.read_exact(bytemuck::cast_slice_mut(ch)).ok()?;
        }
        if self.digest(&buf).as_bytes() != &header[1..] {
            return None;
        }
        Some(buf)
    }

    pub(super) fn save(&self, buf: &AudioBuffer) -> io::Result<()> {
        if buf.duration() < 10. || buf.frames() as u64 * buf.channel_count() as u64 * 4 > MAX_FILE {
            return Ok(());
        }
        let dir = self.path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let tmp = self
            .path
            .with_extension(format!("{}.tmp", studio_core::model::new_id()));
        let mut f = File::create_new(&tmp)?;
        let result = (|| {
            f.write_all(&[buf.channel_count() as u8])?;
            f.write_all(self.digest(buf).as_bytes())?;
            for ch in &buf.channels {
                f.write_all(bytemuck::cast_slice(ch))?;
            }
            drop(f);
            fs::rename(&tmp, &self.path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result?;
        prune(dir, BUDGET)
    }
}

fn prune(dir: &Path, budget: u64) -> io::Result<()> {
    let mut total = 0;
    let mut files = Vec::new();
    for file in fs::read_dir(dir)?.flatten() {
        let path = file.path();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        // A quit during a background write can leave a partial file.
        if path.extension().is_some_and(|e| e == "tmp") {
            if let Some((hash, id)) = stem.split_once('.') {
                if hash.len() == 64
                    && hash.bytes().all(|b| b.is_ascii_hexdigit())
                    && id.parse::<u64>().is_ok()
                    && file
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age.as_secs() > 86400)
                {
                    let _ = fs::remove_file(path);
                }
            }
            continue;
        }
        if stem.len() != 64 || !stem.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(meta) = file.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let Ok(time) = meta.modified() else { continue };
        if path.extension().is_some_and(|e| e == "pcm") {
            total += meta.len();
            files.push((time, meta.len(), path));
        }
    }
    files.sort_unstable_by_key(|x| x.0);
    for (_, size, path) in files {
        if total <= budget {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_replay_invalidation_repair_and_eviction() {
        let dir = std::env::temp_dir().join(format!("awra-cache-{}", studio_core::model::new_id()));
        let source = b"sample";
        let buf = AudioBuffer::from_stereo(8000, vec![0.375; 80000], vec![-0.125; 80000]);
        let entry = Entry::new(&dir, source, 8000);
        entry.save(&buf).unwrap();
        assert_eq!(entry.read().unwrap(), buf);
        assert!(Entry::new(&dir, b"replacement", 8000).read().is_none());
        assert!(Entry::new(&dir, source, 48000).read().is_none());
        let mut corrupt = fs::read(&entry.path).unwrap();
        *corrupt.last_mut().unwrap() ^= 1;
        fs::write(&entry.path, &corrupt).unwrap();
        assert!(entry.read().is_none());
        fs::write(&entry.path, &corrupt[..30]).unwrap();
        assert!(entry.read().is_none());
        entry.save(&buf).unwrap();
        assert_eq!(entry.read().unwrap(), buf);
        let unrelated = dir.join("unrelated.pcm");
        fs::write(&unrelated, b"unchanged").unwrap();
        prune(&dir, 0).unwrap();
        assert!(!entry.path.exists());
        assert_eq!(fs::read(&unrelated).unwrap(), b"unchanged");
        fs::remove_file(unrelated).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
