use super::*;
pub(super) fn racks() -> Vec<Value> {
    let mut list: Vec<Value> = serde_json::from_str(include_str!("../../bank/racks.json")).unwrap();
    for k in effects::BUILTIN {
        list.push(json!({"id":k.key(),"group":"Effets","name":effects::spec(&k).name}))
    }
    list
}
pub fn chain(id: &str) -> Result<Value> {
    let x = lookup(id, true)?;
    Ok(x.get("chain")
        .cloned()
        .unwrap_or_else(|| json!([{(id):{}}])))
}
pub fn slots(chain: &Value, key: Option<u8>, minor: bool) -> Result<Vec<EffectSlot>> {
    let rows = chain.as_array().context("Chaîne d’effets manquante")?;
    ensure!(
        (1..=12).contains(&rows.len()),
        "Choisis entre 1 et 12 effets."
    );
    let mut out = vec![];
    for row in rows {
        let obj = row.as_object().context("Effet invalide")?;
        ensure!(obj.len() == 1, "Un effet par étape");
        let (id, params) = obj.iter().next().unwrap();
        let kind = if id.starts_with("vst:") {
            let p = plugins::find(id)?;
            ensure!(p.category != "instrument", "Ce VST3 est un instrument");
            if params.as_object().is_some_and(|o| !o.is_empty()) {
                let list = plugins::parameters(&p)?;
                for key in params.as_object().unwrap().keys() {
                    ensure!(
                        list.as_array()
                            .is_some_and(|l| l.iter().any(|v| v["id"] == *key)),
                        "Paramètre VST3 inconnu · {key}"
                    );
                }
            }
            EffectKind::Plugin {
                format: p.format,
                path: p.path,
                plugin_id: p.id,
                name: p.name,
            }
        } else {
            EffectKind::from_key(id).with_context(|| format!("Effet inconnu · {id}"))?
        };
        let mut slot = EffectSlot::new(kind.clone());
        if kind == EffectKind::Autotune {
            slot = slot.with("key", key.unwrap_or(0) as f64).with(
                "scale",
                if key.is_none() {
                    2.
                } else if minor {
                    1.
                } else {
                    0.
                },
            );
        }
        for (k, v) in params.as_object().context("Paramètres invalides")? {
            let f = v.as_f64().context("Valeur numérique attendue")?;
            if kind.is_plugin() {
                ensure!(
                    k.parse::<u32>().is_ok() && (0.0..=1.0).contains(&f),
                    "Paramètre VST3 invalide"
                );
            } else {
                let s = effects::param_spec(&kind, k)
                    .with_context(|| format!("{id} · réglage inconnu {k}"))?;
                ensure!(f >= s.min && f <= s.max, "{id} · {k} hors limites")
            }
            slot = slot.with(k, f);
        }
        out.push(slot);
    }
    Ok(out)
}
