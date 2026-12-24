use super::*;
use rustysynth::SoundFont;
use std::path::Path;
pub fn import(path: &Path) -> Result<String> {
    ensure!(
        fs::metadata(path)?.len() <= 256 << 20,
        "Fichier trop volumineux (256 Mo maximum)."
    );
    let sf = path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("sf2"));
    let data = fs::read(path)?;
    let hash = blake3::hash(&data).to_hex();
    let name = path.file_stem().context("Nom manquant")?.to_string_lossy();
    let id = format!("{}-{hash}", if sf { "sf2" } else { "sample" });
    let mut items = vec![];
    if sf {
        let bank = SoundFont::new(&mut &data[..])?;
        for preset in bank.get_presets() {
            let b = preset.get_bank_number();
            let p = preset.get_patch_number();
            if (0..256).contains(&b) && (0..128).contains(&p) {
                items.push(json!({"id":format!("{id}:{b}:{p}"),"group":format!("SF2 · {name}"),"name":preset.get_name()}));
            }
        }
        ensure!(
            !items.is_empty() && items.len() <= 4096,
            "Banque SF2 vide ou trop grande"
        );
    } else {
        ensure!(
            studio_dsp::io::is_audio_file(path),
            "Choisis un fichier audio ou SF2."
        );
        let audio = studio_dsp::io::load(path, 44100)?;
        ensure!(
            audio.duration() > 0.01 && audio.duration() <= 60.,
            "Choisis un extrait de 60 s maximum."
        );
        items.push(json!({"id":id,"group":"Échantillons","name":name,"params":{"root":60}}));
    }
    fs::create_dir_all(folder())?;
    fs::write(folder().join(&id), data)?;
    fs::write(
        folder().join(format!("{id}.index")),
        serde_json::to_vec(&items)?,
    )?;
    Ok(items[0]["id"].as_str().unwrap().into())
}
pub(super) fn data(id: &str) -> Result<std::path::PathBuf> {
    let k = id.split(':').next().unwrap();
    ensure!(
        k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        "Identifiant invalide"
    );
    Ok(folder().join(k))
}
pub(super) fn sample(
    id: &str,
    sr: u32,
    notes: &[Note],
    root: i32,
    out: &mut AudioBuffer,
) -> Result<()> {
    let path = data(id)?;
    let source = studio_dsp::io::load(&path, sr)?;
    for n in notes {
        let step = 2f64.powf((n.pitch as i32 - root) as f64 / 12.);
        let len = (n.length * sr as f64).round() as usize;
        let fade = (sr / 120).max(1) as f32;
        for (side, dst) in out.channels.iter_mut().enumerate() {
            let src = &source.channels[side.min(source.channels.len() - 1)];
            for (i, y) in dst
                .iter_mut()
                .skip((n.beat * sr as f64) as usize)
                .take(len)
                .enumerate()
            {
                let pos = i as f64 * step;
                let j = pos as usize;
                if j + 1 >= src.len() {
                    break;
                }
                let gain = (i.min(len - i) as f32 / fade).min(1.);
                *y += (src[j] + (src[j + 1] - src[j]) * pos.fract() as f32) * n.velocity * gain;
            }
        }
    }
    Ok(())
}
