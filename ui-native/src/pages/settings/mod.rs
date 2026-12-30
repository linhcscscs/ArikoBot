//! Settings page (mirroring SettingsPage.jsx): every card of the web one — language, theme, features, folders,
//! libraries, modules, limits, updates, portal, backup, external AI keys, glossary, offline models, export pattern.

use std::collections::HashSet;
use std::time::{Duration, Instant};
use gpui::{div, prelude::*, AnyElement, AnyView, App, Context, Div, Entity, PathPromptOptions, PromptLevel, SharedString, Subscription, Window, px};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputContentType, InputEvent, InputState, Textarea, TextareaState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Map, Value};
use crate::kit::{self, encode, from_server, normalize_language, request, said, text, tx, tx_with, Method, LANGUAGES};
use crate::pages::source::{lang_label, name_preview, LANGS, MODELS};
use crate::need::{feature_parts, install_module_body, licensed, needs_of, parse_modules, ModuleItem};
use crate::theme;

mod actions;
mod helpers;
mod machine;
mod render;
mod render_backup;
mod render_machine;
mod render_modules;
mod state;
#[cfg(test)]
mod tests;

pub(crate) use self::state::{PROVIDERS};

use self::helpers::*;
use self::state::*;

fn part(part: usize, window: &mut Window, cx: &mut App) -> AnyView {
    let page = match cx.try_global::<Shared>() {
        Some(shared) => shared.0.clone(),
        None => {
            let page = new(window, cx);
            cx.set_global(Shared(page.clone()));
            page
        }
    };
    cx.new(|_| Part { page, part }).into()
}

pub fn appearance(window: &mut Window, cx: &mut App) -> AnyView {
    part(0, window, cx)
}

pub fn translation(window: &mut Window, cx: &mut App) -> AnyView {
    part(1, window, cx)
}

pub fn features(window: &mut Window, cx: &mut App) -> AnyView {
    part(2, window, cx)
}

pub fn machine(window: &mut Window, cx: &mut App) -> AnyView {
    part(3, window, cx)
}

