//! An agent's call runs on a worker thread; what it does to the studio goes
//! through requests answered on the UI thread. Listening (rendering and
//! analysis) happens on the worker, from snapshots.

use std::cell::Cell;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, Sender};
use serde_json::{json, Value};
use studio_ai::host::{LayoutCommand, PluginDesc, StudioHost};
use studio_analysis::Analysis;
use studio_core::model::*;
use studio_core::ops::Transaction;
use studio_dsp::graph::{render_project, render_track, AssetStore};

pub fn workspace_path(id:Id)->std::path::PathBuf{
 std::env::temp_dir().join("AwraStudio-audio").join(format!("{id:x}"))
}

pub enum Request {
    /// The passage asked for (None: the selected one).
    Analysis(Option<(f64, f64)>, Sender<(Project, AssetStore, Option<(f64, f64)>)>),
    Snapshot(Sender<(Project, AssetStore)>),
    Plugins(Sender<Vec<PluginDesc>>),
    /// The project it was made for: refused if another one was opened.
    Commit(Transaction, Option<Id>, Sender<Result<Id, String>>),
    Layout(LayoutCommand, Sender<Result<String, String>>),
    UndoAi(Sender<Result<String, String>>),
    AppState(Sender<Result<Value, String>>),
    AppAction(Value, Sender<Result<Value, String>>),
    /// A command for the interface itself (ui::remote).
    Ui(Value, Sender<Result<Value, String>>),
    /// Is something still being computed?
    Working(Sender<Value>),
    /// A call that ended, for the journal.
    Log(crate::studio::Activity),
}

pub struct ProxyHost {
    pub req: Sender<Request>,
    /// The project this call works on.
    project_id: Cell<Option<Id>>,
    cache: Option<(Project, AssetStore)>,
    analysis: Option<(Project, AssetStore, Option<(f64, f64)>)>,
}

impl ProxyHost {
    pub fn new(req: Sender<Request>) -> ProxyHost {
        ProxyHost { req, project_id: Cell::new(None), cache: None, analysis: None }
    }

    fn snapshot(&mut self) -> Result<(Project, AssetStore), String> {
        if let Some((p, assets, _)) = &self.analysis { return Ok((p.clone(), assets.clone())); }
        let (tx, rx) = bounded(1);
        self.req.send(Request::Snapshot(tx)).map_err(|_| "studio fermé".to_string())?;
        let s = rx.recv().map_err(|_| "studio fermé".to_string())?;
        self.project_id.set(self.project_id.get().or(Some(s.0.id)));
        self.cache = Some(s.clone());
        Ok(s)
    }

    fn passage(&self, audio:studio_dsp::AudioBuffer, origin:f64)->Result<studio_dsp::AudioBuffer,String>{
        if let Some((_, _, range)) = &self.analysis {
            return crop_passage(audio, origin, *range);
        }
        let state=self.ask(Request::AppState)?;
        let range=&state["selection"]["workspace"]["range"];
        if let (Some(a),Some(z))=(range["start"].as_f64(),range["end"].as_f64()){
            return crop_passage(audio, origin, Some((a,z)));
        }
        Ok(audio)
    }

