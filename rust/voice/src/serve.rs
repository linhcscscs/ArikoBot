//! `voice serve`: requests on stdin, replies on stdout. Ends when stdin closes, so it never outlives the server.

use crate::ai::library::{self, Download};
use crate::audio::{self, Mode, Running, Shared};
use crate::dsp::Params;
use crate::hotkeys::{self, Hotkeys};
use crate::offline::{params, to_json, voice_file};
use crate::player::{self, Controls, Playback};
use crate::{cable, presets};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

enum Input {
    Line(String),
    Key(usize),
    Closed,
}

struct Sound {
    path: PathBuf,
    output: String,
    change: bool,
    volume: f32,
}

#[derive(Default)]
struct State {
    live: Option<Running>,
    /// What "toggle" starts again: the last devices used.
    last: Value,
    params: Shared<Params>,
    level: Arc<AtomicU32>,
    failure: Shared<Option<String>>,
    /// Kept apart: a bad sound file must not stop the live voice.
    play_failure: Shared<Option<String>>,
    ai_status: Shared<String>,
    /// Sounds that play at once (soundboard), and lines that wait their turn (read translations).
    sounds: Vec<Playback>,
    line: Option<Playback>,
    queue: VecDeque<Sound>,
    download: Option<Download>,
    download_error: String,
    keys: Option<Hotkeys>,
    actions: Vec<Value>,
}

fn pick<'a>(list: &'a [audio::Named], wanted: &str, default: usize) -> Result<&'a audio::Named, String> {
    if wanted.is_empty() {
        return list.get(default).ok_or_else(|| "Không thấy thiết bị âm thanh.".into());
    }
    list.iter()
        .find(|(name, _)| name == wanted)
        .ok_or_else(|| format!("Không thấy thiết bị \"{wanted}\"."))
}

fn play(sound: &Sound, current: &Shared<Params>, failure: &Shared<Option<String>>) -> Result<Playback, String> {
    let devices = audio::devices();
    let out = pick(&devices.outputs, &sound.output, devices.default_output)?;
    let controls = Controls::new(current.clone());
    controls.change_voice.store(sound.change, Ordering::Relaxed);
    controls.set_volume(sound.volume);
    player::play(&player::decode(&sound.path)?, &out.1, controls, failure.clone())
}

fn sound(v: &Value) -> Sound {
    Sound {
        path: PathBuf::from(v["path"].as_str().unwrap_or("")),
        output: v["output"].as_str().unwrap_or("").into(),
        change: v["change"].as_bool().unwrap_or(false),
        volume: v["volume"].as_f64().map_or(1.0, |x| x as f32).clamp(0.0, 2.0),
    }
}

impl State {
    fn start(&mut self, v: &Value) -> Result<Value, String> {
        self.live = None;
        // new ones: a worker of the previous session may still be running and writing to the old
        self.failure = Default::default();
        self.ai_status = Default::default();
        if v["params"].is_object() {
            *self.params.lock().unwrap() = params(&v["params"]);
        }
        let devices = audio::devices();
        let mic = pick(&devices.inputs, v["input"].as_str().unwrap_or(""), devices.default_input)?;
        let out = pick(&devices.outputs, v["output"].as_str().unwrap_or(""), devices.default_output)?;
        let mode = match v["ai"].as_str().filter(|s| !s.is_empty()) {
            Some(name) => Mode::Ai { voice: voice_file(name)?, status: self.ai_status.clone() },
            None => Mode::Dsp,
        };
        let running = audio::start(mode, &mic.1, &out.1, self.params.clone(), self.level.clone(), self.failure.clone())?;
        let latency = running.latency_ms;
        self.live = Some(running);
        self.last = v.clone();
        Ok(json!({ "latencyMs": latency, "input": mic.0, "output": out.0 }))
    }

    fn hotkeys(&mut self, v: &Value, pressed: &mpsc::Sender<Input>) -> Result<Value, String> {
        self.keys = None; // release the old ones first, so the same key can be registered again
        let mut keys = Vec::new();
        self.actions.clear();
        let mut failed = Vec::new();
        for item in v["list"].as_array().into_iter().flatten().take(40) {
            let text = item["key"].as_str().unwrap_or("");
            match hotkeys::parse(text) {
                Some(key) => {
                    keys.push(key);
                    self.actions.push(item.clone());
                }
                None => failed.push(text.to_string()),
            }
        }
        if !keys.is_empty() {
            let (registered, taken) = Hotkeys::register(keys, pressed.clone(), Input::Key);
            failed.extend(taken.iter().map(|&i| self.actions[i]["key"].as_str().unwrap_or("").to_string()));
            self.keys = Some(registered);
        }
        Ok(json!({ "failed": failed }))
    }

    fn press(&mut self, index: usize) {
        let Some(action) = self.actions.get(index).cloned() else { return };
        let result = match action["action"].as_str() {
            Some("preset") => {
                let gain = self.params.lock().unwrap().gain;
                *self.params.lock().unwrap() = Params { gain, ..params(&action["params"]) };
                Ok(())
            }
            Some("toggle") if self.live.is_some() => {
                self.live = None;
                Ok(())
            }
            Some("toggle") => {
                let mut last = self.last.clone();
                if let Some(map) = last.as_object_mut() {
                    map.remove("params"); // keep what a preset shortcut has chosen since
                }
                self.start(&last).map(|_| ())
            }
            Some("sound") => match play(&sound(&action), &self.params, &self.play_failure) {
                Ok(p) => {
                    self.sounds.push(p);
                    Ok(())
                }
                Err(e) => {
                    *self.play_failure.lock().unwrap() = Some(e);
                    Ok(())
                }
            },
            _ => Ok(()),
        };
        if let Err(e) = result {
            *self.failure.lock().unwrap() = Some(e);
        }
    }

