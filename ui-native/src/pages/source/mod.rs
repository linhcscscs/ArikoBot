//! Video translation page (mirroring frontend/src/modules/translate/VideoPage.jsx):
//! source (upload/link/local), clip range, languages & Whisper model, features & OCR region picker,
//! dubbing options (engine, Piper voice, voice files, XTTS profile, voice changer, multi-speaker),
//! frame & watermark logo, subtitle style, subtitle formats & review/edit-before-export, presets,
//! export folder & name, 30s preview, progress & cancel.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use gpui::{
    canvas, div, img, prelude::*, px, relative, rgb, AnyElement, AnyView, App, Bounds, ClickEvent, Context, Entity,
    Image, ImageFormat, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathPromptOptions, Pixels,
    SharedString, Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    progress::Progress,
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Map, Value};
use crate::kit::{self, chip, encode, file_label, from_server, job_error_text, request, request_bytes, request_post_bytes, text, tx, tx_with, Method, SetupPoll};
use crate::media::{self, Sound, Tracker};
use crate::need;
use crate::pages::settings::PROVIDERS;

mod actions;
mod helpers;
mod jobs;
mod render;
mod render_cards;
mod render_style;
mod state;
#[cfg(test)]
mod tests;

pub(crate) use self::helpers::{name_preview, lang_label, clean_skills, now_id, parse_skills, resolve_skill_text, parse_presets, parse_common_settings, build_job_fields};
pub(crate) use self::state::{LANGS, MODELS, BUILTIN_SKILLS, ROLE_ORDER, VideoSettings, SubStyle, PresetEntry, CommonSettings, SKILL_MAX, UserSkill, SkillsData};

use self::helpers::*;
use self::state::*;

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Source>| {
        cx.on_app_quit(|page: &mut Source, cx| {
            page.stop_say(cx);
            let ops = page.media_ops.clone();
            cx.background_spawn(async move {
                ops.wait(Duration::from_secs(2));
            })
        })
        .detach();

        let preset_name_input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "PRESET_NAME")));
        let local_input = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Videos\phim.mp4"));
        let url_input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "HTTPS_LINK_VIDEO_FILE_VIDEO_PAGE")));
        let from_input = cx.new(|cx| InputState::new(window, cx).placeholder("0:00"));
        let to_input = cx.new(|cx| InputState::new(window, cx).placeholder("2:30"));
        let piper_voice_input = cx.new(|cx| InputState::new(window, cx).placeholder("vi_VN-vais1000-medium"));
        let asr_model_input = cx.new(|cx| InputState::new(window, cx).placeholder("whisper-1"));
        let sub_size_input = cx.new(|cx| InputState::new(window, cx).placeholder("16"));
        let sub_color_input = cx.new(|cx| InputState::new(window, cx).default_value("#ffffff"));
        let sub_bg_color_input = cx.new(|cx| InputState::new(window, cx).default_value("#000000"));
        let export_dir_input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "E_G_MOVIE_1_D_TRANSLATE")));
        let out_name_input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "FROM_THE_ORIGINAL_FILE_NAME")));

        let subs = vec![
            cx.subscribe(&preset_name_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 40);
                    page.preset_name = kept;
                    page.inputs_dirty |= was_cut;
                    cx.notify();
                }
            }),
            cx.subscribe(&local_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.local_path = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&url_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.url = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&from_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.from = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&to_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.to = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&piper_voice_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.v.voice = input.read(cx).value().to_string();
                    page.save_last(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&asr_model_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 80);
                    page.v.asr_model = kept;
                    page.inputs_dirty |= was_cut;
                    page.save_last(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&sub_size_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.style.size = input.read(cx).value().to_string();
                    page.save_style(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&sub_color_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.style.color = input.read(cx).value().to_string();
                    page.save_style(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&sub_bg_color_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.style.box_color = input.read(cx).value().to_string();
                    page.save_style(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&export_dir_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.export_dir = input.read(cx).value().to_string();
                    page.user_touched_export_dir = true;
                    page.save_export_dir(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&out_name_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 150);
                    page.out_name = kept;
                    page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                    cx.notify();
                }
            }),
        ];

        Source {
            est_file: None,
            est_len: None,
            est_key: String::new(),
            est_seconds: None,
            src_mode: SrcMode::Local,
            upload_files: Vec::new(),
            local_path: String::new(),
            url: String::new(),
            from: String::new(),
            to: String::new(),
            out_name: String::new(),
            export_dir: String::new(),
            voice_files: Vec::new(),
            v: VideoSettings::default(),
            style: SubStyle::default(),

            preset_name_input,
            local_input,
            url_input,
            from_input,
            to_input,
            piper_voice_input,
            asr_model_input,
            sub_size_input,
            sub_color_input,
            sub_bg_color_input,
            export_dir_input,
            out_name_input,
            _subs: subs,
            inputs_dirty: false,

            presets: BTreeMap::new(),
            preset_name: String::new(),
            common: CommonSettings::default(),
            skills: SkillsData::default(),
            export_root: String::new(),
            prefs_loaded: false,
            user_touched_video: false,
            user_touched_style: false,
            user_touched_export_dir: false,

            setup_ready: true,
            setup_message: String::new(),
            setup_polling: false,
            piper_voices: Vec::new(),
            voice_profiles: Vec::new(),
            voice_fx_options: Vec::new(),
            changer_loaded: false,
            has_logo: false,
            logo_image: None,
            logo_error: None,
            logo_uploading: false,

            open: None,
            rows_open: match kit::shot("rows") {
                Some(open) => std::array::from_fn(|i| open.contains(char::from(b'1' + i as u8))), // screenshots only
                None => [true, false, false, false, false],
            },
            bad_row: None,
            region_bounds: Rc::new(Cell::new(Bounds::default())),
            region_drag: None,
            logo_bar_bounds: Rc::new(Cell::new(Bounds::default())),
            sub_bg_bar_bounds: Rc::new(Cell::new(Bounds::default())),

            sending: false,
            batch: None,
            job: None,
            poll_token: 0,
            poll_fails: 0,
            error: None,

            review: None,
            say_sound: None,
            say_token: 0,
            say_cancel: Arc::new(AtomicBool::new(false)),
            say_row: None,
            media_ops: Tracker::default(),
            seen: None,
            init_started: false,
            visit: 0,
        }
    })
    .into()
}
