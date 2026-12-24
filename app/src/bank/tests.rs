use super::*;
use studio_dsp::io::{write_wav, WavFormat};
#[test]
fn sound_library_works() -> Result<()> {
    assert_eq!(factory().len(), 297);
    for rack in racks() {
        slots(&chain(rack["id"].as_str().unwrap())?, Some(5), true)?;
    }
    let mut demo = AudioBuffer::new(44100, 2, 0);
    for id in [
        "gs:0:65",
        "gs:0:56",
        "gs:0:24",
        "gs:0:40",
        "gs:0:0",
        "gs:128:0",
        "synth:295",
    ] {
        let b = render(
            id,
            &Value::Null,
            44100,
            3.,
            &demo_notes(id.starts_with("gs:128")),
        )?;
        assert_eq!(b.frames(), 132300);
        assert!(b
            .channels
            .iter()
            .flatten()
            .all(|x| x.is_finite() && x.abs() < 1.));
        for (a, b) in demo.channels.iter_mut().zip(b.channels) {
            a.extend(b);
        }
    }
    write_wav(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/banque.wav"),
        &demo,
        WavFormat::Pcm16,
    )?;
    assert!(slots(&json!([{"autotune":{"speed":2}}]), None, false).is_err());
    assert!(plugins::install("../bad").is_err());
    if std::env::var_os("AWRA_STUDIO_CONFIG").is_some() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/banque.wav");
        let id = import(&path)?;
        let b = render(&id, &json!({"root":64}), 44100, 1., &demo_notes(false))?;
        assert_eq!(b.frames(), 44100);
        for v in [
            json!({"action":"save_sound","kind":"instrument","name":"Sax doux","id":"gs:0:65","params":{"cutoff":2500}}),
            json!({"action":"save_sound","kind":"effect","name":"Pop","chain":[{"autotune":{"speed":0.8}}]}),
        ] {
            let result = tool(&v)?;
            assert_eq!(
                lookup(result["id"].as_str().unwrap(), v["kind"] == "effect")?,
                result
            );
        }
    }
    Ok(())
}
#[test]
#[ignore = "Network, requires freshly built Windows binary and temporary settings"]
fn online_plugins() -> Result<()> {
    ensure!(
        std::env::var_os("AWRA_STUDIO_CONFIG").is_some(),
        "temporary settings"
    );
    let found = plugins::search("synth");
    println!("{found}");
    for id in [
        "ripplerx", "gate12", "time12", "filtr", "snaptune", "reevr", "qdelay",
    ] {
        let result = plugins::install(id)?;
        println!("{result}");
        let key = result["id"].as_str().unwrap();
        let p = plugins::find(key)?;
        let params = plugins::parameters(&p)?;
        assert!(!params.as_array().unwrap().is_empty());
        if id == "ripplerx" {
            let b = render(key, &Value::Null, 44100, 3., &demo_notes(false))?;
            write_wav(
                &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/ripplerx.wav"),
                &b,
                WavFormat::Pcm16,
            )?;
        } else {
            let mut chain = slots(&json!([{(key):{}}]), None, false)?;
            let manager = studio_plugins::PluginManager::new();
            let mut fx = manager
                .create_detached(&chain.remove(0), 44100., 256)
                .context("Effet absent")?;
            let mut peak = 0f32;
            let voice = crate::demo::voice(&[(60., 1.), (65., 1.), (62., 1.)], 32., 3, 96.)
                .into_sample_rate(44100);
            for input in voice.channels[0].chunks_exact(256) {
                let mut a: [f32; 256] = input.try_into().unwrap();
                let mut b = a;
                fx.process(&mut a, &mut b);
                for x in a {
                    assert!(x.is_finite());
                    peak = peak.max(x.abs());
                }
            }
            ensure!(peak > 1e-5, "Effet silencieux");
        }
    }
    Ok(())
}