    /// Waits until nothing is being computed any more.
    fn wait(&self, seconds: f64) -> Result<Value, String> {
        let limit = Instant::now() + Duration::from_secs_f64(seconds.clamp(0., 600.));
        loop {
            let (tx, rx) = bounded(1);
            self.req.send(Request::Working(tx)).map_err(|_| "studio fermé")?;
            let mut state = rx.recv().map_err(|_| "studio fermé")?;
            let done = state["working"].is_null();
            if done || Instant::now() >= limit {
                state["done"] = json!(done);
                return Ok(state);
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }

    fn ui_ask(&self, v: Value) -> Result<Value, String> {
        self.ask(|tx| Request::Ui(v, tx))
    }

    /// One command. Gestures are spread over several frames, as a hand
    /// would make them: the interface reacts between two events.
    fn ui_step(&self, v: &Value) -> Result<Value, String> {
        let pause = |ms| std::thread::sleep(Duration::from_millis(ms));
        let phase = |name: &str| {
            let mut e = v.clone();
            e["command"] = json!(name);
            e
        };
        let command = v["command"].as_str().ok_or("command attendue")?;
        match command {
            "click" | "drag" | "hover" | "scroll" | "drop" | "type" | "set" => {
                // what is scrolled out of sight comes into view first
                if self.ui_ask(phase("_reveal"))?["moved"] == true {
                    pause(50);
                }
                // panels still sliding into place: wait until the target rests
                if !v["ref"].is_null() || (command != "type" && !v["text"].is_null()) {
                    let mut last = Value::Null;
                    for _ in 0..25 {
                        let at = self.ui_ask(phase("_at"))?;
                        if at == last {
                            break;
                        }
                        last = at;
                        pause(35);
                    }
                }
            }
            _ => {}
        }
        let mut result = match command {
            "click" => self.ui_ask(phase("_click"))?,
            "drag" => {
                let to = &v["to"];
                let by = (to["dx"].as_f64(), to["dy"].as_f64());
                let relative = by != (None, None);
                if !relative && v["path"].as_array().is_none_or(|p| p.is_empty()) && ["x", "ref", "text"].iter().all(|k| to[*k].is_null()) {
                    return Err("to attendu : {x, y}, {dx, dy}, {ref} ou {text} ; ou path : [[x, y], …]".into());
                }
                let mut way = vec![];
                for p in v["path"].as_array().into_iter().flatten() {
                    way.push(self.ui_ask(json!({"command": "_at", "window": v["window"], "panel": v["panel"], "ref": v["ref"], "x": p[0], "y": p[1]}))?);
                }
                if relative {
                    let mut at = v.clone();
                    at["command"] = json!("_at");
                    let at = self.ui_ask(at)?;
                    let plus = |k: &str, d: Option<f64>| at[k].as_f64().unwrap_or(0.) + d.unwrap_or(0.);
                    way.push(json!({"x": plus("x", by.0), "y": plus("y", by.1)}));
                } else if to.is_object() {
                    let mut to = to.clone();
                    to["command"] = json!("_at");
                    // plain x,y in `to` are in the same space as the start
                    for k in ["window", "panel", "ref"] {
                        if to.get(k).is_none() && to.get("text").is_none() && !v[k].is_null() {
                            to[k] = v[k].clone();
                        }
                    }
                    way.push(self.ui_ask(to)?);
                }
                let mut e = phase("_drag");
                e["way"] = json!(way);
                self.ui_ask(e)?
            }
            _ => self.ui_ask(v.clone())?,
        };
        if matches!(command, "click" | "drag" | "hover" | "scroll" | "drop" | "type" | "set" | "key" | "files" | "window") {
            // the panels refresh, menus and dialogs open
            pause(90);
            let after = self.ui_ask(json!({"command": "_after"}))?;
            if !result.is_object() {
                result = json!({});
            }
            for (k, x) in after.as_object().into_iter().flatten() {
                result[k] = x.clone();
            }
        }
        Ok(result)
    }

    fn ask<T>(&self, make: impl FnOnce(Sender<Result<T, String>>) -> Request) -> Result<T, String> {
        let (tx, rx) = bounded(1);
        self.req.send(make(tx)).map_err(|_| "studio fermé".to_string())?;
        rx.recv().map_err(|_| "studio fermé".to_string())?
    }
}

fn crop_passage(audio: studio_dsp::AudioBuffer, origin: f64, range: Option<(f64,f64)>) -> Result<studio_dsp::AudioBuffer,String> {
    let Some((a,z)) = range else { return Ok(audio) };
    let start = (a-origin).max(0.);
    let end = (z-origin).min(audio.duration());
    if end <= start { return Err("Piste hors du passage sélectionné.".into()); }
    Ok(audio.slice(start,end-start))
}

fn is_vocal(p: &Project, id: Id) -> bool {
    p.track(id).is_some_and(|t| t.kind != TrackKind::Instrumental)
}

impl StudioHost for ProxyHost {
    fn begin_analysis(&mut self, range: Option<(f64, f64)>) -> Result<(), String> {
        let (tx, rx) = bounded(1);
        self.req.send(Request::Analysis(range, tx)).map_err(|_| "studio fermé")?;
        self.analysis = Some(rx.recv().map_err(|_| "studio fermé")?);
        Ok(())
    }
    fn end_analysis(&mut self) { self.analysis = None; }
    fn project(&self) -> Project {
        if let Some((p,_,_)) = &self.analysis { return p.clone(); }
        let (tx, rx) = bounded(1);
        if self.req.send(Request::Snapshot(tx)).is_ok() {
            if let Ok((p, _)) = rx.recv() {
                self.project_id.set(self.project_id.get().or(Some(p.id)));
                return p;
            }
        }
        self.cache.as_ref().map(|c| c.0.clone()).unwrap_or_default()
    }

    fn analyze_track(&mut self, track: Id, processed: bool) -> Result<Analysis, String> {
        let (p, assets) = self.snapshot()?;
        let buf = render_track(&p, &assets, track, processed, None).ok_or("cette piste est vide")?;
        // render_track starts at the first clip, whereas workspace times are absolute.
        let origin = p.track(track).unwrap().clips.iter().map(|c|c.start).fold(f64::MAX, f64::min);
        Ok(studio_analysis::analyze(&self.passage(buf,origin)?, is_vocal(&p, track)))
    }

    fn analyze_mix(&mut self) -> Result<Analysis, String> {
        let (p, assets) = self.snapshot()?;
        if p.duration() <= 0.0 {
            return Err("le projet est vide".into());
        }
        Ok(studio_analysis::analyze(&self.passage(render_project(&p, &assets, None),0.)?, false))
    }

    fn analyze_reference(&mut self, reference: Id) -> Result<Analysis, String> {
        let (p, assets) = self.snapshot()?;
        let r = p.references.iter().find(|r| r.id == reference).ok_or("référence introuvable")?;
        let buf = assets.get(&r.asset).ok_or("la référence est encore en chargement")?;
        let d = buf.duration();
        let b = if let Some((a,z)) = r.range.filter(|(a,z)| *a>=0.0 && *z > *a && *z<=d+0.001) {
            buf.slice(a,z-a)
        } else if d > 70.0 { buf.slice(d / 2.0 - 30.0, 60.0) } else { (**buf).clone() };
        Ok(studio_analysis::analyze(&b, true))
    }

    fn measure_lufs(&mut self, project: &Project) -> Result<f64, String> {
        let assets = match &self.cache {
            Some(c) => c.1.clone(),
            None => self.snapshot()?.1,
        };
        let b = self.passage(render_project(project, &assets, None),0.)?;
        let (l, r) = b.lr();
        Ok(studio_dsp::loudness::integrated(&[l, r], b.sample_rate))
    }

    fn commit(&mut self, tx: Transaction) -> Result<Id, String> {
        let project = self.project_id.get();
        self.ask(|s| Request::Commit(tx, project, s))
    }

    fn layout(&mut self, cmd: LayoutCommand) -> Result<String, String> {
        self.ask(|s| Request::Layout(cmd, s))
    }

    fn plugins(&self) -> Vec<PluginDesc> {
        let (tx, rx) = bounded(1);
        let mut list = self.req.send(Request::Plugins(tx)).ok().and_then(|_| rx.recv().ok()).unwrap_or_default();
        for p in crate::plugins::known(){if !list.iter().any(|d|d.id==p.id){list.push(crate::studio::to_ai_desc(&p));}}
        list
    }

    fn ui(&mut self, v: &Value) -> Result<Value, String> {
        if let Some(steps) = v["steps"].as_array() {
            let mut done = vec![];
            for (i, step) in steps.iter().enumerate() {
                match self.ui_step(step) {
                    Ok(r) => done.push(r),
                    Err(e) => return Err(json!({"failed_step": i, "error": e, "done": done}).to_string()),
                }
            }
            return Ok(json!({"steps": done}));
        }
        self.ui_step(v)
    }

    fn undo_ai(&mut self) -> Result<String, String> {
        self.ask(Request::UndoAi)
    }

    fn app_state(&mut self) -> Result<Value, String> {
        let mut v = self.ask(Request::AppState)?;
        // the devices are listed here, off the interface's thread
        let d = studio_engine::list_devices();
        if let Some(a) = v.get_mut("audio").and_then(|a| a.as_object_mut()) {
            a.insert("available_inputs".into(), json!(d.inputs));
            a.insert("available_outputs".into(), json!(d.outputs));
            a.insert("system_input".into(), json!(d.default_input));
            a.insert("system_output".into(), json!(d.default_output));
        }
        Ok(v)
    }

    fn app_action(&mut self, action: &Value) -> Result<Value, String> {
        if matches!(action["action"].as_str(),Some("read_melody"|"render_sources")){
            let state=self.ask(Request::AppState)?;
            let mut workspace=state["selection"]["workspace"].clone();
            let (p,assets)=self.snapshot()?;
            if let Some(names)=action["tracks"].as_array(){
                workspace["tracks"]=names.iter().filter_map(|n|n.as_str().map(String::from).or_else(||n.as_u64().map(|n|n.to_string())))
                    .map(|n|match studio_ai::tools::resolve_track(&p,&n){
                        Some(studio_core::ops::Target::Track(id))=>Ok(json!({"id":id.to_string()})),
                        _=>Err(format!("piste « {n} » introuvable")),
                    }).collect::<Result<Vec<_>,String>>()?.into();
            }
            if let (Some(a),Some(z))=(action["start"].as_f64(),action["end"].as_f64()){
                workspace["range"]=json!({"start":a,"end":z});
            }
            let a=workspace["range"]["start"].as_f64().unwrap_or(0.);
            let render=action["action"]=="render_sources";
            let z=workspace["range"]["end"].as_f64().unwrap_or(p.duration()).min(a+if render{600.}else{60.});
            if z<=a{return Err("Sélectionne un passage enregistré.".into())}
            let mut tracks=vec![];
            for t in workspace["tracks"].as_array().into_iter().flatten().take(8){
                let Some(id)=t["id"].as_str().and_then(|s|s.parse::<Id>().ok())else{continue};
                let Some(track)=p.track(id).filter(|t|render||t.kind!=TrackKind::Instrumental)else{continue};
                let audio=crate::create::raw(&p,&assets,id,(a,z));
                if render{
                    let dir=workspace_path(p.id);
                    std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
                    let path=dir.join(format!("take-{:x}.wav",new_id()));
                    studio_dsp::io::write_wav(&path,&audio,studio_dsp::io::WavFormat::Pcm24).map_err(|e|e.to_string())?;
                    tracks.push(json!({"source":track.name,"wav":path}));continue;
                }
                let notes=studio_dsp::backing::transcribe(&audio,studio_dsp::backing::Sound::Lead);
                let beat=|t:f64|(t*p.bpm/60.*1000.).round()/1000.;
                let rows=notes.iter().take(128).map(|n|json!([beat(n.beat),beat(n.length),n.pitch,(n.velocity*160.).round()/100.])).collect::<Vec<_>>();
                tracks.push(json!({"source":track.name,"notes":rows,"total":notes.len()}));
            }
            if tracks.is_empty(){return Err("Sélectionne une piste adaptée.".into())}
            return Ok(json!({"range_seconds":[a,z],"format":if render{"wav"}else{"[onset_beats,duration_beats,midi,velocity]"},"tracks":tracks}));
        }
        if action["action"] == "wait" {
            return self.wait(action["seconds"].as_f64().unwrap_or(60.));
        }
        if let Some(r) = crate::appctl::worker_action(action) {
            return r;
        }
        let result=self.ask(|tx| Request::AppAction(action.clone(),tx))?;
        if action["action"]=="pitch_editor" && action["command"]=="open" {
            // Wait on the worker, never on the UI thread.
            let mut state=result["state"].clone();
            let start=std::time::Instant::now();
            while state["busy"]==true && start.elapsed().as_secs()<30 {
                std::thread::sleep(std::time::Duration::from_millis(80));
                state=self.ask(|tx|Request::AppAction(json!({"action":"pitch_editor","command":"status"}),tx))?;
            }
            if state["busy"]==true{return Err("Analyse encore en cours, consulte status.".into())}
            if state["current"]["track"]!=result["requested"][0] || state["current"]["span"]!=result["requested"][1] {
                return Err("Analyse non disponible. Vérifie la voix et le passage.".into())
            }
            return Ok(state)
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_track_uses_project_time_and_preserves_partial_overlap() {
        let audio = || studio_dsp::AudioBuffer::from_mono(1000, vec![0.4; 9800]);
        for (start, end, len) in [(15.,24.8,9.8),(10.,17.,2.),(22.,30.,2.8)] {
            let b = crop_passage(audio(), 15., Some((start,end))).unwrap();
            assert!((b.duration()-len).abs()<0.002);
        }
        assert!(crop_passage(audio(),15.,Some((0.,10.))).is_err());
    }

    #[test]
    fn mix_diagnostic_includes_late_preview_tracks_and_reports_solos() {
        let st=crate::tests::studio("Orchestre");
        let mut p=st.doc.project.clone();
        p.tracks.truncate(2);
        p.tracks[0].solo=true;
        p.tracks[1].clips[0].start=15.;
        p.tracks[1].name="Essai".into();
        let mut extra=p.tracks[1].clone();
        extra.id=new_id();
        extra.name="Orchestre".into();
        p.tracks.push(extra);
        let (tx,rx)=bounded(1);
        let mut host=ProxyHost::new(tx);
        let worker=std::thread::spawn(move || {
            let Request::Analysis(_,reply)=rx.recv().unwrap() else {panic!()};
            reply.send((p,st.assets.store.clone(),Some((15.,24.8)))).unwrap();
        });
        let result=studio_ai::tools::execute("analyze_mix",&json!({}),&mut host);
        worker.join().unwrap();
        let v:Value=serde_json::from_str(&result.output).unwrap();
        let tracks=v["tracks"].as_array().unwrap();
        assert_eq!(tracks.len(),3);
        assert_eq!(tracks[2]["track"],"Orchestre");
        assert_eq!(tracks[2]["in_mix"],false);
        assert!(host.analysis.is_none());
    }
}