    /// Between requests: forget what has finished, start the next waiting line, notice a failed stream.
    fn tick(&mut self) {
        self.sounds.retain(|p| !p.finished());
        if self.line.as_ref().is_some_and(Playback::finished) {
            self.line = None;
        }
        if self.line.is_none()
            && let Some(next) = self.queue.pop_front()
        {
            match play(&next, &self.params, &self.play_failure) {
                Ok(p) => self.line = Some(p),
                Err(e) => *self.play_failure.lock().unwrap() = Some(e),
            }
        }
        if self.failure.lock().unwrap().is_some() {
            self.live = None;
        }
        if let Some(done) = self.download.as_mut().and_then(Download::finished) {
            self.download_error = done.err().unwrap_or_default();
            self.download = None;
        }
    }

    fn handle(&mut self, v: &Value, pressed: &mpsc::Sender<Input>) -> Result<Value, String> {
        let text = |name: &str| v[name].as_str().unwrap_or("").to_string();
        match v["cmd"].as_str().unwrap_or("") {
            "info" => {
                let devices = audio::devices();
                let names = |list: &[audio::Named]| list.iter().map(|d| d.0.clone()).collect::<Vec<_>>();
                Ok(json!({
                    "inputs": names(&devices.inputs), "outputs": names(&devices.outputs),
                    "input": devices.inputs.get(devices.default_input).map(|d| d.0.clone()),
                    "output": devices.outputs.get(devices.default_output).map(|d| d.0.clone()),
                    "virtualMic": devices.outputs.iter().any(|d| cable::is_virtual(&d.0)),
                    "presets": presets::presets().iter().map(|(n, p)| json!({ "name": n, "params": to_json(p) })).collect::<Vec<_>>(),
                    "voices": library::voices().into_iter().map(|v| v.0).collect::<Vec<_>>(),
                    "content": library::content_model().is_file(),
                }))
            }
            "status" => Ok(json!({
                "running": self.live.is_some(),
                "level": f32::from_bits(self.level.load(Ordering::Relaxed)),
                "params": to_json(&self.params.lock().unwrap()),
                "error": self.failure.lock().unwrap().clone().or_else(|| self.play_failure.lock().unwrap().clone()),
                "ai": self.ai_status.lock().unwrap().clone(),
                "playing": self.sounds.len() + usize::from(self.line.is_some()),
                "queued": self.queue.len(),
                "downloadMb": self.download.as_ref().map(Download::progress_mb),
                "downloadError": self.download_error,
                "content": library::content_model().is_file(),
            })),
            "start" => self.start(v),
            "params" => {
                *self.params.lock().unwrap() = params(&v["params"]);
                Ok(json!({}))
            }
            "stop" => {
                self.live = None;
                Ok(json!({}))
            }
            "play" => {
                *self.play_failure.lock().unwrap() = None;
                let next = sound(v);
                if v["queue"].as_bool().unwrap_or(false) {
                    // said now, not when its turn comes: the caller is still there to hear it
                    let devices = audio::devices();
                    pick(&devices.outputs, &next.output, devices.default_output)?;
                    if self.queue.len() >= 20 {
                        self.queue.pop_front(); // far behind: the oldest line is no longer worth saying
                    }
                    self.queue.push_back(next);
                } else {
                    self.sounds.push(play(&next, &self.params, &self.play_failure)?);
                }
                Ok(json!({}))
            }
            "stopPlay" => {
                self.sounds.clear();
                self.line = None;
                self.queue.clear();
                Ok(json!({}))
            }
            "import" => Ok(json!({ "name": library::import(Path::new(&text("path")))? })),
            "download" => {
                if self.download.is_none() && !library::content_model().is_file() {
                    self.download_error.clear();
                    self.download = Some(Download::start()?);
                }
                Ok(json!({}))
            }
            // shortcut: waits for the driver's own setup window, nothing else is answered meanwhile
            "installCable" => cable::install(Path::new(&text("dir"))).map(|()| json!({})),
            "hotkeys" => self.hotkeys(v, pressed),
            other => Err(format!("Lệnh không có: {other}")),
        }
    }
}

pub fn run() {
    let (send, receive) = mpsc::channel();
    let lines = send.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if lines.send(Input::Line(line)).is_err() {
                return;
            }
        }
        let _ = lines.send(Input::Closed);
    });
    let mut state = State::default();
    loop {
        match receive.recv_timeout(Duration::from_millis(100)) {
            Ok(Input::Line(line)) => {
                let request: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                let mut reply = state.handle(&request, &send).unwrap_or_else(|e| json!({ "error": e }));
                reply["id"] = request["id"].clone();
                let mut out = std::io::stdout().lock();
                if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
                    break;
                }
            }
            Ok(Input::Key(index)) => state.press(index),
            Ok(Input::Closed) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        state.tick();
    }
}