fn new(window: &mut Window, cx: &mut App) -> Entity<SettingsPage> {
    cx.new(|cx: &mut Context<SettingsPage>| {
        let rmodel_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "MODEL_EMPTY_DEFAULT")));
        let rurl_in = cx.new(|cx| InputState::new(window, cx).placeholder("http://localhost:11434/v1"));
        // secrets are drawn masked (content_type(Password) is only a hint for password managers)
        let rkey_in = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(tx(cx, "STORED_ENCRYPTED_ON_THIS_MACHINE")));
        let acct_name_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "ACC_NAME_PLACEHOLDER")));
        let acct_model_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "MODEL_EMPTY_DEFAULT")));
        let acct_url_in = cx.new(|cx| InputState::new(window, cx).placeholder("http://localhost:11434/v1"));
        let acct_key_in = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(tx(cx, "STORED_ENCRYPTED_ON_THIS_MACHINE")));
        let gloss_in =cx.new(|cx| TextareaState::new(window, cx).placeholder(tx(cx, "ONE_PER_LINE_TEXT_TRANSLATION_TEXT")));
        let exp_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "E_G_MOVIE_1_D_TRANSLATE")));
        let name_in = cx.new(|cx| InputState::new(window, cx).placeholder("{name}.{lang}"));
        let up_days_in = cx.new(|cx| InputState::new(window, cx).placeholder("1"));
        let up_token_in = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("github_pat_…"));
        let port_in = cx.new(|cx| InputState::new(window, cx).placeholder("8443"));
        let cert_in = cx.new(|cx| InputState::new(window, cx).placeholder(r"D:\cert\dich.pfx"));
        let cert_pw_in = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("••••••"));
        let mb_in = cx.new(|cx| InputState::new(window, cx).placeholder("500"));
        let day_in = cx.new(|cx| InputState::new(window, cx).placeholder("10"));
        let keep_in = cx.new(|cx| InputState::new(window, cx).placeholder("24"));
        let guest_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "NAME_OF_THE_INVITED_PERSON")));
        let bk_pass_in = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(tx(cx, "PASSWORD_FILE_8_CHARACTERS_IF_FORGOTTEN")));
        let bk_path_in = cx.new(|cx| InputState::new(window, cx).placeholder(r"D:\videotranslator-backup-….zip"));
        let bk_in_pass_in = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(tx(cx, "FILE_PASSWORD")));

        let subs = vec![
            cx.subscribe(&rmodel_in, |page: &mut SettingsPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.rmodel = input.read(cx).value().to_string();
                    page.settings_touched = true;
                    page.save_common(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&rurl_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let typed = input.read(cx).value().trim().to_string();
                    if typed != page.rurl {
                        // another address is no longer the account in use: its key must not follow (context.jsx `set`)
                        page.raw_settings.insert("racct".into(), json!(""));
                    }
                    page.rurl = typed;
                    page.settings_touched = true;
                    page.save_common(cx);
                    // the key of the new slot is shown; only an edit of the key box stores one (context.jsx)
                    page.rkey = key_for(&page.keys, racct_of(&page.raw_settings), &page.refine, &page.rurl);
                    page.key_dirty = true;
                    cx.notify();
                }
            }),
            cx.subscribe(&rkey_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let typed = input.read(cx).value().to_string();
                    if typed == page.rkey {
                        return; // the box was filled from the saved slot, nobody typed
                    }
                    let stored = key_edit(&page.rkey, &typed);
                    // the box still shows the mask next to the typed text: refill it with what is stored
                    page.key_dirty = stored != typed;
                    page.rkey = stored;
                    page.settings_touched = true;
                    page.save_key(cx);
                    cx.notify();
                }
            }),
            // the open account's boxes (TranslationPage.jsx Accounts): every change is saved at once, like the web
            cx.subscribe(&acct_name_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 60);
                    page.acct_dirty |= was_cut;
                    page.edit_open(&[("name", kept)], cx);
                }
            }),
            cx.subscribe(&acct_model_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let typed = input.read(cx).value().to_string();
                    page.edit_open(&[("rmodel", typed)], cx);
                }
            }),
            cx.subscribe(&acct_url_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let typed = input.read(cx).value().trim().to_string();
                    page.edit_open(&[("rurl", typed)], cx);
                }
            }),
            cx.subscribe(&acct_key_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let Some(id) = page.acct_open.clone() else { return };
                    let slot = format!("acct:{id}");
                    let old = page.keys.get(&slot).and_then(Value::as_str).unwrap_or_default().to_string();
                    let typed = input.read(cx).value().to_string();
                    if typed == old {
                        return; // filled from what is stored, nobody typed
                    }
                    page.put_key(slot, key_edit(&old, &typed), cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&gloss_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 5000);
                    page.gloss = kept;
                    page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                    page.settings_touched = true;
                    page.save_common(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&exp_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.exp = input.read(cx).value().to_string();
                    page.settings_touched = true;
                    page.save_common(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&name_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 150);
                    page.name = kept;
                    page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                    page.settings_touched = true;
                    page.save_common(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&up_days_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.up_days = input.read(cx).value().to_string();
                    cx.notify();
                }
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    if let Ok(n) = page.up_days.trim().parse::<f64>() {
                        if n > 0.0 {
                            page.save_update(json!({ "days": n }), cx);
                        }
                    }
                }
            }),
            cx.subscribe(&up_token_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.up_token_field = input.read(cx).value().to_string();
                }
            }),
            cx.subscribe(&port_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.p_port = input.read(cx).value().to_string();
                    page.portal_touched = true;
                }
            }),
            cx.subscribe(&cert_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.p_cert = input.read(cx).value().to_string();
                    page.portal_touched = true;
                }
            }),
            cx.subscribe(&cert_pw_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.p_pw = input.read(cx).value().to_string();
                    page.portal_touched = true;
                }
            }),
            cx.subscribe(&mb_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.p_mb = input.read(cx).value().to_string();
                    page.portal_touched = true;
                }
            }),
            cx.subscribe(&day_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.p_day = input.read(cx).value().to_string();
                    page.portal_touched = true;
                }
            }),
            cx.subscribe(&keep_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.p_keep = input.read(cx).value().to_string();
                    page.portal_touched = true;
                }
            }),
            cx.subscribe(&guest_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 40);
                    page.guest_name = kept;
                    page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                }
            }),
            cx.subscribe(&bk_pass_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.bk_pass = input.read(cx).value().to_string();
                }
            }),
            cx.subscribe(&bk_path_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.bk_path = input.read(cx).value().to_string();
                    page.bk_inspect = None;
                    page.bk_msg = None;
                    cx.notify();
                }
            }),
            cx.subscribe(&bk_in_pass_in, |page, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.bk_in_pass = input.read(cx).value().to_string();
                }
            }),
        ];

        cx.spawn(async move |this, cx| {
            // Retry briefly while the local server or Python setup finishes starting.
            for attempt in 0..20u32 {
                let need_more = this.update(cx, |page, cx| {
                    page.load_missing(cx);
                    !page.lang_synced || !page.folders_loaded || page.limits.is_none() || page.modules.is_none()
                });
                if !matches!(need_more, Ok(true)) || attempt == 19 {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(3)).await;
            }
        })
        .detach();

        let mut page = SettingsPage {
            part: 0,
            lang_touched: false,
            lang_synced: false,
            loading_prefs: false,
            lang_error: None,

            export_root: String::new(),
            import_root: String::new(),
            data_dir: String::new(),
            auto_export: false,
            folders_loaded: false,
            loading_config: false,
            folders_dirty: false,
            folders_saving: false,
            folders_saved: false,
            folders_error: None,

            limits: None,
            loading_limits: false,
            threads_open: false,
            limits_saving: false,
            limits_error: None,

            modules: None,
            loading_modules: false,
            chosen: None,
            gone_queue: Vec::new(),
            agreed: HashSet::new(),
            modules_error: None,
            module_sending: false,
            module_removing: false,
            module_act: None,
            module_finished: false,
            module_freed: None,
            module_unused: None,
            module_job: None,
            module_job_error: None,
            poll_token: 0,
            poll_fails: 0,
            seen: None,
            quit_done: false,

            theme: "auto".into(),
            theme_touched: false,
            hidden_synced: false,

            accents: true,
            refine: String::new(),
            rmodel: String::new(),
            rurl: String::new(),
            rkey: String::new(),
            keys: Map::new(),
            key_dirty: false,
            gloss: String::new(),
            exp: String::new(),
            name: String::new(),
            raw_settings: Map::new(),
            settings_touched: false,
            settings_error: None,
            accounts: Vec::new(),
            acct_deleted: HashSet::new(),
            acct_added: HashSet::new(),
            acct_edited: HashSet::new(),
            settings_seen: Map::new(),
            hidden_wants: std::collections::HashMap::new(),
            acct_open: None,
            acct_tried: std::collections::HashMap::new(),
            acct_dirty: false,

            pf_src: "en".into(),
            pf_tgt: "vi".into(),
            pf_model: "small".into(),

            lib_mode: String::new(),
            lib: None,
            lib_loading: false,
            lib_error: None,

            up: None,
            up_loading: false,
            up_error: None,
            up_token: 0,
            up_days: String::new(),
            up_token_field: String::new(),

            portal: None,
            portal_loading: false,
            portal_saving: false,
            portal_error: None,
            portal_keep_error: false,
            portal_touched: false,
            p_enabled: false,
            p_model: "small".into(),
            p_port: String::new(),
            p_cert: String::new(),
            p_pw: String::new(),
            p_mb: String::new(),
            p_day: String::new(),
            p_keep: String::new(),
            p_seen: String::new(),
            guest_name: String::new(),
            new_code: None,

            bk_files: Vec::new(),
            bk_loading: false,
            bk_out: PARTS.iter().map(|(k, _)| (*k).to_string()).filter(|k| k != "secrets").collect(),
            bk_out_files: HashSet::new(),
            bk_pass: String::new(),
            bk_path: String::new(),
            bk_inspect: None,
            bk_ask_programs: None,
            bk_in: HashSet::new(),
            bk_in_files: HashSet::new(),
            bk_in_pass: String::new(),
            bk_rights: false,
            bk_busy: None,
            bk_msg: None,

            aux: None,
            aux_token: 0,
            inputs_dirty: false,

            rmodel_in,
            rurl_in,
            rkey_in,
            acct_name_in,
            acct_model_in,
            acct_url_in,
            acct_key_in,
            gloss_in,
            exp_in,
            name_in,
            up_days_in,
            up_token_in,
            port_in,
            cert_in,
            cert_pw_in,
            mb_in,
            day_in,
            keep_in,
            guest_in,
            bk_pass_in,
            bk_path_in,
            bk_in_pass_in,
            _subs: subs,
        };
        page.load_deep(cx);
        page
    })
}
