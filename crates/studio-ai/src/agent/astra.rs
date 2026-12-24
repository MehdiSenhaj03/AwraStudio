//! Responses tool loop. A failed follow-up must never replay a completed edit.
use super::*;

pub(super) fn run(
    cfg: &ProviderConfig,
    history: &[ChatMessage],
    request: &str,
    host: &mut dyn StudioHost,
    progress: &mut dyn FnMut(&str),
) -> Result<TurnResult, String> {
    let key = if cfg.api_key.trim().is_empty()
        && cfg.base_url() == ProviderKind::OpenAi.default_base_url()
    {
        std::env::var("OPENAI_API_KEY").unwrap_or_default()
    } else {
        cfg.api_key.clone()
    };
    if key.trim().is_empty() {
        return Err("Clé OpenAI absente.".into());
    }
    let tools:Vec<Value>=definitions().into_iter().map(|t|
        json!({"type":"function","name":t.name,"description":t.description,"parameters":t.parameters,"strict":false})).collect();
    let mut input: Vec<Value> = history
        .iter()
        .skip(history.len().saturating_sub(24))
        .filter(|m| !m.text.is_empty())
        .map(|m| json!({"role":if m.role=="user"{"user"}else{"assistant"},"content":m.text}))
        .collect();
    input.push(json!({"role":"user","content":format!("{}\n\n{}",context_note(host),request)}));
    let url = format!("{}/responses", cfg.base_url());
    let mut out = TurnResult::default();
    let instructions=format!("{SYSTEM_PROMPT}\nPour une intention créative, utilise audition en priorité. Une seule préécoute à la fois. Préserve les effets existants. Le bouton Faire écouter à GPT transmet explicitement des extraits audio, ce dialogue ne reçoit que des mesures et du texte. Pour Suno, prépare seulement la description avec audition. Formule une réponse très courte en mots de musicien.");
    for _ in 0..MAX_STEPS {
        let body = json!({"model":cfg.model(),"store":false,"include":["reasoning.encrypted_content"],"parallel_tool_calls":false,
          "instructions":instructions,"tools":tools,"input":input});
        let response = ureq::post(&url)
            .timeout(Duration::from_secs(180))
            .set("authorization", &format!("Bearer {}", key.trim()))
            .send_json(body)
            .map_err(http_err)
            .and_then(|r| r.into_json::<Value>().map_err(|e| e.to_string()));
        let resp = match response {
            Ok(v) => v,
            Err(e) if out.log.is_empty() => return Err(e),
            Err(e) => {
                out.reply = format!(
                    "Réponse interrompue après une action. Vérifie le résultat dans le studio. {e}"
                );
                return Ok(out);
            }
        };
        let items = resp["output"].as_array().cloned().unwrap_or_default();
        input.extend(items.iter().cloned());
        let mut called = false;
        for item in &items {
            if item["type"] == "function_call" {
                called = true;
                let output =
                    match serde_json::from_str::<Value>(item["arguments"].as_str().unwrap_or("")) {
                        Ok(v) if v.is_object() => {
                            exec_tool(
                                item["name"].as_str().unwrap_or(""),
                                &v,
                                host,
                                &mut out,
                                progress,
                            )
                            .0
                        }
                        _ => "Arguments invalides.".into(),
                    };
                input.push(json!({"type":"function_call_output","call_id":item["call_id"],"output":output}));
            }
        }
        if !called {
            out.reply = items
                .iter()
                .flat_map(|x| x["content"].as_array().into_iter().flatten())
                .filter_map(|x| x["text"].as_str().or_else(|| x["refusal"].as_str()))
                .collect::<Vec<_>>()
                .join("\n");
            if out.reply.trim().is_empty() {
                out.reply =
                    "Aucune réponse exploitable. Vérifie le résultat avant de réessayer.".into();
            }
            return Ok(out);
        }
    }
    out.reply = "J’ai atteint la limite d’actions pour cette demande.".into();
    Ok(out)
}
