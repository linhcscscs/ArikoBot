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

#[derive(Clone, Debug, PartialEq, Eq)]
struct FolderConfig {
    export_root: String,
    import_root: String,
    data_dir: String,
    auto_export: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ResourceLimits {
    threads: u32,
    max_jobs: u32,
    low_priority: bool,
    gpu: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LimitsState {
    limits: ResourceLimits,
    cores: u32,
    nvidia: bool,
    amd: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FolderField {
    Export,
    Import,
    /// the subfolder box of the export-pattern card (`s.exp`), not the output folder of the Folders card
    Sub,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AuxKind {
    Lib,
    Prefetch,
}

/// A queued job the page polls until it ends: switching libraries, fetching models offline.
struct AuxJob {
    kind: AuxKind,
    id: String,
    status: String,
    step: String,
    percent: u64,
    error: Option<String>,
    done: bool,
    busy: bool,
    /// reads of the job that failed in a row: one lost answer is not the end of a job that still runs
    fails: u32,
}

impl AuxJob {
    fn new(kind: AuxKind) -> Self {
        Self { kind, id: String::new(), status: String::new(), step: String::new(), percent: 0, error: None, done: false, busy: true, fails: 0 }
    }

    fn live(&self) -> bool {
        !self.done && (self.status == "queued" || self.status == "running")
    }
}

/// (pref id, name code, swatches) — `THEMES` in frontend/src/lib/theme.js.
const THEMES: [(&str, &str, [u32; 3]); 7] = [
    ("auto", "DEFAULT_FOLLOWS_WINDOWS", [0xeef1f6, 0x0f1428, 0xffd23f]),
    ("light", "LIGHT", [0xeef1f6, 0x2456c9, 0xffd23f]),
    ("dark", "DARK", [0x0f1428, 0x6fbbed, 0xffd23f]),
    ("simple", "SIMPLE", [0xf6f7f9, 0x1d5bbf, 0x1c2029]),
    ("cyber", "Cyberpunk", [0x0b0f1e, 0x2de2e6, 0xff2e88]),
    ("cinema", "SCREENING_ROOM", [0x17120f, 0xe9a23b, 0xffd23f]),
    ("contrast", "HIGH_CONTRAST", [0x000000, 0xffffff, 0xffeb3b]),
];

/// `PROVIDERS` in frontend/src/lib/providers.js; the label is a code or the name itself.
pub(crate) const PROVIDERS: &[(&str, &str)] = &[
    ("ollama", "OLLAMA_RUNS_LOCALLY_NO_KEY_NEEDED"),
    ("anthropic", "Anthropic (Claude)"),
    ("openai", "OPENAI_COMPATIBLE"),
    ("gemini", "Google Gemini"),
    ("qwen", "Qwen (Alibaba)"),
    ("deepseek", "DeepSeek"),
    ("kimi", "Kimi (Moonshot)"),
    ("glm", "GLM (Z.ai)"),
    ("mistral", "Mistral"),
    ("groq", "Groq"),
    ("xai", "Grok (xAI)"),
    ("openrouter", "OpenRouter"),
];

/// `PARTS` in BackupCard.jsx: (section, label code; an empty code shows the section word).
const PARTS: &[(&str, &str)] = &[
    ("settings", "INTERFACE_SETTINGS_FEATURE_TOGGLES_PRESETS"),
    ("workflow", ""),
    ("skills", ""),
    ("agents", "AGENTS_AND_AGENT_SKILLS"),
    ("agentData", "AGENT_MEMORY_AND_HISTORY"),
    ("limits", "AGENT_RESOURCE_AND_COST_LIMITS"),
    ("affiliate", "AFFILIATE_LINK_TEMPLATE"),
    ("bots", "TELEGRAM_DISCORD_BOTS_ID_LISTS"),
    ("secrets", "API_KEYS_BOT_TOKENS_SOCIAL_ACCOUNTS"),
];

/// File groups offered on export, as in BackupCard.jsx.
const FILE_GROUPS: &[(&str, &str)] = &[
    ("voices", "READING_VOICE"),
    ("profiles", "TRAINED_VOICES_INCLUDING_VOICE_RECORDINGS"),
    ("models", ""),
];

const POLL_FAILS: u32 = 5;
const HIDDEN: Duration = Duration::from_secs(5);

struct SettingsPage {
    /// Which of the four system pages is drawn (`PARTS_OF_SYSTEM`); one page state serves them all, so no copy of the
    /// preferences can go stale behind another.
    part: usize,
    lang_touched: bool,
    lang_synced: bool,
    loading_prefs: bool,
    lang_error: Option<String>,

    export_root: String,
    import_root: String,
    data_dir: String,
    auto_export: bool,
    folders_loaded: bool,
    loading_config: bool,
    folders_dirty: bool,
    folders_saving: bool,
    folders_saved: bool,
    folders_error: Option<String>,

    limits: Option<LimitsState>,
    loading_limits: bool,
    threads_open: bool,
    limits_saving: bool,
    limits_error: Option<String>,

    modules: Option<Vec<ModuleItem>>,
    loading_modules: bool,
    /// `GET /api/modules/chosen`: the parts picked at first start (None: never asked)
    chosen: Option<Vec<String>>,
    /// chosen parts an update dropped, downloaded one after another (FirstRun.jsx `again`)
    gone_queue: Vec<String>,
    agreed: HashSet<String>,
    modules_error: Option<String>,
    module_sending: bool,
    module_removing: bool,
    module_job: Option<Value>,
    module_job_error: Option<String>,
    /// the part the running job installs or removes, with the parts it needs (read before the job changes the list)
    module_act: Option<(String, Vec<String>)>,
    /// the job is done: the next list says what it freed and whether a part is left unused
    module_finished: bool,
    module_freed: Option<u64>,
    /// a part nothing needs any more after a removal: asked, never removed unasked
    module_unused: Option<String>,
    poll_token: u64,
    poll_fails: u32,
    seen: Option<Instant>,
    quit_done: bool,

    // the look and the menu (prefs vt-theme, vt-hidden)
    theme: String,
    theme_touched: bool,
    hidden_synced: bool,

    // vt-settings: the common form every job reads
    accents: bool,
    refine: String,
    rmodel: String,
    rurl: String,
    rkey: String,
    /// every saved key by `provider|url` slot, as `GET /api/prefs` sent them (context.jsx `keys`): a mask, never the key;
    /// requests send the mask back and the app fills the saved key in, saving the mask keeps it, saving "" removes it
    keys: Map<String, Value>,
    key_dirty: bool,
    gloss: String,
    exp: String,
    name: String,
    raw_settings: Map<String, Value>,
    settings_touched: bool,
    settings_error: Option<String>,

    // named AI accounts (pref vt-accounts, lib/accounts.js): the one in use is `raw_settings.racct`
    accounts: Vec<Value>,
    /// accounts deleted here: a fresh copy of the list must not bring them back
    acct_deleted: HashSet<String>,
    /// accounts created and accounts edited on this page: only these go over a fresh copy of the list
    acct_added: HashSet<String>,
    acct_edited: HashSet<String>,
    /// `vt-settings` as last read or written: a field whose value differs from it was edited here
    settings_seen: Map<String, Value>,
    /// features shown (false) or hidden (true) here: every write of `vt-hidden` applies all of them to a fresh copy
    hidden_wants: std::collections::HashMap<String, bool>,
    /// the account whose boxes are open for editing
    acct_open: Option<String>,
    /// the answer of `POST /api/prefs/test` per account; None while it runs
    acct_tried: std::collections::HashMap<String, Option<Value>>,
    /// the open account's boxes must show what is stored
    acct_dirty: bool,

    // offline model prefetch
    pf_src: String,
    pf_tgt: String,
    pf_model: String,

    // python libraries
    lib_mode: String,
    lib: Option<Value>,
    lib_loading: bool,
    lib_error: Option<String>,

    // updates
    up: Option<Value>,
    up_loading: bool,
    up_error: Option<String>,
    up_token: u64,
    up_days: String,
    up_token_field: String,

    // portal
    portal: Option<Value>,
    portal_loading: bool,
    portal_saving: bool,
    portal_error: Option<String>,
    /// the next portal read keeps `portal_error`: it reloads after a refused save or revoke, whose sentence must stay
    portal_keep_error: bool,
    portal_touched: bool,
    p_enabled: bool,
    p_model: String,
    p_port: String,
    p_cert: String,
    p_pw: String,
    p_mb: String,
    p_day: String,
    p_keep: String,
    /// the server's stamp of the portal settings the form was filled from: a save over settings changed elsewhere is refused
    p_seen: String,
    guest_name: String,
    new_code: Option<String>,

    // backup
    bk_files: Vec<Value>,
    bk_loading: bool,
    bk_out: HashSet<String>,
    bk_out_files: HashSet<String>,
    bk_pass: String,
    bk_path: String,
    bk_inspect: Option<Value>,
    bk_in: HashSet<String>,
    bk_in_files: HashSet<String>,
    bk_in_pass: String,
    bk_rights: bool,
    bk_busy: Option<String>,
    bk_msg: Option<(bool, String)>,
    /// a refused import that holds program-like files: the server's sentence and the body to send again with
    /// `programs: true` once the user agrees (asked from `render`, which has the window)
    bk_ask_programs: Option<(String, Value)>,

    aux: Option<AuxJob>,
    aux_token: u64,
    inputs_dirty: bool,

    rmodel_in: Entity<InputState>,
    rurl_in: Entity<InputState>,
    rkey_in: Entity<InputState>,
    acct_name_in: Entity<InputState>,
    acct_model_in: Entity<InputState>,
    acct_url_in: Entity<InputState>,
    acct_key_in: Entity<InputState>,
    gloss_in: Entity<TextareaState>,
    exp_in: Entity<InputState>,
    name_in: Entity<InputState>,
    up_days_in: Entity<InputState>,
    up_token_in: Entity<InputState>,
    port_in: Entity<InputState>,
    cert_in: Entity<InputState>,
    cert_pw_in: Entity<InputState>,
    mb_in: Entity<InputState>,
    day_in: Entity<InputState>,
    keep_in: Entity<InputState>,
    guest_in: Entity<InputState>,
    bk_pass_in: Entity<InputState>,
    bk_path_in: Entity<InputState>,
    bk_in_pass_in: Entity<InputState>,
    _subs: Vec<Subscription>,
}

/// The four children of System in the web (frontend/src/modules/system/index.js): their cards, in the web's order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Card {
    Language,
    Theme,
    Translated,
    Keys,
    Glossary,
    Prefetch,
    Export,
    Features,
    Folders,
    Libraries,
    Modules,
    Limits,
    Update,
    Portal,
    Backup,
}
const PARTS_OF_SYSTEM: [&[Card]; 4] = [
    &[Card::Language, Card::Theme],
    &[Card::Translated, Card::Keys, Card::Glossary, Card::Prefetch, Card::Export],
    &[Card::Features],
    &[Card::Folders, Card::Libraries, Card::Modules, Card::Limits, Card::Update, Card::Portal, Card::Backup],
];

/// The one settings page behind the four system pages.
struct Shared(Entity<SettingsPage>);
impl gpui::Global for Shared {}

/// One system page: it tells the shared page which cards to draw, then draws it.
struct Part {
    page: Entity<SettingsPage>,
    part: usize,
}
impl Render for Part {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let part = self.part;
        self.page.update(cx, |page, _| page.part = part);
        self.page.clone()
    }
}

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

fn parse_pref_language(prefs: &Value) -> Option<&'static str> {
    prefs["values"]["vt-lang"].as_str().and_then(normalize_language)
}

fn parse_config_language(cfg: &Value) -> Option<&'static str> {
    cfg["language"].as_str().and_then(normalize_language)
}

fn language_pref_body(code: &str) -> Value {
    json!({ "values": { "vt-lang": code } })
}

fn parse_config(value: &Value) -> FolderConfig {
    FolderConfig {
        export_root: value["exportRoot"].as_str().unwrap_or_default().to_string(),
        import_root: value["importRoot"].as_str().unwrap_or_default().to_string(),
        data_dir: value["dataDir"].as_str().unwrap_or_default().to_string(),
        auto_export: value["autoExport"].as_bool().unwrap_or(false),
    }
}

fn folders_body(export_root: &str, import_root: &str, auto_export: bool) -> Value {
    json!({
        "exportRoot": export_root,
        "importRoot": import_root,
        "autoExport": auto_export,
    })
}

fn parse_limits(value: &Value) -> Option<LimitsState> {
    let limits = value.get("limits")?;
    if !limits.is_object() {
        return None;
    }
    let cores = value["cores"].as_u64().unwrap_or(1).clamp(1, 256) as u32;
    let threads = limits["threads"].as_u64().unwrap_or(0).min(cores as u64) as u32;
    let max_jobs = limits["maxJobs"].as_u64().unwrap_or(1).clamp(1, 8) as u32;
    let low_priority = limits["lowPriority"].as_bool().unwrap_or(false);
    let gpu = limits["gpu"].as_bool().unwrap_or(true);
    let nvidia = value["nvidia"].as_bool().unwrap_or(false);
    let amd = value["amd"].as_bool().unwrap_or(false);
    Some(LimitsState {
        limits: ResourceLimits { threads, max_jobs, low_priority, gpu },
        cores,
        nvidia,
        amd,
    })
}

fn limits_body(limits: ResourceLimits) -> Value {
    json!({
        "threads": limits.threads,
        "maxJobs": limits.max_jobs,
        "lowPriority": limits.low_priority,
        "gpu": limits.gpu,
    })
}

/// The paths to delete by hand, one line each however many parts name them (`Leftovers` in ModulesCard.jsx).
/// The box is shown only when this is not empty.
fn leftover_paths(list: &[ModuleItem]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in list.iter().flat_map(|m| &m.leftovers) {
        if !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

/// After a removal: a part it needed that is installed, removable and needed by no installed part now.
/// Offered, never removed unasked (`remove` in ModulesCard.jsx).
fn unused_after(requires: &[String], list: &[ModuleItem]) -> Option<String> {
    requires
        .iter()
        .filter_map(|r| list.iter().find(|p| p.id == *r))
        .find(|p| p.installed && p.removable && !list.iter().any(|o| o.installed && o.requires.contains(&p.id)))
        .map(|p| p.id.clone())
}

/// "Freed N MB" under a finished job: more than 0, or any removal whose part is still in the list (`PartsDone`).
fn freed_shown(freed: Option<u64>, removing: bool) -> Option<u64> {
    freed.filter(|f| *f > 0 || removing)
}

/// The theme saved in prefs, "auto" when the word is unknown.
fn parse_theme(prefs: &Value) -> &'static str {
    let raw = prefs["values"]["vt-theme"].as_str().unwrap_or("auto");
    THEMES.iter().map(|(id, _, _)| *id).find(|t| *t == raw).unwrap_or("auto")
}

/// The ids hidden from the menu (`vt-hidden`, the JSON array features.js stores).
fn parse_hidden(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

/// A byte size the way BackupCard words it.
fn mb(bytes: f64) -> String {
    if bytes >= 1e9 {
        format!("{:.1} GB", bytes / 1e9)
    } else {
        format!("{:.1} MB", (bytes / 1e6).max(0.1))
    }
}

/// An update module size the way UpdateDialog words it.
fn ceil_mb(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1_048_576).max(1))
}

/// An ISO date as dd/MM/yyyy (the web shows it with the vi locale).
fn fmt_date(raw: &str) -> String {
    let (d, _) = raw.split_once('T').unwrap_or((raw, ""));
    let mut p = d.split('-');
    match (p.next(), p.next(), p.next()) {
        (Some(y), Some(m), Some(dd)) if y.len() == 4 => format!("{dd}/{m}/{y}"),
        _ => raw.to_string(),
    }
}

/// `noteCodes` from the import answer: every note split into its parts, pure so it can be tested.
fn split_notes(val: &Value) -> Vec<Vec<Value>> {
    val.as_array()
        .map(|notes| notes.iter().map(|n| match n { Value::Array(parts) => parts.clone(), other => vec![other.clone()] }).collect())
        .unwrap_or_default()
}

/// The notes joined into sentences, the way BackupCard shows them.
/// A refused import asks once more only for program-like files, and only when it did not already carry the yes.
fn needs_program_consent(code: Option<&str>, body: &Value) -> bool {
    code == Some("BACKUP_HAS_PROGRAM_FILES") && body["programs"] != json!(true)
}

fn format_notes(cx: &App, val: &Value) -> Vec<String> {
    split_notes(val)
        .into_iter()
        .map(|parts| {
            parts
                .iter()
                .map(|p| {
                    let code = p["code"].as_str().filter(|s| !s.is_empty());
                    let args = p["args"].as_array().map(Vec::as_slice);
                    from_server(cx, code, args, p["text"].as_str().unwrap_or_default()).to_string()
                })
                .collect::<Vec<_>>()
                .join("")
        })
        .collect()
}

/// A JSON number as text, without a needless ".0".
fn num_text(v: &Value) -> String {
    match v.as_f64() {
        Some(f) if f.fract() == 0.0 => (f as i64).to_string(),
        Some(f) => f.to_string(),
        None => v.as_str().unwrap_or_default().to_string(),
    }
}

impl SettingsPage {
    fn module_job_live(&self) -> bool {
        self.module_job
            .as_ref()
            .map(|j| matches!(text(j, "status").as_ref(), "queued" | "running"))
            .unwrap_or(false)
    }

    fn module_busy(&self) -> bool {
        self.module_sending || self.module_job_live()
    }

    fn aux_busy(&self) -> bool {
        self.aux.as_ref().is_some_and(|a| a.busy || a.live())
    }

    fn apply_config(&mut self, cfg: &Value, overwrite_form: bool) {
        let parsed = parse_config(cfg);
        self.data_dir = parsed.data_dir;
        if overwrite_form || !self.folders_dirty {
            self.export_root = parsed.export_root;
            self.import_root = parsed.import_root;
            self.auto_export = parsed.auto_export;
            self.folders_dirty = false;
        }
        self.folders_loaded = true;
    }

    fn load_missing(&mut self, cx: &mut Context<Self>) {
        if !self.lang_synced {
            self.load_prefs(cx);
        }
        if !self.folders_loaded {
            self.load_config(cx);
        }
        if self.limits.is_none() {
            self.load_limits(cx);
        }
        if self.modules.is_none() {
            self.load_modules(cx);
        }
    }

    /// The cards only the .NET server answers; asked once when the page opens.
    fn load_deep(&mut self, cx: &mut Context<Self>) {
        self.load_libraries(cx);
        self.load_update(cx);
        self.load_portal(cx);
        self.load_backup_files(cx);
    }

    fn apply_prefs(&mut self, prefs: &Value, cx: &mut Context<Self>) {
        if !self.theme_touched {
            let t = parse_theme(prefs);
            if t != self.theme {
                self.theme = t.to_string();
                theme::apply(t, cx);
            }
        }
        if !self.hidden_synced {
            self.hidden_synced = true;
            if let Some(raw) = prefs["values"]["vt-hidden"].as_str() {
                kit::set_hidden(parse_hidden(raw), cx);
            }
        }
        if !self.settings_touched {
            self.keys = prefs["keys"].as_object().cloned().unwrap_or_default();
            self.accounts = parse_accounts(prefs["values"]["vt-accounts"].as_str().unwrap_or_default());
            self.acct_dirty = true;
            if let Some(raw) = prefs["values"]["vt-settings"].as_str() {
                if let Ok(Value::Object(mut obj)) = serde_json::from_str::<Value>(raw) {
                    if let Some(id) = adopt_account(&obj, &self.accounts) {
                        obj.insert("racct".into(), json!(id));
                    }
                    self.accents = obj.get("accents").and_then(Value::as_bool).unwrap_or(true);
                    self.refine = obj.get("refine").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.rmodel = obj.get("rmodel").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.rurl = obj.get("rurl").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.exp = obj.get("exp").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.name = obj.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.gloss = obj.get("gloss").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.rkey = key_for(&self.keys, racct_of(&obj), &self.refine, &self.rurl);
                    self.settings_seen = obj.clone();
                    self.raw_settings = obj;
                    self.inputs_dirty = true;
                }
            }
        }
    }

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        if self.loading_prefs {
            return;
        }
        self.loading_prefs = true;
        request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
            page.loading_prefs = false;
            match answer {
                Ok(prefs) => {
                    page.lang_synced = true;
                    page.lang_error = None;
                    if !page.lang_touched && !kit::language_picked(cx) {
                        if let Some(code) = parse_pref_language(&prefs) {
                            kit::set_language(code, cx);
                        }
                    }
                    page.apply_prefs(&prefs, cx);
                }
                Err(e) => page.lang_error = Some(e),
            }
        });
    }

    fn save_pref(&mut self, key: &str, value: String, cx: &mut Context<Self>) {
        request(cx, Method::Put(json!({ "values": { key: value } })), "/api/prefs", |page, answer, _| {
            page.settings_error = answer.err();
        });
    }

    /// Writes one preference from a fresh read: the web may have changed it since this page read it once, and the
    /// server deletes the key of an account missing from `vt-accounts` (Prefs.cs), so an old copy must never go back.
    /// `make` turns the fresh preferences into the `PUT /api/prefs` body; a failed read writes nothing.
    fn write_fresh(&mut self, make: impl FnOnce(&mut Self, &Value, &mut Context<Self>) -> Value + 'static, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/prefs", move |page, answer, cx| match answer {
            Ok(prefs) => {
                let body = make(page, &prefs, cx);
                request(cx, Method::Put(body), "/api/prefs", |page, answer, _| {
                    page.settings_error = answer.err();
                });
            }
            Err(e) => page.settings_error = Some(e),
        });
    }

    /// `vt-settings` as saved now with only the fields edited on this page set (see `settings_write`); the page then
    /// shows the result, so a field changed elsewhere appears here instead of being written back over.
    fn common_body(&mut self, prefs: &Value) -> String {
        let mine = settings_body(&self.raw_settings, self.accents, &self.refine, &self.rmodel, &self.rurl, &self.exp, &self.name, &self.gloss);
        let obj = settings_write(prefs["values"]["vt-settings"].as_str(), &self.settings_seen, mine.as_object().unwrap_or(&Map::new()));
        let s = |k: &str| obj.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        self.accents = obj.get("accents").and_then(Value::as_bool).unwrap_or(true);
        (self.refine, self.rmodel, self.rurl, self.exp, self.name, self.gloss) = (s("refine"), s("rmodel"), s("rurl"), s("exp"), s("name"), s("gloss"));
        self.rkey = key_for(&self.keys, racct_of(&obj), &self.refine, &self.rurl);
        self.inputs_dirty = true;
        self.settings_seen = obj.clone();
        self.raw_settings = obj.clone();
        Value::Object(obj).to_string()
    }

    fn save_common(&mut self, cx: &mut Context<Self>) {
        self.write_fresh(|page, prefs, _| json!({ "values": { "vt-settings": page.common_body(prefs) } }), cx);
    }

    fn save_key(&mut self, cx: &mut Context<Self>) {
        // the account in use owns the key box (accounts.js keySlot)
        let slot = key_slot(racct_of(&self.raw_settings), &self.refine, &self.rurl);
        let key = self.rkey.clone();
        self.put_key(slot, key, cx);
    }

    /// Stores one key slot ('' deletes it, the mask keeps it); a box showing that slot is refilled.
    fn put_key(&mut self, slot: String, key: String, cx: &mut Context<Self>) {
        self.keys.insert(slot.clone(), json!(key));
        if !self.refine.is_empty() && slot == key_slot(racct_of(&self.raw_settings), &self.refine, &self.rurl) && self.rkey != key {
            self.rkey = key.clone();
            self.key_dirty = true;
        }
        self.acct_dirty = true;
        request(cx, Method::Put(key_put_body(&slot, &key)), "/api/prefs", |page, answer, _| {
            page.settings_error = answer.err();
        });
    }

    /// The list goes with the keys typed for the accounts made here, so no write in between can drop a key whose
    /// account the server does not list yet (Prefs.cs keeps a key the same request gives).
    fn save_accounts(&mut self, cx: &mut Context<Self>) {
        self.write_fresh(
            |page, prefs, cx| {
                let fresh = parse_accounts(prefs["values"]["vt-accounts"].as_str().unwrap_or_default());
                page.accounts = merge_accounts(&page.accounts, &fresh, &page.acct_added, &page.acct_edited, &page.acct_deleted);
                page.acct_dirty = true;
                cx.notify();
                let keys: Map<String, Value> = page
                    .acct_added
                    .iter()
                    .map(|id| format!("acct:{id}"))
                    .filter_map(|slot| page.keys.get(&slot).filter(|k| k.as_str().is_some_and(|k| !k.is_empty())).map(|k| (slot, k.clone())))
                    .collect();
                json!({ "values": { "vt-accounts": Value::Array(page.accounts.clone()).to_string() }, "keys": keys })
            },
            cx,
        );
    }

    /// Puts an account in use, or none (no AI): the settings carry its provider, address and model (accounts.js applyAccount).
    fn use_account(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        let a = id.and_then(|id| find_account(&self.accounts, id)).cloned();
        let refetch = typed_key_without_account(&self.raw_settings, &self.keys, &self.refine, &self.rurl);
        let (racct, refine, rurl, rmodel) = account_fields(a.as_ref());
        self.raw_settings.insert("racct".into(), json!(racct));
        self.refine = refine;
        self.rurl = rurl;
        self.rmodel = rmodel;
        self.rkey = key_for(&self.keys, racct_of(&self.raw_settings), &self.refine, &self.rurl);
        self.key_dirty = true;
        self.settings_touched = true;
        self.inputs_dirty = true;
        if !refetch {
            self.save_common(cx);
            cx.notify();
            return;
        }
        // the app may move that key to the account picked or keep it as a new account (Prefs.cs Merge): show what it did
        request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
            let prefs = match answer {
                Ok(prefs) => prefs,
                Err(e) => {
                    page.settings_error = Some(e);
                    return;
                }
            };
            let body = page.common_body(&prefs);
            page.put_common_then_reread(body, cx);
        });
        cx.notify();
    }

    fn put_common_then_reread(&mut self, body: String, cx: &mut Context<Self>) {
        request(cx, Method::Put(json!({ "values": { "vt-settings": body } })), "/api/prefs", |page, answer, cx| {
            page.settings_error = answer.err();
            if page.settings_error.is_some() {
                return;
            }
            request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
                let Ok(prefs) = answer else { return };
                page.keys = prefs["keys"].as_object().cloned().unwrap_or_default();
                page.accounts = parse_accounts(prefs["values"]["vt-accounts"].as_str().unwrap_or_default());
                page.rkey = key_for(&page.keys, racct_of(&page.raw_settings), &page.refine, &page.rurl);
                page.key_dirty = true;
                page.acct_dirty = true;
                cx.notify();
            });
        });
        cx.notify();
    }

    /// An edit of the open account; a new provider or address drops its saved key (context.jsx changeAccount).
    fn edit_open(&mut self, patch: &[(&str, String)], cx: &mut Context<Self>) {
        let Some(id) = self.acct_open.clone() else { return };
        let slot = format!("acct:{id}");
        let had_key = self.keys.get(&slot).and_then(Value::as_str).is_some_and(|k| !k.is_empty());
        let Some(moved) = edit_account(&mut self.accounts, &id, patch) else { return };
        self.acct_edited.insert(id.clone());
        self.settings_touched = true;
        self.save_accounts(cx);
        if racct_of(&self.raw_settings) == id {
            self.use_account(Some(id.as_str()), cx);
        }
        if moved && had_key {
            self.put_key(slot, String::new(), cx);
        }
        cx.notify();
    }

    fn add_account(&mut self, cx: &mut Context<Self>) {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let id = new_account_id(&self.accounts, seed);
        self.accounts.push(json!({ "id": id, "name": "", "refine": "openai", "rurl": "", "rmodel": "" }));
        self.acct_added.insert(id.clone());
        self.settings_touched = true;
        self.save_accounts(cx);
        self.acct_open = Some(id);
        self.acct_dirty = true;
        cx.notify();
    }

    fn test_account(&mut self, id: String, cx: &mut Context<Self>) {
        self.acct_tried.insert(id.clone(), None);
        // waits behind the pref writes still on their way (kit::in_pref_lane), as the web's flush()
        request(cx, Method::Post(json!({ "account": id })), "/api/prefs/test", move |page, answer, _| {
            page.acct_tried.insert(id, Some(answer.unwrap_or_else(|_| json!({ "result": "unreachable" }))));
        });
        cx.notify();
    }

    fn delete_account(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let prompt = window.prompt(PromptLevel::Warning, &tx_with(cx, "ACC_DELETE_CONFIRM", &[name.as_str()]), None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| page.remove_account(&id, cx)).ok();
        })
        .detach();
    }

    /// Deleting the account in use leaves no AI in use; its key goes with it (context.jsx deleteAccount).
    fn remove_account(&mut self, id: &str, cx: &mut Context<Self>) {
        self.accounts.retain(|a| a["id"] != id);
        self.acct_deleted.insert(id.to_string());
        self.settings_touched = true;
        self.save_accounts(cx);
        if racct_of(&self.raw_settings) == id {
            self.use_account(None, cx);
        }
        if self.acct_open.as_deref() == Some(id) {
            self.acct_open = None;
        }
        self.acct_tried.remove(id);
        self.put_key(format!("acct:{id}"), String::new(), cx);
        cx.notify();
    }

    fn choose_language(&mut self, code: &'static str, cx: &mut Context<Self>) {
        self.lang_touched = true;
        self.lang_synced = true;
        self.lang_error = None;
        kit::pick_language(code, cx);
        request(cx, Method::Put(language_pref_body(code)), "/api/prefs", |page, answer, _| {
            page.lang_error = answer.err();
        });
    }

    fn choose_theme(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.theme_touched = true;
        self.theme = id.to_string();
        theme::apply(id, cx);
        self.save_pref("vt-theme", id.to_string(), cx);
        cx.notify();
    }

    fn toggle_feature(&mut self, code: &'static str, cx: &mut Context<Self>) {
        let id = kit::feature_id(code);
        let mut list: HashSet<String> = kit::hidden_list(cx).into_iter().collect();
        if !list.remove(&id) {
            list.insert(id);
        }
        let mut sorted: Vec<String> = list.into_iter().collect();
        sorted.sort();
        kit::set_hidden(sorted.clone(), cx);
        let id = kit::feature_id(code);
        let hide = sorted.contains(&id);
        self.hidden_wants.insert(id, hide);
        self.write_fresh(
            move |page, prefs, cx| {
                let list = fresh_hidden(prefs["values"]["vt-hidden"].as_str(), &page.hidden_wants);
                kit::set_hidden(list.clone(), cx);
                json!({ "values": { "vt-hidden": Value::Array(list.into_iter().map(|s| json!(s)).collect()).to_string() } })
            },
            cx,
        );
        cx.notify();
    }

    fn load_config(&mut self, cx: &mut Context<Self>) {
        if self.loading_config {
            return;
        }
        self.loading_config = true;
        request(cx, Method::Get, "/api/config", |page, answer, cx| {
            page.loading_config = false;
            match answer {
                Ok(cfg) => {
                    page.apply_config(&cfg, false);
                    page.folders_error = None;
                    if !page.lang_touched && !page.lang_synced && !kit::language_picked(cx) {
                        if let Some(code) = parse_config_language(&cfg) {
                            kit::set_language(code, cx);
                        }
                    }
                }
                Err(e) => page.folders_error = Some(e),
            }
        });
    }

    fn pick_folder(&mut self, field: FolderField, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    let chosen = path.to_string_lossy().into_owned();
                    this.update(cx, |page, cx| {
                        match field {
                            FolderField::Export => page.export_root = chosen,
                            FolderField::Import => page.import_root = chosen,
                            FolderField::Sub => {
                                page.exp = chosen;
                                page.settings_touched = true;
                                page.inputs_dirty = true;
                                page.save_common(cx);
                                cx.notify();
                                return;
                            }
                        }
                        page.folders_dirty = true;
                        page.folders_saved = false;
                        page.folders_error = None;
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.folders_error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    fn pick_backup_file(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.bk_path = path.to_string_lossy().into_owned();
                        page.bk_inspect = None;
                        page.bk_msg = None;
                        page.inputs_dirty = true;
                        cx.notify();
                    })
                    .ok();
                }
            }
            _ => {}
        })
        .detach();
    }

    fn save_folders(&mut self, reset: bool, cx: &mut Context<Self>) {
        if self.folders_saving {
            return;
        }
        let body = if reset {
            folders_body("", "", false)
        } else {
            folders_body(&self.export_root, &self.import_root, self.auto_export)
        };
        self.folders_saving = true;
        self.folders_saved = false;
        self.folders_error = None;
        cx.notify();
        request(cx, Method::Put(body), "/api/config", |page, answer, _| {
            page.folders_saving = false;
            match answer {
                Ok(cfg) => {
                    page.apply_config(&cfg, true);
                    page.folders_saved = true;
                    page.folders_error = None;
                }
                Err(e) => page.folders_error = Some(e),
            }
        });
    }

    fn load_limits(&mut self, cx: &mut Context<Self>) {
        if self.loading_limits {
            return;
        }
        self.loading_limits = true;
        request(cx, Method::Get, "/api/limits", |page, answer, _| {
            page.loading_limits = false;
            match answer {
                Ok(val) => {
                    if let Some(parsed) = parse_limits(&val) {
                        page.limits = Some(parsed);
                        page.limits_error = None;
                    }
                }
                Err(e) => page.limits_error = Some(e),
            }
        });
    }

    fn update_limits(&mut self, change: impl FnOnce(&mut ResourceLimits), cx: &mut Context<Self>) {
        if self.limits_saving {
            return;
        }
        let Some(state) = self.limits.as_mut() else {
            return;
        };
        let mut next = state.limits;
        let before = next;
        change(&mut next);
        state.limits = next;
        self.limits_saving = true;
        self.limits_error = None;
        cx.notify();
        request(cx, Method::Put(limits_body(next)), "/api/limits", move |page, answer, _| {
            page.limits_saving = false;
            match answer {
                Ok(val) => {
                    if let Some(parsed) = parse_limits(&val) {
                        page.limits = Some(parsed);
                    }
                    page.limits_error = None;
                }
                Err(e) => {
                    // the server kept the old values: show those, not the refused ones
                    if let Some(state) = page.limits.as_mut() {
                        state.limits = before;
                    }
                    page.limits_error = Some(e);
                }
            }
        });
    }

    fn load_modules(&mut self, cx: &mut Context<Self>) {
        if self.loading_modules {
            return;
        }
        self.loading_modules = true;
        // a server without this API (plain Python) asks nothing, as on the web
        request(cx, Method::Get, "/api/modules/chosen", |page, answer, _| {
            page.chosen = answer.ok().and_then(|v| v["chosen"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()));
        });
        request(cx, Method::Get, "/api/modules", |page, answer, cx| {
            page.loading_modules = false;
            match answer {
                Ok(val) => {
                    if let Some(list) = parse_modules(&val) {
                        // a finished job: what it freed, and whether a part it needed is left unused
                        if std::mem::take(&mut page.module_finished) {
                            if let Some((id, requires)) = page.module_act.take() {
                                page.module_freed = list.iter().find(|m| m.id == id).map(|m| m.freed);
                                if page.module_removing {
                                    page.module_unused = unused_after(&requires, &list);
                                }
                            }
                        }
                        page.modules = Some(list);
                        page.modules_error = None;
                        page.next_gone(cx);
                    }
                }
                Err(e) => page.modules_error = Some(e),
            }
        });
    }

    fn start_module_job(&mut self, method: Method, path: String, removing: bool, cx: &mut Context<Self>) {
        self.module_sending = true;
        self.module_removing = removing;
        self.module_freed = None;
        self.module_unused = None;
        self.module_finished = false;
        self.module_job = None;
        self.module_job_error = None;
        self.poll_token += 1;
        self.poll_fails = 0;
        cx.notify();

        request(cx, method, path, |page, answer, cx| {
            page.module_sending = false;
            match answer {
                Ok(val) => {
                    let id = text(&val, "id").to_string();
                    if id.is_empty() {
                        page.load_modules(cx);
                    } else {
                        page.module_job = Some(json!({ "id": id, "status": "running" }));
                        page.watch_module_job(id, cx);
                    }
                }
                Err(e) => page.module_job_error = Some(e),
            }
        });
    }

    /// Starts the download of every chosen part an update dropped; the next one starts when the parts list is read again.
    fn restore_gone(&mut self, cx: &mut Context<Self>) {
        self.gone_queue = gone_parts(self.chosen.as_deref(), self.modules.as_deref().unwrap_or_default());
        self.chosen = None;
        request(cx, Method::Post(json!({ "id": "" })), "/api/modules/chosen", |_, _, _| {}); // answered, as FirstRun.jsx `forget`
        self.next_gone(cx);
    }

    fn next_gone(&mut self, cx: &mut Context<Self>) {
        if self.module_busy() {
            return;
        }
        let list = self.modules.as_deref().unwrap_or_default();
        // a part an earlier one required came with it
        self.gone_queue.retain(|id| list.iter().any(|m| m.id == *id && !m.installed));
        if self.gone_queue.is_empty() {
            return;
        }
        let id = self.gone_queue.remove(0);
        let needs_license = self.needs_license(&id);
        self.install_module(id, needs_license, cx);
    }

    fn install_module(&mut self, id: String, needs_license: bool, cx: &mut Context<Self>) {
        if self.module_busy() {
            return;
        }
        let agreed = self.agreed.contains(&id);
        if needs_license && !agreed {
            self.module_job_error = Some(tx(cx, "MUST_ACCEPT_LICENSE_BEFORE_DOWNLOADING").to_string());
            cx.notify();
            return;
        }
        self.module_act = Some((id.clone(), Vec::new()));
        self.start_module_job(Method::Post(install_module_body(&id, agreed)), "/api/modules".into(), false, cx);
    }

    /// `DELETE /api/modules/{id}`; a part another one needs answers 409 `PART_NEEDED_BY_REMOVE_THAT_FIRST`, shown as it is.
    fn begin_remove(&mut self, id: String, cx: &mut Context<Self>) {
        if self.module_busy() {
            return;
        }
        let requires = self.modules.iter().flatten().find(|m| m.id == id).map(|m| m.requires.clone()).unwrap_or_default();
        let path = format!("/api/modules/{}", encode(&id));
        self.module_act = Some((id, requires));
        self.start_module_job(Method::Delete, path, true, cx);
    }

    fn open_leftover(&mut self, path: String, cx: &mut Context<Self>) {
        request(cx, Method::Post(json!({ "path": path })), "/api/modules/cleanup/open", |page, answer, _| {
            if let Err(e) = answer {
                page.modules_error = Some(e);
            }
        });
    }

    fn retry_leftovers(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Post(json!({ "path": "" })), "/api/modules/cleanup", |page, answer, cx| match answer {
            Ok(_) => page.load_modules(cx),
            Err(e) => page.modules_error = Some(e),
        });
    }

    fn remove_module(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.module_busy() {
            return;
        }
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let shown_name = said(cx, &name);
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx_with(cx, "DELETE_ALONG_DOWNLOADED_MODEL_WILL_NEED", &[shown_name.as_ref()]),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| page.begin_remove(id, cx)).ok();
        })
        .detach();
    }

    fn watch_module_job(&mut self, id: String, cx: &mut Context<Self>) {
        self.poll_token += 1;
        let token = self.poll_token;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let keep = this.update(cx, |page, cx| {
                if page.poll_token != token || !page.module_job_live() {
                    return false;
                }
                let path = format!("/api/jobs/{}", encode(&id));
                kit::poll(cx, path, move |page, answer, cx| {
                    if page.poll_token != token {
                        return;
                    }
                    match answer {
                        Ok(job) => {
                            page.poll_fails = 0;
                            let status = text(&job, "status");
                            if status == "error" {
                                page.module_job_error = Some(
                                    from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), &text(&job, "error")).to_string(),
                                );
                            } else {
                                page.module_job_error = None;
                            }
                            page.module_job = Some(job);
                            if status == "done" || status == "error" {
                                page.module_finished = status == "done";
                                page.load_modules(cx);
                            }
                        }
                        Err(e) => {
                            page.module_job_error = Some(e);
                            page.poll_fails += 1;
                            if page.poll_fails >= POLL_FAILS {
                                page.poll_token += 1; // the timer ends at its next tick
                                // no one will update the job any more: do not keep the buttons locked for ever
                                page.module_job = None;
                                page.load_modules(cx);
                            }
                        }
                    }
                });
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn cancel_module_job(&mut self, id: String, cx: &mut Context<Self>) {
        let token = self.poll_token;
        let path = format!("/api/jobs/{}", encode(&id));
        request(cx, Method::Delete, format!("{path}?cancel=true"), move |page, answer, cx| {
            if let Err(e) = answer {
                page.module_job_error = Some(e);
                return;
            }
            request(cx, Method::Get, path, move |page, answer, cx| {
                if page.poll_token != token {
                    return;
                }
                match answer {
                    Ok(job) => {
                        if text(&job, "status") == "error" {
                            if !job["error"].as_str().unwrap_or_default().is_empty() || job["errorCode"].as_str().is_some() {
                                page.module_job_error = Some(
                                    from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), &text(&job, "error")).to_string(),
                                );
                            }
                        }
                        page.module_job = Some(job);
                        page.load_modules(cx);
                    }
                    Err(e) => page.module_job_error = Some(e),
                }
            });
        });
    }

    fn quit_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "QUIT_APP"), tx(cx, "CANCEL")];
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx(cx, "SHUT_DOWN_AGENT_WORKFLOW_RUNNING_JOBS"),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |_, cx| {
                request(cx, Method::Post(json!({ "id": "" })), "/api/quit", |page, answer, _| match answer {
                    Ok(_) => {
                        page.quit_done = true;
                        page.modules_error = None;
                    }
                    Err(e) => page.modules_error = Some(e),
                });
            })
            .ok();
        })
        .detach();
    }

    // ---------- libraries ----------

    fn load_libraries(&mut self, cx: &mut Context<Self>) {
        if self.lib_loading {
            return;
        }
        self.lib_loading = true;
        let path = if self.lib_mode.is_empty() { "/api/libraries".to_string() } else { format!("/api/libraries?mode={}", encode(&self.lib_mode)) };
        request(cx, Method::Get, path, |page, answer, _| {
            page.lib_loading = false;
            match answer {
                Ok(val) => {
                    page.lib = Some(val);
                    page.lib_error = None;
                }
                Err(e) => page.lib_error = Some(e),
            }
        });
    }

    fn choose_lib_mode(&mut self, mode: &'static str, cx: &mut Context<Self>) {
        self.lib_mode = mode.to_string();
        self.lib = None;
        self.lib_error = None;
        cx.notify();
        self.load_libraries(cx);
    }

    fn apply_libraries(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.lib.as_ref().map(|d| text(d, "mode").to_string()) else {
            return;
        };
        self.start_aux(AuxKind::Lib, Method::Post(json!({ "mode": mode })), "/api/libraries".into(), cx);
    }

    fn start_aux(&mut self, kind: AuxKind, method: Method, path: String, cx: &mut Context<Self>) {
        if self.aux_busy() {
            return;
        }
        self.aux = Some(AuxJob::new(kind));
        self.aux_token += 1;
        let token = self.aux_token;
        cx.notify();
        request(cx, method, path, move |page, answer, cx| {
            if page.aux_token != token {
                return;
            }
            let Some(a) = page.aux.as_mut() else { return };
            a.busy = false;
            match answer {
                Ok(val) => {
                    let id = text(&val, "id").to_string();
                    if id.is_empty() {
                        a.done = true;
                    } else {
                        a.id = id.clone();
                        a.status = "running".into();
                        page.watch_aux(id, kind, token, cx);
                    }
                }
                Err(e) => a.error = Some(e),
            }
            cx.notify();
        });
    }

    fn watch_aux(&mut self, id: String, kind: AuxKind, token: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let keep = this.update(cx, |page, cx| {
                if page.aux_token != token || !page.aux.as_ref().is_some_and(|a| a.live()) {
                    return false;
                }
                let path = format!("/api/jobs/{}", encode(&id));
                kit::poll(cx, path, move |page, answer, cx| {
                    if page.aux_token != token {
                        return;
                    }
                    let Some(a) = page.aux.as_mut() else { return };
                    match answer {
                        Ok(job) => {
                            a.fails = 0;
                            a.status = text(&job, "status").to_string();
                            a.step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), &text(&job, "step")).to_string();
                            a.percent = job["percent"].as_f64().map(|p| p.round() as u64).unwrap_or(0);
                            if a.status == "error" {
                                let said = from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), &text(&job, "error"));
                                a.error = Some(if said.is_empty() { tx(cx, "ERROR_2").to_string() } else { said.to_string() });
                                a.done = true;
                            } else if a.status == "done" {
                                a.done = true;
                            }
                            if a.done && kind == AuxKind::Lib {
                                page.load_libraries(cx);
                            }
                        }
                        Err(e) => {
                            a.fails += 1;
                            if a.fails >= POLL_FAILS {
                                a.error = Some(e);
                                a.done = true;
                            }
                        }
                    }
                    cx.notify();
                });
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn cancel_aux(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.aux.as_ref().filter(|a| a.live()).map(|a| a.id.clone()) else {
            return;
        };
        self.aux_token += 1; // the watcher stops at its next tick
        request(cx, Method::Delete, kit::cancel_path(&a), |page, answer, cx| {
            if let Some(a) = page.aux.as_mut() {
                a.busy = false;
                a.done = true;
                a.status = "error".into();
                match answer {
                    Ok(_) => a.error = Some(said(cx, "Đã huỷ").to_string()),
                    Err(e) => a.error = Some(e),
                }
            }
        });
    }

    // ---------- updates ----------

    fn up_live(value: &Value) -> bool {
        matches!(text(value, "state").as_ref(), "checking" | "downloading")
    }

    fn load_update(&mut self, cx: &mut Context<Self>) {
        if self.up_loading {
            return;
        }
        self.up_loading = true;
        request(cx, Method::Get, "/api/update", |page, answer, cx| {
            page.up_loading = false;
            match answer {
                Ok(val) => {
                    let live = Self::up_live(&val);
                    page.up = Some(val);
                    page.up_error = None;
                    page.inputs_dirty = true;
                    if live {
                        page.up_token += 1;
                        let token = page.up_token;
                        page.poll_update(token, cx);
                    }
                }
                Err(e) => page.up_error = Some(e),
            }
        });
    }

    fn poll_update(&mut self, token: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let again = this.update(cx, |page, cx| {
                if page.up_token != token {
                    return false;
                }
                kit::poll(cx, "/api/update", move |page, answer, _cx| {
                    if page.up_token != token {
                        return;
                    }
                    if let Ok(val) = answer {
                        let live = Self::up_live(&val);
                        page.up = Some(val);
                        page.inputs_dirty = true;
                        if !live {
                            page.up_token += 1; // the timer ends at its next tick
                        }
                    }
                });
                true
            });
            if !matches!(again, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn update_action(&mut self, body: Value, cx: &mut Context<Self>) {
        request(cx, Method::Post(body), "/api/update", |page, answer, cx| {
            match answer {
                Ok(val) => {
                    let live = Self::up_live(&val);
                    page.up = Some(val);
                    page.up_error = None;
                    page.inputs_dirty = true;
                    if live {
                        page.up_token += 1;
                        let token = page.up_token;
                        page.poll_update(token, cx);
                    }
                }
                Err(e) => page.up_error = Some(e),
            }
        });
    }

    fn save_update(&mut self, body: Value, cx: &mut Context<Self>) {
        request(cx, Method::Put(body), "/api/update", |page, answer, _| {
            match answer {
                Ok(val) => {
                    page.up = Some(val);
                    page.up_error = None;
                    page.inputs_dirty = true;
                }
                Err(e) => page.up_error = Some(e),
            }
        });
    }

    fn save_update_token(&mut self, cx: &mut Context<Self>) {
        let token = self.up_token_field.trim().to_string();
        if token.is_empty() {
            return;
        }
        request(cx, Method::Put(json!({ "token": token })), "/api/update", |page, answer, _cx| {
            match answer {
                Ok(val) => {
                    page.up = Some(val);
                    page.up_error = None;
                    page.up_token_field = String::new();
                    page.inputs_dirty = true;
                }
                Err(e) => page.up_error = Some(e),
            }
        });
    }

    fn install_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "INSTALL_AND_RESTART"), tx(cx, "CANCEL")];
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx(cx, "UPDATE_NOW_APP_WILL_CLOSE_REPLACE"),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| page.update_action(json!({ "do": "apply" }), cx)).ok();
        })
        .detach();
    }

    // ---------- portal ----------

    fn load_portal(&mut self, cx: &mut Context<Self>) {
        if self.portal_loading {
            return;
        }
        self.portal_loading = true;
        request(cx, Method::Get, "/api/portal", |page, answer, _cx| {
            page.portal_loading = false;
            match answer {
                Ok(data) => {
                    page.portal = Some(data);
                    page.portal_error = error_after_load(page.portal_error.take(), std::mem::take(&mut page.portal_keep_error));
                    if !page.portal_touched {
                        page.sync_portal_form();
                        page.inputs_dirty = true;
                    }
                }
                Err(e) => page.portal_error = Some(e),
            }
        });
    }

    fn sync_portal_form(&mut self) {
        let Some(data) = self.portal.as_ref() else {
            return;
        };
        let s = &data["settings"];
        self.p_enabled = s["enabled"].as_bool().unwrap_or(false);
        let model = text(s, "model").to_string();
        self.p_model = if model.is_empty() { "small".into() } else { model };
        self.p_port = num_text(&s["port"]);
        self.p_cert = text(s, "certPath").to_string();
        self.p_mb = num_text(&s["maxUploadMb"]);
        self.p_day = num_text(&s["jobsPerDay"]);
        self.p_keep = num_text(&s["keepHours"]);
        self.p_seen = text(data, "seen").to_string();
    }

    fn portal_body(&self) -> Value {
        portal_body_v(self.p_enabled, &self.p_port, &self.p_cert, &self.p_pw, &self.p_mb, &self.p_day, &self.p_keep, &self.p_model, &self.p_seen)
    }

    fn save_portal(&mut self, cx: &mut Context<Self>) {
        if self.portal_saving {
            return;
        }
        let body = self.portal_body();
        self.portal_saving = true;
        cx.notify();
        kit::request_coded(cx, Method::Put(body), "/api/portal", |page, answer, cx| {
            page.portal_saving = false;
            match answer {
                Ok(data) => {
                    page.p_seen = text(&data, "seen").to_string();
                    page.portal = Some(data);
                    page.portal_error = None;
                    page.portal_touched = false;
                    page.p_pw = String::new();
                    page.inputs_dirty = true;
                }
                Err((code, e)) => {
                    page.portal_error = Some(e);
                    if code.as_deref() == Some("RECORD_CHANGED_ELSEWHERE") {
                        // changed in another window (e.g. switched off): the form shows the stored settings, never saved over
                        page.portal_touched = false;
                        page.portal_keep_error = true; // the reload must not wipe the sentence: the save was not done
                        page.load_portal(cx);
                    }
                }
            }
        });
    }

    fn invite_guest(&mut self, cx: &mut Context<Self>) {
        let name = self.guest_name.trim().to_string();
        if name.is_empty() {
            self.portal_error = Some(tx(cx, "GIVE_NAME_SO_KNOW_WHOSE_CODE").to_string());
            cx.notify();
            return;
        }
        self.portal_touched = true; // keep the typed form while the list reloads
        request(cx, Method::Post(json!({ "name": name })), "/api/portal/guests", |page, answer, cx| {
            match answer {
                Ok(val) => {
                    page.new_code = Some(text(&val, "code").to_string());
                    page.guest_name = String::new();
                    page.portal_touched = false;
                    page.load_portal(cx);
                }
                Err(e) => page.portal_error = Some(e),
            }
        });
    }

    fn revoke_guest(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "REVOKE"), tx(cx, "CANCEL")];
        let shown = said(cx, &name);
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx_with(cx, "REVOKE_S_CODE_THEIR_JOBS_FILES", &[shown.as_ref()]),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                page.new_code = None;
                request(cx, Method::Delete, format!("/api/portal/guests/{}", encode(&id)), |page, answer, cx| {
                    if let Err(e) = answer {
                        page.portal_error = Some(e);
                        page.portal_keep_error = true; // the guest still has access: the reload must not wipe that
                    }
                    page.load_portal(cx);
                });
            })
            .ok();
        })
        .detach();
    }

    // ---------- backup ----------

    fn load_backup_files(&mut self, cx: &mut Context<Self>) {
        if self.bk_loading {
            return;
        }
        self.bk_loading = true;
        request(cx, Method::Get, "/api/backup/files", |page, answer, _| {
            page.bk_loading = false;
            if let Ok(val) = answer {
                if let Some(arr) = val.as_array() {
                    page.bk_files = arr.clone();
                }
            }
        });
    }

    fn export_backup(&mut self, cx: &mut Context<Self>) {
        if self.bk_busy.is_some() {
            return;
        }
        let sections: Vec<&str> = PARTS.iter().map(|(k, _)| *k).filter(|k| self.bk_out.contains(*k)).collect();
        let items: Vec<String> =
            self.bk_files.iter().filter_map(|i| i["id"].as_str().map(str::to_string)).filter(|id| self.bk_out_files.contains(id)).collect();
        if sections.is_empty() && items.is_empty() {
            return;
        }
        let pass = self.bk_pass.clone();
        let body = json!({ "sections": sections, "password": if pass.is_empty() { Value::Null } else { json!(pass) }, "items": items });
        self.bk_busy = Some(tx(cx, "EXPORTING_MODELS_MAY_TAKE_FEW_MINUTES").to_string());
        self.bk_msg = None;
        cx.notify();
        request(cx, Method::Post(body), "/api/backup/export", |page, answer, cx| {
            page.bk_busy = None;
            match answer {
                Ok(val) => {
                    let size = mb(val["size"].as_f64().unwrap_or(0.0));
                    let path = text(&val, "path");
                    page.bk_msg = Some((true, tx_with(cx, "EXPORTED", &[size.as_str(), path.as_ref()]).to_string()));
                    page.bk_pass = String::new();
                    page.inputs_dirty = true;
                }
                Err(e) => page.bk_msg = Some((false, e)),
            }
        });
    }

    fn inspect_backup(&mut self, cx: &mut Context<Self>) {
        let path = self.bk_path.trim().to_string();
        if path.is_empty() || self.bk_busy.is_some() {
            return;
        }
        self.bk_busy = Some(tx(cx, "CHECKING_FILE").to_string());
        self.bk_msg = None;
        self.bk_inspect = None;
        cx.notify();
        request(cx, Method::Post(json!({ "path": path })), "/api/backup/inspect", |page, answer, _| {
            page.bk_busy = None;
            match answer {
                Ok(val) => {
                    page.bk_in = val["sections"]
                        .as_array()
                        .map(|a| a.iter().filter_map(Value::as_str).filter(|s| *s != "secrets").map(str::to_string).collect())
                        .unwrap_or_default();
                    page.bk_in_files = val["items"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|i| i["id"].as_str().map(str::to_string)).collect())
                        .unwrap_or_default();
                    page.bk_inspect = Some(val);
                    page.bk_rights = false;
                    page.bk_in_pass = String::new();
                    page.inputs_dirty = true;
                }
                Err(e) => page.bk_msg = Some((false, e)),
            }
        });
    }

    fn import_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bk_busy.is_some() {
            return;
        }
        let path = self.bk_path.trim().to_string();
        let sections: Vec<String> = PARTS.iter().map(|(k, _)| k.to_string()).filter(|k| self.bk_in.contains(k)).collect();
        let items: Vec<String> = self
            .bk_inspect
            .as_ref()
            .and_then(|v| v["items"].as_array().cloned())
            .map(|a| a.iter().filter_map(|i| i["id"].as_str().map(str::to_string)).filter(|id| self.bk_in_files.contains(id)).collect())
            .unwrap_or_default();
        if sections.is_empty() && items.is_empty() {
            return;
        }
        let buttons = [tx(cx, "IMPORT"), tx(cx, "CANCEL")];
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx(cx, "ONLY_IMPORT_FILES_MADE_BY_SOMEONE"),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        let pass = self.bk_in_pass.clone();
        let rights = self.bk_rights;
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                let body = json!({
                    "path": path,
                    "sections": sections,
                    "password": if pass.is_empty() { Value::Null } else { json!(pass) },
                    "restoreRights": rights,
                    "items": items,
                    "programs": false,
                });
                page.send_import(body, cx);
            })
            .ok();
        })
        .detach();
    }

    /// `POST /api/backup/import`; a file holding program-like files is refused (BACKUP_HAS_PROGRAM_FILES) until
    /// the user says yes to the server's own sentence (BackupCard.jsx:59).
    fn send_import(&mut self, body: Value, cx: &mut Context<Self>) {
        self.bk_busy = Some(tx(cx, "IMPORTING").to_string());
        self.bk_msg = None;
        cx.notify();
        let again = body.clone();
        kit::request_coded(cx, Method::Post(body), "/api/backup/import", move |page, answer, cx| {
                    page.bk_busy = None;
                    match answer {
                        Ok(val) => {
                            let mut lines = vec![tx(cx, "IMPORTED").to_string()];
                            let notes = if val["noteCodes"].is_array() {
                                format_notes(cx, &val["noteCodes"])
                            } else {
                                format_notes(cx, &val["notes"])
                            };
                            lines.extend(notes);
                            page.bk_msg = Some((true, lines.join("\n")));
                            page.bk_inspect = None;
                            page.reload_all(cx);
                        }
                        Err((code, e)) if needs_program_consent(code.as_deref(), &again) => page.bk_ask_programs = Some((e, again)),
                        Err((_, e)) => page.bk_msg = Some((false, e)),
                    }
                });
    }

    /// The second question of an import refused for program-like files; only an explicit yes sends `programs: true`.
    fn ask_programs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((said, mut body)) = self.bk_ask_programs.take() else { return };
        // the file the answer is about comes first: the question must say which backup holds the programs
        let question = format!("{}\n\n{said}\n\n{}", body["path"].as_str().unwrap_or_default(), tx(cx, "IMPORT_PROGRAM_FILES_ANYWAY"));
        let buttons = [tx(cx, "IMPORT"), tx(cx, "CANCEL")];
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            let yes = prompt.await == Ok(0);
            this.update(cx, |page, cx| {
                if yes {
                    body["programs"] = json!(true);
                    page.send_import(body, cx);
                } else {
                    page.bk_msg = Some((false, said));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// After an import everything on screen may be older than what the file carried.
    fn reload_all(&mut self, cx: &mut Context<Self>) {
        self.lang_touched = false;
        self.lang_synced = false;
        self.theme_touched = false;
        self.hidden_synced = false;
        self.settings_touched = false;
        self.portal_touched = false;
        self.folders_loaded = false;
        self.limits = None;
        self.modules = None;
        self.lib = None;
        self.up = None;
        self.portal = None;
        self.bk_files = Vec::new();
        self.inputs_dirty = true;
        self.load_missing(cx);
        self.load_deep(cx);
    }

    fn toggle_row(label: String, on: bool) -> SharedString {
        format!("{} {}", if on { "✓" } else { "☐" }, label).into()
    }

    /// Fills every text box with what the server or a file said; typing back does not bounce.
    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.key_dirty) && self.rkey_in.read(cx).value().as_ref() != self.rkey {
            let want = self.rkey.clone();
            self.rkey_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        if std::mem::take(&mut self.acct_dirty) {
            let a = self.acct_open.as_deref().and_then(|id| find_account(&self.accounts, id));
            let field = |k: &str| a.and_then(|a| a[k].as_str()).unwrap_or_default().to_string();
            let key = self.acct_open.as_ref().and_then(|id| self.keys.get(&format!("acct:{id}"))).and_then(Value::as_str).unwrap_or_default().to_string();
            let want = [(self.acct_name_in.clone(), field("name")), (self.acct_model_in.clone(), field("rmodel")), (self.acct_url_in.clone(), field("rurl")), (self.acct_key_in.clone(), key)];
            for (e, v) in want {
                if e.read(cx).value().as_ref() != v {
                    e.update(cx, |s, cx| s.set_value(v, window, cx));
                }
            }
        }
        if !self.inputs_dirty {
            return;
        }
        self.inputs_dirty = false;
        let sync = |e: &Entity<InputState>, desired: &str, window: &mut Window, cx: &mut Context<SettingsPage>| {
            if e.read(cx).value().as_ref() != desired {
                e.update(cx, |s, cx| s.set_value(desired.to_string(), window, cx));
            }
        };
        sync(&self.rmodel_in, &self.rmodel, window, cx);
        sync(&self.rurl_in, &self.rurl, window, cx);
        sync(&self.rkey_in, &self.rkey, window, cx);
        sync(&self.exp_in, &self.exp, window, cx);
        sync(&self.name_in, &self.name, window, cx);
        if self.gloss_in.read(cx).value().as_ref() != self.gloss {
            let want = self.gloss.clone();
            self.gloss_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        sync(&self.up_days_in, &self.up_days_shown(), window, cx);
        sync(&self.up_token_in, &self.up_token_field, window, cx);
        sync(&self.port_in, &self.p_port, window, cx);
        sync(&self.cert_in, &self.p_cert, window, cx);
        sync(&self.cert_pw_in, &self.p_pw, window, cx);
        sync(&self.mb_in, &self.p_mb, window, cx);
        sync(&self.day_in, &self.p_day, window, cx);
        sync(&self.keep_in, &self.p_keep, window, cx);
        sync(&self.guest_in, &self.guest_name, window, cx);
        sync(&self.bk_pass_in, &self.bk_pass, window, cx);
        sync(&self.bk_path_in, &self.bk_path, window, cx);
        sync(&self.bk_in_pass_in, &self.bk_in_pass, window, cx);
    }

    /// The days box takes the server number only while nobody typed in it.
    fn up_days_shown(&self) -> String {
        if self.up_days.is_empty() { self.up.as_ref().map(|u| num_text(&u["days"])).unwrap_or_default() } else { self.up_days.clone() }
    }
}

/// The saved key of a `provider|url` slot; no provider, no key (context.jsx: `(chosen.refine && keys[slot]) || ''`).
/// The server's stand-in for a key that is set (Prefs.Mask): sending it back keeps the key.
const KEY_MASK: &str = "********";

/// What to store when the key box goes from `old` to `new`: typing into the mask replaces it, never joins it.
fn key_edit(old: &str, new: &str) -> String {
    if old != KEY_MASK || new == KEY_MASK {
        return new.to_string();
    }
    // stars left or right of what was typed are the mask's remains (all stars: clear the key)
    new.trim_matches('*').to_string()
}

fn key_for(keys: &Map<String, Value>, racct: &str, refine: &str, rurl: &str) -> String {
    if refine.is_empty() {
        return String::new();
    }
    keys.get(&key_slot(racct, refine, rurl)).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// Where the key box reads and writes: the account in use, else the `provider|url` it was typed for (accounts.js keySlot).
fn key_slot(racct: &str, refine: &str, rurl: &str) -> String {
    if racct.is_empty() { format!("{refine}|{rurl}") } else { format!("acct:{racct}") }
}

/// The `PUT /api/prefs` body that stores one key ('' deletes it, the mask keeps it).
fn key_put_body(slot: &str, key: &str) -> Value {
    json!({ "keys": { slot: key } })
}

/// The account in use (`vt-settings.racct`); '' none.
fn racct_of(settings: &Map<String, Value>) -> &str {
    settings.get("racct").and_then(Value::as_str).unwrap_or_default()
}

/// The chosen parts that are listed but no longer installed (an update replaced the Python runtime).
fn gone_parts(chosen: Option<&[String]>, list: &[ModuleItem]) -> Vec<String> {
    chosen.unwrap_or_default().iter().filter(|id| list.iter().any(|m| m.id == **id && !m.installed)).cloned().collect()
}

/// A key typed while no account was in use: switching to an account lets the app move it or add an account (context.jsx pickAccount).
fn typed_key_without_account(settings: &Map<String, Value>, keys: &Map<String, Value>, refine: &str, rurl: &str) -> bool {
    racct_of(settings).is_empty() && !key_for(keys, "", refine, rurl).is_empty()
}

/// `vt-accounts`: `[{id, name, refine, rurl, rmodel}]`, entries without an id dropped (accounts.js parseAccounts).
/// The fresh list with this page's changes only: an account deleted elsewhere stays gone unless it was made here,
/// an account edited here takes this page's copy, one made here and not saved yet is added, one deleted here goes.
fn merge_accounts(local: &[Value], fresh: &[Value], added: &HashSet<String>, edited: &HashSet<String>, deleted: &HashSet<String>) -> Vec<Value> {
    let id = |a: &Value| a["id"].as_str().unwrap_or_default().to_string();
    let mine = |want: &str| local.iter().find(|a| id(a) == want);
    let kept = fresh.iter().filter(|a| !deleted.contains(&id(a))).map(|a| match mine(&id(a)) {
        Some(edit) if edited.contains(&id(a)) || added.contains(&id(a)) => edit.clone(),
        _ => a.clone(),
    });
    let new = local.iter().filter(|a| added.contains(&id(a)) && !deleted.contains(&id(a)) && !fresh.iter().any(|f| id(f) == id(a))).cloned();
    kept.chain(new).collect()
}

/// The fields of `vt-settings` this page owns.
const SETTINGS_FIELDS: [&str; 8] = ["accents", "refine", "rmodel", "rurl", "exp", "name", "gloss", "racct"];

/// The saved `vt-settings` with only the fields this page changed since it last read or wrote them (`mine` differs
/// from `seen`); every other field, and the account in use when not picked here, stays as saved. Never the key.
fn settings_write(fresh: Option<&str>, seen: &Map<String, Value>, mine: &Map<String, Value>) -> Map<String, Value> {
    let mut obj = match fresh.and_then(|raw| serde_json::from_str::<Value>(raw).ok()) {
        Some(Value::Object(obj)) => obj,
        _ => seen.clone(),
    };
    for k in SETTINGS_FIELDS {
        if mine.get(k) != seen.get(k) {
            match mine.get(k) {
                Some(v) => obj.insert(k.into(), v.clone()),
                None => obj.remove(k),
            };
        }
    }
    obj.remove("rkey");
    obj
}

/// The saved hidden list with every feature this page showed or hid set its way.
fn fresh_hidden(fresh: Option<&str>, wants: &std::collections::HashMap<String, bool>) -> Vec<String> {
    let mut list: Vec<String> = fresh.map(parse_hidden).unwrap_or_default();
    list.retain(|x| !wants.contains_key(x));
    list.extend(wants.iter().filter(|(_, hide)| **hide).map(|(id, _)| id.clone()));
    list.sort();
    list
}

fn parse_accounts(text: &str) -> Vec<Value> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(list)) => list.into_iter().filter(|a| a["id"].as_str().is_some_and(|id| !id.is_empty())).collect(),
        _ => Vec::new(),
    }
}

fn find_account<'a>(list: &'a [Value], id: &str) -> Option<&'a Value> {
    list.iter().find(|a| a["id"] == id)
}

/// (racct, refine, rurl, rmodel) the settings take with this account in use; none: no AI (accounts.js applyAccount).
fn account_fields(a: Option<&Value>) -> (String, String, String, String) {
    let f = |k: &str| a.and_then(|a| a[k].as_str()).unwrap_or_default().to_string();
    (f("id"), f("refine"), f("rurl"), f("rmodel"))
}

/// Settings from before accounts (no racct) take the one account that matches them (accounts.js adopt).
fn adopt_account(settings: &Map<String, Value>, list: &[Value]) -> Option<String> {
    let s = |k: &str| settings.get(k).and_then(Value::as_str).unwrap_or_default();
    if settings.contains_key("racct") || s("refine").is_empty() {
        return None;
    }
    let same: Vec<&Value> = list
        .iter()
        .filter(|a| ["refine", "rurl", "rmodel"].iter().all(|k| a[*k].as_str().unwrap_or_default() == s(*k)))
        .collect();
    match same.as_slice() {
        [one] => one["id"].as_str().map(str::to_string),
        _ => None,
    }
}

/// Applies `patch` to account `id`; None when nothing changed, else whether its provider or address moved
/// (its saved key must then be dropped: a key typed for one server is never sent to another, context.jsx changeAccount).
fn edit_account(list: &mut [Value], id: &str, patch: &[(&str, String)]) -> Option<bool> {
    let a = list.iter_mut().find(|a| a["id"] == id)?.as_object_mut()?;
    let mut changed = false;
    let mut moved = false;
    for (k, v) in patch {
        if a.get(*k).and_then(Value::as_str).unwrap_or_default() != v.as_str() {
            changed = true;
            moved |= *k == "refine" || *k == "rurl";
            a.insert((*k).to_string(), json!(v));
        }
    }
    changed.then_some(moved)
}

/// An 8-hex id no account has yet (accounts.js newId).
fn new_account_id(list: &[Value], seed: u128) -> String {
    let mut n = seed as u32;
    loop {
        let id = format!("{n:08x}");
        if find_account(list, &id).is_none() {
            return id;
        }
        n = n.wrapping_add(1);
    }
}

/// A provider's shown name (AccountSwitch.jsx providerName).
fn provider_label(id: &str, cx: &App) -> SharedString {
    PROVIDERS.iter().find(|(p, _)| *p == id).map(|(_, label)| tx(cx, label)).unwrap_or_else(|| id.to_string().into())
}

/// An account's shown name: its own, else its provider's (AccountSwitch.jsx accountName).
fn account_name(a: &Value, cx: &App) -> SharedString {
    match a["name"].as_str().unwrap_or_default() {
        "" => provider_label(a["refine"].as_str().unwrap_or_default(), cx),
        name => name.to_string().into(),
    }
}

/// The lang code and its argument for a `POST /api/prefs/test` answer (TranslationPage.jsx TESTED); the provider's words never.
fn tested_code(r: &Value) -> (&'static str, String) {
    let code = match r["result"].as_str().unwrap_or_default() {
        "ok" => "ACC_RESULT_OK",
        "wrong_key" => "ACC_RESULT_WRONG_KEY",
        "no_quota" => "ACC_RESULT_NO_QUOTA",
        "unreachable" => "ACC_RESULT_UNREACHABLE",
        "address" => "AI_ADDRESS_MUST_HTTPS_COMPUTER",
        "missing" => "ACC_RESULT_MISSING",
        _ => {
            let status = r["status"].as_u64().unwrap_or(0);
            return ("ACC_RESULT_FAILED", if status > 0 { format!(" (HTTP {status})") } else { String::new() });
        }
    };
    (code, String::new())
}

/// The vt-settings object: every field the web context keeps, the key left out (it lives encrypted in `keys`).
fn settings_body(raw: &Map<String, Value>, accents: bool, refine: &str, rmodel: &str, rurl: &str, exp: &str, name: &str, gloss: &str) -> Value {
    let mut obj = raw.clone();
    obj.insert("accents".into(), json!(accents));
    obj.insert("refine".into(), json!(refine));
    obj.insert("rmodel".into(), json!(rmodel));
    obj.insert("rurl".into(), json!(rurl));
    obj.insert("exp".into(), json!(exp));
    obj.insert("name".into(), json!(name));
    obj.insert("gloss".into(), json!(gloss));
    obj.remove("rkey");
    Value::Object(obj)
}

/// The `PUT /api/portal` body: like the web, a mistyped or zero number falls back to its default.
/// The portal message after a successful read: an old one goes, unless the read follows a refusal (`keep`).
fn error_after_load(current: Option<String>, keep: bool) -> Option<String> {
    current.filter(|_| keep)
}

#[allow(clippy::too_many_arguments)]
fn portal_body_v(enabled: bool, port: &str, cert: &str, pw: &str, max_mb: &str, per_day: &str, keep_h: &str, model: &str, seen: &str) -> Value {
    fn n(v: &str, default: u32) -> u32 {
        match v.trim().parse::<u64>() {
            Ok(x) if x > 0 && x <= u32::MAX as u64 => x as u32,
            _ => default,
        }
    }
    json!({
        "settings": {
            "enabled": enabled,
            "port": n(port, 8443),
            "certPath": cert,
            "maxUploadMb": n(max_mb, 500),
            "jobsPerDay": n(per_day, 10),
            "keepHours": n(keep_h, 24),
            "model": model,
        },
        "certPassword": (!pw.is_empty()).then(|| pw.to_string()),
        "seen": seen,
    })
}

impl SettingsPage {
    fn card_shell(title: SharedString, cx: &App) -> Div {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .child(div().text_sm().text_color(theme.muted_foreground).child(title))
    }

    fn language_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let active = kit::language(cx);

        let chips: Vec<_> = LANGUAGES
            .iter()
            .map(|&(code, name)| {
                let on = code == active;
                div()
                    .id(SharedString::from(format!("settings-lang-{code}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(SharedString::from(name))
                    .on_click(cx.listener(move |page, _, _, cx| page.choose_language(code, cx)))
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().text_color(muted).child(tx(cx, "INTERFACE_LANGUAGE")))
            .child(div().flex().flex_wrap().gap_2().children(chips))
            .children(self.lang_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
    }

    fn theme_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chips: Vec<_> = THEMES
            .iter()
            .map(|(id, code, colors)| {
                let on = *id == self.theme;
                let dots: Vec<_> = colors.iter().map(|c| div().size_3().mr_1().rounded_full().bg(gpui::rgb(*c))).collect();
                div()
                    .id(SharedString::from(format!("settings-theme-{id}")))
                    .flex()
                    .items_center()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .cursor_pointer()
                    .when(on, |d| d.bg(cx.theme().secondary).text_color(cx.theme().primary))
                    .children(dots)
                    .child(tx(cx, code))
                    .on_click(cx.listener(move |page, _, _, cx| page.choose_theme(id, cx)))
            })
            .collect();
        Self::card_shell(tx(cx, "THEME"), cx).child(div().flex().flex_wrap().gap_2().children(chips))
    }

    /// Is a licence to accept before this part downloads (its own or a required part's)?
    fn needs_license(&self, id: &str) -> bool {
        let list = self.modules.as_deref().unwrap_or_default();
        list.iter().any(|m| m.id == id && !m.installed) && !licensed(id, list).is_empty()
    }

    /// Every licence that applies to a download and the one "I agree" for it; None when nothing needs accepting.
    /// Shared by the parts card and the features card.
    fn licence_box(&self, id: &str, cx: &mut Context<Self>) -> Option<Div> {
        if !self.needs_license(id) {
            return None;
        }
        let (line, picked, accent, muted) = {
            let theme = cx.theme();
            (theme.border, theme.secondary, theme.primary, theme.muted_foreground)
        };
        let list = self.modules.as_deref().unwrap_or_default();
        let licences: Vec<(String, String)> = licensed(id, list)
            .iter()
            .map(|p| (from_server(cx, p.name_code.as_deref(), None, &p.name).to_string(), said(cx, &p.license).to_string()))
            .collect();
        let agreed = self.agreed.contains(id);
        let agree_id = id.to_string();
        let label: SharedString = format!("{} {}", if agreed { "✓" } else { "☐" }, tx(cx, "I_AGREE")).into();
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .children(licences.iter().map(|(n, l)| {
                    let shown: SharedString = if licences.len() > 1 { format!("{n}: {l}").into() } else { l.clone().into() };
                    div().text_sm().text_color(muted).child(shown)
                }))
                .child(
                    div()
                        .id(SharedString::from(format!("settings-mod-agree-{id}")))
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(line)
                        .cursor_pointer()
                        .when(agreed, |d| d.bg(picked).text_color(accent))
                        .child(label)
                        .on_click(cx.listener(move |page, _, _, cx| {
                            if !page.agreed.remove(&agree_id) {
                                page.agreed.insert(agree_id.clone());
                            }
                            cx.notify();
                        })),
                ),
        )
    }

    /// Under a feature: "Needs: <part> (optional) · N MB on disk | not downloaded", Download / Delete for each part
    /// the feature names. The same install and remove as the parts card (FeaturesCard.jsx `need`).
    fn feature_needs(&self, code: &'static str, cx: &mut Context<Self>) -> Option<Div> {
        let list = self.modules.as_deref()?;
        let shown = feature_parts(&needs_of(&kit::feature_id(code)), list);
        if shown.is_empty() {
            return None;
        }
        let (muted, accent) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.primary)
        };
        let busy = self.module_busy();
        let mut parts: Vec<Div> = Vec::new();
        for (m, optional) in shown {
            let name = from_server(cx, m.name_code.as_deref(), None, &m.name);
            let label = if optional { tx_with(cx, "SY_OPTIONAL_PART", &[name.as_ref()]) } else { name };
            let state = if m.installed { tx_with(cx, "SY_DISK_MB", &[&m.disk.to_string()]) } else { tx(cx, "SY_NOT_DOWNLOADED") };
            let id = m.id.clone();
            let raw_name = m.name.clone();
            let needs_license = self.needs_license(&id);
            let agreed = self.agreed.contains(&id);
            let button = if m.installed {
                m.removable.then(|| {
                    Button::new(SharedString::from(format!("settings-feat-del-{code}-{id}")))
                        .small()
                        .label(tx(cx, "DELETE"))
                        .disabled(busy)
                        .on_click(cx.listener(move |page, _, window, cx| page.remove_module(id.clone(), raw_name.clone(), window, cx)))
                })
            } else {
                Some(
                    Button::new(SharedString::from(format!("settings-feat-add-{code}-{id}")))
                        .small()
                        .when(!busy && (!needs_license || agreed), |b| b.primary())
                        .label(tx(cx, "DOWNLOAD"))
                        .on_click({
                            let id = id.clone();
                            cx.listener(move |page, _, _, cx| page.install_module(id.clone(), needs_license, cx))
                        }),
                )
            };
            let licence = self.licence_box(&m.id, cx);
            parts.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().text_color(muted).child(format!("{label} · {state}")))
                            .children(button),
                    )
                    .children(licence),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .pl_3()
                .child(div().text_sm().text_color(accent).child(tx(cx, "SY_NEEDS_PARTS")))
                .children(parts),
        )
    }

    fn features_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (muted, danger) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.danger)
        };
        let rows: Vec<_> = crate::pages::PAGES
            .iter()
            .map(|(code, _)| *code)
            .filter(|code| !kit::feature_fixed(code))
            .map(|code| {
                let on = !kit::hidden(code, cx);
                let label = Self::toggle_row(tx(cx, code).to_string(), on);
                let chip = div()
                    .id(SharedString::from(format!("settings-feature-{code}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .cursor_pointer()
                    .when(on, |d| d.bg(cx.theme().secondary).text_color(cx.theme().primary))
                    .when(!on, |d| d.text_color(muted))
                    .child(label)
                    .on_click(cx.listener(move |page, _, _, cx| page.toggle_feature(code, cx)));
                div().flex().flex_col().gap_1().child(div().flex().child(chip)).children(self.feature_needs(code, cx))
            })
            .collect();
        Self::card_shell(tx(cx, "MODULES_AND_FEATURES"), cx)
            .child(div().flex().flex_col().gap_2().children(rows))
            .children(self.settings_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(self.module_job_panel(cx))
            .children(self.unused_question(cx))
            .children(self.leftovers_box(cx))
            .child(div().text_sm().text_color(muted).child(tx(cx, "TURNING_OFF_ONLY_HIDES_TAB_BROWSER")))
    }

    fn folders_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);

        let export_empty = self.export_root.is_empty();
        let export_label: SharedString = if export_empty { "…".into() } else { self.export_root.clone().into() };
        let import_empty = self.import_root.is_empty();
        let import_label: SharedString = if import_empty { r"C:\Videos".into() } else { self.import_root.clone().into() };
        let data_dir = if self.data_dir.is_empty() { "…" } else { self.data_dir.as_str() };
        let hint = tx_with(cx, "APPLIES_EVERY_BROWSER_OPENING_APP_MACHINE", &[data_dir]);

        let auto_on = self.auto_export;
        let auto_label: SharedString = format!("{} {}", if auto_on { "✓" } else { "☐" }, tx(cx, "AUTOMATICALLY_COPY_EVERY_RESULT_FOLDER")).into();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().text_color(muted).child(tx(cx, "FOLDER")))
            .child(div().text_sm().text_color(muted).child(tx(cx, "OUTPUT_FOLDER")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        Button::new("settings-pick-export")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_folder(FolderField::Export, cx))),
                    )
                    .child(div().flex_1().when(export_empty, |d| d.text_color(muted)).child(export_label)),
            )
            .child(
                div().flex().child(
                    div()
                        .id("settings-auto-export")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(line)
                        .cursor_pointer()
                        .when(auto_on, |d| d.bg(picked).text_color(accent))
                        .child(auto_label)
                        .on_click(cx.listener(|page, _, _, cx| {
                            page.auto_export = !page.auto_export;
                            page.folders_dirty = true;
                            page.folders_saved = false;
                            cx.notify();
                        })),
                ),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "IMPORT_FOLDER_OPENED_WHEN_CLICK_CHOOSE")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        Button::new("settings-pick-import")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_folder(FolderField::Import, cx))),
                    )
                    .child(div().flex_1().when(import_empty, |d| d.text_color(muted)).child(import_label)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("settings-save-folders")
                            .primary()
                            .label(tx(cx, if self.folders_saving { "SENDING" } else { "SAVE_FOLDER" }))
                            .on_click(cx.listener(|page, _, _, cx| page.save_folders(false, cx))),
                    )
                    .child(
                        Button::new("settings-reset-folders")
                            .label(tx(cx, "RESET_TO_DEFAULT"))
                            .on_click(cx.listener(|page, _, _, cx| page.save_folders(true, cx))),
                    ),
            )
            .when(self.folders_saved, |d| d.child(div().text_sm().text_color(accent).child(tx(cx, "SAVED_READY_TO_USE"))))
            .children(self.folders_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(div().text_sm().text_color(muted).child(hint))
    }

    fn limits_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);

        let body = self.limits.as_ref().map(|state| {
            let cores_text = state.cores.to_string();
            let nvidia = if state.nvidia { " · card NVIDIA" } else { "" };
            let amd = if state.amd { " · card AMD" } else { "" };
            let hw = tx_with(cx, "THIS_MACHINE_HAS_CPU_THREADS", &[&cores_text, nvidia, amd]);

            let threads_label: SharedString = if state.limits.threads == 0 {
                tx(cx, "ALL")
            } else {
                state.limits.threads.to_string().into()
            };

            let threads_panel = self.threads_open.then(|| {
                let choices: Vec<_> = (0..=state.cores)
                    .map(|t| {
                        let label: SharedString = if t == 0 { tx(cx, "ALL") } else { t.to_string().into() };
                        let on = state.limits.threads == t;
                        div()
                            .id(SharedString::from(format!("settings-threads-{t}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .when(on, |d| d.bg(picked).text_color(accent))
                            .child(label)
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.threads_open = false;
                                page.update_limits(|l| l.threads = t, cx);
                            }))
                    })
                    .collect();
                div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(choices)
            });

            let job_chips: Vec<_> = (1..=8u32)
                .map(|n| {
                    let on = state.limits.max_jobs == n;
                    div()
                        .id(SharedString::from(format!("settings-maxjobs-{n}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(line)
                        .cursor_pointer()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(SharedString::from(n.to_string()))
                        .on_click(cx.listener(move |page, _, _, cx| page.update_limits(|l| l.max_jobs = n, cx)))
                })
                .collect();

            let low_on = state.limits.low_priority;
            let low_label: SharedString = format!("{} {}", if low_on { "✓" } else { "☐" }, tx(cx, "LOW_PRIORITY_LESS_LAG_WHILE_DOING")).into();
            let gpu_on = state.limits.gpu;
            let gpu_label: SharedString = format!("{} {}", if gpu_on { "✓" } else { "☐" }, tx(cx, "USE_THE_GPU")).into();
            let has_amd = state.amd;

            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_sm().text_color(muted).child(hw))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(div().text_sm().text_color(muted).child(tx(cx, "CPU_THREADS_ALLOWED")))
                        .child(
                            div()
                                .id("settings-threads-btn")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(line)
                                .cursor_pointer()
                                .when(self.threads_open, |d| d.bg(picked).text_color(accent))
                                .child(threads_label)
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.threads_open = !page.threads_open;
                                    cx.notify();
                                })),
                        ),
                )
                .children(threads_panel)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(div().text_sm().text_color(muted).child(tx(cx, "CONCURRENT_JOBS")))
                        .children(job_chips),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            div()
                                .id("settings-low-priority")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(line)
                                .cursor_pointer()
                                .when(low_on, |d| d.bg(picked).text_color(accent))
                                .child(low_label)
                                .on_click(cx.listener(|page, _, _, cx| page.update_limits(|l| l.low_priority = !l.low_priority, cx))),
                        )
                        .child(
                            div()
                                .id("settings-use-gpu")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(line)
                                .cursor_pointer()
                                .when(gpu_on, |d| d.bg(picked).text_color(accent))
                                .child(gpu_label)
                                .on_click(cx.listener(|page, _, _, cx| page.update_limits(|l| l.gpu = !l.gpu, cx))),
                        ),
                )
                .when(has_amd, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "AMD_GPU_VIDEO_EXPORT_ACCELERATED_AMF"))))
                .child(div().text_sm().text_color(muted).child(tx(cx, "APPLIES_JOBS_STARTED_AFTER_CHANGE_RAM")))
        });

        let loading = self.limits.is_none() && self.limits_error.is_none();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().text_color(muted).child(tx(cx, "RESOURCE_LIMITS")))
            .when(loading, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "CHECKING"))))
            .children(self.limits_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(body)
    }

    fn module_job_panel(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = cx.theme();
        let (line, accent, muted, danger) = (theme.border, theme.primary, theme.muted_foreground, theme.danger);

        if let Some(err) = self.module_job_error.clone() {
            return Some(div().p_2().rounded_md().border_1().border_color(line).text_sm().text_color(danger).child(err));
        }
        if self.module_sending {
            return Some(div().p_2().rounded_md().border_1().border_color(line).text_sm().text_color(muted).child(tx(cx, "SENDING")));
        }
        let job = self.module_job.as_ref()?;
        let id = text(job, "id").to_string();
        let status = text(job, "status");
        if status == "done" {
            let mut msg = tx(cx, if self.module_removing { "DELETED" } else { "INSTALLED_READY_USE_NEXT_RUN" }).to_string();
            if let Some(f) = freed_shown(self.module_freed, self.module_removing) {
                msg = format!("{msg} {}", tx_with(cx, "SY_FREED_MB", &[&f.to_string()]));
            }
            return Some(div().p_2().rounded_md().border_1().border_color(line).text_sm().text_color(accent).child(msg));
        }
        let live = status == "queued" || status == "running";
        let state_text = match status.as_ref() {
            "queued" => tx(cx, "WAITING"),
            "running" => tx(cx, "RUNNING"),
            "error" => tx(cx, "ERROR_2"),
            _ => status.clone(),
        };
        let step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), &text(job, "step")).to_string();
        let percent = job["percent"].as_f64().map(|p| p.round() as u64).unwrap_or(0);
        let summary = if !step.is_empty() && percent > 0 {
            format!("{state_text} — {step} ({percent}%)")
        } else if !step.is_empty() {
            format!("{state_text} — {step}")
        } else {
            state_text.to_string()
        };
        let cancel_id = id.clone();
        Some(
            div()
                .flex()
                .items_center()
                .gap_3()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(line)
                .child(div().flex_1().text_sm().child(summary))
                .when(live && !id.is_empty(), |d| {
                    d.child(
                        Button::new("settings-mod-cancel")
                            .label(tx(cx, "CANCEL"))
                            .on_click(cx.listener(move |page, _, _, cx| page.cancel_module_job(cancel_id.clone(), cx))),
                    )
                }),
        )
    }

    /// Files a removal or update could not delete: full path, open its folder, try again. None when there are none.
    fn leftovers_box(&self, cx: &mut Context<Self>) -> Option<Div> {
        let paths = leftover_paths(self.modules.as_deref().unwrap_or_default());
        if paths.is_empty() {
            return None;
        }
        let danger = cx.theme().danger;
        let muted = cx.theme().muted_foreground;
        let rows: Vec<_> = paths
            .into_iter()
            .enumerate()
            .map(|(i, path)| {
                let open = path.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().text_sm().child(path))
                    .child(
                        Button::new(SharedString::from(format!("settings-left-open-{i}")))
                            .label(tx(cx, "SY_OPEN_FOLDER"))
                            .on_click(cx.listener(move |page, _, _, cx| page.open_leftover(open.clone(), cx))),
                    )
            })
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(danger)
                .child(div().text_color(danger).child(tx(cx, "SY_DELETE_BY_HAND")))
                .child(div().text_sm().text_color(muted).child(tx(cx, "SY_DELETE_BY_HAND_ABOUT")))
                .children(rows)
                .child(
                    div().flex().child(
                        Button::new("settings-left-retry")
                            .label(tx(cx, "SY_TRY_DELETE_AGAIN"))
                            .on_click(cx.listener(|page, _, _, cx| page.retry_leftovers(cx))),
                    ),
                ),
        )
    }

    /// After a removal: "nothing needs X any more, remove it too?". Asked in the card (no dialog), never removed unasked.
    fn unused_question(&self, cx: &mut Context<Self>) -> Option<Div> {
        let id = self.module_unused.clone()?;
        let part = self.modules.iter().flatten().find(|m| m.id == id)?;
        let line = cx.theme().border;
        let name = from_server(cx, part.name_code.as_deref(), None, &part.name);
        let ask = tx_with(cx, "SY_ALSO_REMOVE_UNUSED", &[name.as_ref()]);
        let busy = self.module_busy();
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(line)
                .child(div().flex_1().text_sm().child(ask))
                .child(
                    Button::new("settings-unused-yes")
                        .primary()
                        .label(tx(cx, "DELETE"))
                        .disabled(busy)
                        .on_click(cx.listener(move |page, _, _, cx| {
                            if let Some(id) = page.module_unused.take() {
                                page.begin_remove(id, cx);
                            }
                        })),
                )
                .child(
                    Button::new("settings-unused-no")
                        .label(tx(cx, "CANCEL"))
                        .on_click(cx.listener(|page, _, _, cx| {
                            page.module_unused = None;
                            cx.notify();
                        })),
                ),
        )
    }

    fn modules_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, accent, muted, danger) = (theme.border, theme.primary, theme.muted_foreground, theme.danger);
        let busy = self.module_busy();

        let rows: Vec<_> = self
            .modules
            .as_ref()
            .into_iter()
            .flatten()
            .map(|m| {
                let id = m.id.clone();
                let raw_name = m.name.clone();
                let name = from_server(cx, m.name_code.as_deref(), None, &m.name);
                let about = from_server(cx, m.about_code.as_deref(), None, &m.about);
                let installed = m.installed;
                let removable = m.removable;
                // a part it needs comes along: its licence too
                let needs_license = self.needs_license(&id);
                let agreed = self.agreed.contains(&id);
                let disk_line: String = if installed {
                    if m.disk > 0 { tx_with(cx, "SY_DISK_MB", &[&m.disk.to_string()]).to_string() } else { String::new() }
                } else {
                    tx(cx, "SY_NOT_DOWNLOADED").to_string()
                };
                let needs_line: Option<String> = (!m.requires.is_empty()).then(|| {
                    let names: Vec<String> = m
                        .requires
                        .iter()
                        .map(|r| match self.modules.iter().flatten().find(|p| p.id == *r) {
                            Some(p) => from_server(cx, p.name_code.as_deref(), None, &p.name).to_string(),
                            None => r.clone(),
                        })
                        .collect();
                    format!("{} {}", tx(cx, "SY_NEEDS_PARTS"), names.join(", "))
                });

                let agree_toggle = self.licence_box(&id, cx);

                let action = if installed {
                    let del_id = id.clone();
                    let del_name = raw_name;
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(accent).child(tx(cx, "AVAILABLE")))
                        .when(removable, |d| {
                            d.child(
                                Button::new(SharedString::from(format!("settings-mod-del-{id}")))
                                    .label(tx(cx, "DELETE"))
                                    .on_click(cx.listener(move |page, _, window, cx| {
                                        page.remove_module(del_id.clone(), del_name.clone(), window, cx);
                                    })),
                            )
                        })
                } else {
                    let add_id = id.clone();
                    let can_download = !busy && (!needs_license || agreed);
                    div().flex().items_center().child(
                        Button::new(SharedString::from(format!("settings-mod-add-{id}")))
                            .when(can_download, |b| b.primary())
                            .label(tx(cx, "DOWNLOAD"))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.install_module(add_id.clone(), needs_license, cx);
                            })),
                    )
                };

                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(name)
                            .child(div().text_sm().text_color(muted).child(about))
                            .when(!disk_line.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(disk_line.clone())))
                            .children(needs_line.map(|l| div().text_sm().text_color(muted).child(l)))
                            .children(agree_toggle),
                    )
                    .child(action)
            })
            .collect();

        let job_view = self.module_job_panel(cx);
        let loading = self.modules.is_none() && self.modules_error.is_none();
        let gone = !gone_parts(self.chosen.as_deref(), self.modules.as_deref().unwrap_or_default()).is_empty();
        let gone_notice = gone.then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_sm().text_color(danger).child(tx(cx, "PARTS_GONE_AFTER_UPDATE")))
                .child(div().flex().child(
                    Button::new("settings-mod-gone")
                        .primary()
                        .label(tx(cx, "DOWNLOAD_SELECTED"))
                        .disabled(busy)
                        .on_click(cx.listener(|page, _, _, cx| page.restore_gone(cx))),
                ))
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_sm().text_color(muted).child(tx(cx, "COMPONENTS")))
                    .child(
                        Button::new("settings-mod-refresh")
                            .label(tx(cx, "CHECK_AGAIN"))
                            .on_click(cx.listener(|page, _, _, cx| page.load_modules(cx))),
                    ),
            )
            .when(loading, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "CHECKING"))))
            .children(self.modules_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(gone_notice)
            .children(rows)
            .children(job_view)
            .children(self.unused_question(cx))
            .children(self.leftovers_box(cx))
            .child(div().text_sm().text_color(muted).child(tx(cx, "DOWNLOADING_REQUIRES_NETWORK_CONNECTION_SEPARATE_WINDOW")))
            .child(
                div().flex().items_center().gap_3().child(
                    Button::new("settings-quit-app")
                        .label(tx(cx, "QUIT_APP"))
                        .on_click(cx.listener(|page, _, window, cx| page.quit_app(window, cx))),
                ),
            )
            .when(self.quit_done, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "SHUT_DOWN_CAN_CLOSE_TAB"))))
    }
}

impl SettingsPage {
    fn set_refine(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == self.refine {
            return;
        }
        self.refine = id.to_string();
        self.rmodel = String::new();
        self.rurl = String::new();
        // another provider is no longer the account in use: its key must not follow (context.jsx `set`)
        self.raw_settings.insert("racct".into(), json!(""));
        self.settings_touched = true;
        self.inputs_dirty = true;
        self.save_common(cx);
        self.rkey = key_for(&self.keys, "", &self.refine, &self.rurl);
        cx.notify();
    }

    fn aux_panel(&self, kind: AuxKind, cx: &mut Context<Self>) -> Option<Div> {
        let theme = cx.theme();
        let (line, accent, muted, danger) = (theme.border, theme.primary, theme.muted_foreground, theme.danger);
        let a = self.aux.as_ref().filter(|a| a.kind == kind)?;
        let body = if a.busy {
            div().text_sm().text_color(muted).child(tx(cx, "SENDING"))
        } else if let Some(err) = a.error.clone() {
            div().text_sm().text_color(danger).child(err)
        } else if a.live() {
            let state = if a.status == "queued" { tx(cx, "WAITING") } else { tx(cx, "RUNNING") };
            let mut summary = format!("{state}");
            if !a.step.is_empty() {
                summary.push_str(&format!(" — {}", a.step));
            }
            if a.percent > 0 {
                summary.push_str(&format!(" ({}%)", a.percent));
            }
            return Some(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .child(div().flex_1().text_sm().child(summary))
                    .child(Button::new("settings-aux-cancel").label(tx(cx, "CANCEL")).on_click(cx.listener(|page, _, _, cx| page.cancel_aux(cx)))),
            );
        } else if a.done {
            let msg = match kind {
                AuxKind::Lib => tx(cx, "DONE_NEXT_RUN_WILL_USE_LIBRARY"),
                AuxKind::Prefetch => tx(cx, "DOWNLOAD_COMPLETE"),
            };
            div().text_sm().text_color(accent).child(msg)
        } else {
            return None;
        };
        Some(div().p_2().rounded_md().border_1().border_color(line).child(body))
    }

    fn libraries_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let data = self.lib.clone();
        let showing = data.as_ref().map(|d| text(d, "mode").to_string()).unwrap_or_else(|| if self.lib_mode.is_empty() { "app".into() } else { self.lib_mode.clone() });
        let current = data.as_ref().map(|d| text(d, "current").to_string()).unwrap_or_default();
        let custom = data.as_ref().map(|d| d["custom"].as_bool().unwrap_or(false)).unwrap_or(false);

        let mode_chips: Vec<_> = [("app", tx(cx, "APP_DOWNLOADED_INTO_APP_FOLDER")), ("machine", tx(cx, "MACHINE_USE_WHAT_ALREADY_HERE_DOWNLOAD"))]
            .into_iter()
            .map(|(id, label)| {
                let on = showing == id;
                div()
                    .id(SharedString::from(format!("settings-libmode-{id}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(label)
                    .on_click(cx.listener(move |page, _, _, cx| page.choose_lib_mode(id, cx)))
            })
            .collect();

        let packages: Vec<Value> = data.as_ref().and_then(|d| d["packages"].as_array().cloned()).unwrap_or_default();
        let bad: Vec<Value> = packages.iter().filter(|p| p["status"].as_str().unwrap_or("ok") != "ok").cloned().collect();
        let summary = if data.is_none() {
            None
        } else if !bad.is_empty() {
            let n = bad.len().to_string();
            let t = packages.len().to_string();
            Some((true, format!("{} {}", tx_with(cx, "PACKAGES_TO_DOWNLOAD", &[&n, &t]), if current == "machine" { tx(cx, "USING_THE_SYSTEM_LIBRARY") } else { tx(cx, "USING_THE_APPS_LIBRARY") })))
        } else {
            let t = packages.len().to_string();
            Some((false, format!("{} {}", tx_with(cx, "ALL_PACKAGES", &[&t]), if current == "machine" { tx(cx, "USING_THE_SYSTEM_LIBRARY") } else { tx(cx, "USING_THE_APPS_LIBRARY") })))
        };

        let rows: Vec<_> = bad
            .iter()
            .map(|p| {
                let st = match p["status"].as_str().unwrap_or("ok") {
                    "missing" => tx(cx, "MISSING"),
                    "old" => tx(cx, "OLDER_THAN_THE_TESTED_VERSION"),
                    "conflict" => tx(cx, "INCOMPATIBLE"),
                    _ => tx(cx, "COMPLETE"),
                };
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .py_1()
                    .text_sm()
                    .child(div().w_40().child(text(p, "name")))
                    .child(div().w_24().child(num_text(&p["installed"])))
                    .child(div().w_24().child(num_text(&p["tested"])))
                    .child(div().text_color(danger).child(st))
            })
            .collect();

        let change = data.as_ref().is_some_and(|d| text(d, "mode") != text(d, "current"));
        let bad_n = bad.len().to_string();
        let apply_label = if change && !bad.is_empty() {
            tx_with(cx, "DOWNLOAD_PACKAGES_THEN_SWITCH", &[&bad_n])
        } else if change {
            tx(cx, "MOVE_TO")
        } else {
            tx_with(cx, "DOWNLOAD_PACKAGES", &[&bad_n])
        };

        Self::card_shell(tx(cx, "PYTHON_LIBRARIES"), cx)
            .child(div().flex().flex_wrap().gap_2().children(mode_chips))
            .when(self.lib.is_none() && self.lib_error.is_none(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "CHECKING"))))
            .children(self.lib_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(summary.map(|(warn, line)| div().text_sm().when(warn, |x| x.text_color(danger)).child(line)))
            .children(rows)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("settings-lib-check")
                            .label(tx(cx, "CHECK_AGAIN"))
                            .disabled(self.lib_loading)
                            .on_click(cx.listener(|page, _, _, cx| page.load_libraries(cx))),
                    )
                    .when(data.is_some() && !custom && (change || !bad.is_empty()), |d| {
                        d.child(
                            Button::new("settings-lib-apply")
                                .primary()
                                .label(apply_label)
                                .disabled(self.aux_busy())
                                .on_click(cx.listener(|page, _, _, cx| page.apply_libraries(cx))),
                        )
                    }),
            )
            .children(self.aux_panel(AuxKind::Lib, cx))
            .child(div().text_sm().text_color(muted).child(tx(cx, "CHOOSING_MACHINE_REQUIRES_PYTHON_3_10")))
    }

    fn update_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let up = self.up.clone();
        let state = up.as_ref().map(|u| text(u, "state")).unwrap_or_default();
        let auto = up.as_ref().map(|u| u["auto"].as_bool().unwrap_or(false)).unwrap_or(false);
        let has_token = up.as_ref().map(|u| u["hasToken"].as_bool().unwrap_or(false)).unwrap_or(false);
        let size = up.as_ref().map(|u| u["size"].as_u64().unwrap_or(0)).unwrap_or(0);

        let head = up.as_ref().map(|u| {
            let current = text(u, "current");
            let cur: SharedString = if current.is_empty() { tx(cx, "RUNNING_FROM_SOURCE") } else { current };
            let latest = text(u, "latest");
            match (!latest.is_empty()).then(|| {
                let date = fmt_date(text(u, "released").as_ref());
                tx_with(cx, "LATEST_RELEASED", &[latest.as_ref(), &date])
            }) {
                Some(t) => div().text_sm().child(format!("{cur} {t}")),
                None => div().text_sm().child(cur),
            }
        });

        let msg = up.as_ref().and_then(|u| {
            let code = u["messageCode"].as_str().filter(|s| !s.is_empty());
            let fallback = text(u, "message").to_string();
            if code.is_none() && fallback.is_empty() {
                return None;
            }
            Some(from_server(cx, code, u["messageArgs"].as_array().map(Vec::as_slice), &fallback).to_string())
        });

        let module_rows: Vec<_> = up
            .as_ref()
            .and_then(|u| u["modules"].as_array().cloned())
            .map(|a| {
                a.iter()
                    .map(|m| {
                        let id = text(m, "id").to_string();
                        let installed = m["installed"].as_bool().unwrap_or(false);
                        let update = m["update"].as_bool().unwrap_or(false);
                        let same = m["same"].as_bool().unwrap_or(false);
                        let optional = m["optional"].as_bool().unwrap_or(false);
                        let st: SharedString = if !installed {
                            if update { tx(cx, "NEW_PART_NEEDS_DOWNLOAD") } else { tx(cx, "NOT_INSTALLED_SKIPPED") }
                        } else if !update {
                            tx(cx, "ALREADY_UP_TO_DATE")
                        } else if same {
                            tx(cx, "RE_DOWNLOAD_GOES_PYTHON_LIBRARIES")
                        } else {
                            tx(cx, "UPDATE_AVAILABLE_2")
                        };
                        let add_id = id.clone();
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .py_1()
                            .text_sm()
                            .child(div().w_40().child(id))
                            .child(div().w_24().child(ceil_mb(m["size"].as_u64().unwrap_or(0))))
                            .child(div().flex_1().child(st))
                            .when(optional && !installed && !update && state != "downloading", |d| {
                                d.child(
                                    Button::new(SharedString::from(format!("settings-up-add-{add_id}")))
                                        .label(tx(cx, "ADD"))
                                        .on_click(cx.listener(move |page, _, _, cx| page.update_action(json!({ "do": "add", "id": add_id.clone() }), cx))),
                                )
                            })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let progress = match state.as_ref() {
            "downloading" => Some(tx_with(cx, "DOWNLOADING_AND_VERIFYING", &[&up.as_ref().map(|u| num_text(&u["percent"])).unwrap_or_default()])),
            "ready" => Some(tx(cx, "DOWNLOAD_COMPLETE_READY_TO_INSTALL")),
            _ if size > 0 => Some(tx_with(cx, "NEEDS_TO_BE_DOWNLOADED_2", &[&ceil_mb(size)])),
            _ => None,
        };
        let live = state == "checking" || state == "downloading";
        let token_extra: String = if has_token { format!(" {}", tx(cx, "SAVED_2")) } else { String::new() };

        Self::card_shell(tx(cx, "UPDATE"), cx)
            .children(head)
            .when(state == "current" && msg.is_none(), |d| d.child(div().text_sm().text_color(accent).child(tx(cx, "LATEST_VERSION"))))
            .children(msg.map(|m| div().text_sm().text_color(danger).child(m)))
            .children(self.up_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("settings-up-check")
                            .label(tx(cx, "CHECK_FOR_UPDATES"))
                            .disabled(live)
                            .on_click(cx.listener(|page, _, _, cx| page.update_action(json!({ "do": "check" }), cx))),
                    )
                    .when(up.as_ref().is_some_and(|u| matches!(text(u, "state").as_ref(), "available" | "error")) && size > 0, |d| {
                        d.child(
                            Button::new("settings-up-download")
                                .primary()
                                .label(tx(cx, "UPDATE"))
                                .on_click(cx.listener(|page, _, _, cx| page.update_action(json!({ "do": "download" }), cx))),
                        )
                    })
                    .when(state == "ready", |d| {
                        d.child(
                            Button::new("settings-up-apply")
                                .primary()
                                .label(tx(cx, "INSTALL_AND_RESTART"))
                                .on_click(cx.listener(|page, _, window, cx| page.install_update(window, cx))),
                        )
                    }),
            )
            .children(progress)
            .children(module_rows)
            .child(
                div()
                    .id("settings-up-auto")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(auto, |d| d.bg(picked).text_color(accent))
                    .child(Self::toggle_row(tx(cx, "PERIODICALLY_CHECK_UPDATES_NOTIFY_ONLY_NO").to_string(), auto))
                    .on_click(cx.listener(move |page, _, _, cx| page.save_update(json!({ "auto": !auto }), cx))),
            )
            .when(auto, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(muted).child(tx(cx, "CHECK_EVERY_DAYS_DECIMALS_ALLOWED_E")))
                        .child(div().w(px(90.)).child(Input::new(&self.up_days_in).small()))
                        .child(
                            Button::new("settings-up-days")
                                .label(tx(cx, "SAVE"))
                                .on_click(cx.listener(|page, _, _, cx| {
                                    if let Ok(n) = page.up_days.trim().parse::<f64>() {
                                        if n > 0.0 {
                                            page.save_update(json!({ "days": n }), cx);
                                        }
                                    }
                                })),
                        ),
                )
            })
            .child(div().text_sm().text_color(muted).child(format!("{}{token_extra}", tx(cx, "READ_ONLY_GITHUB_TOKEN_PRIVATE_REPO"))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(160.)).child(Input::new(&self.up_token_in).small().content_type(InputContentType::Password).w_full()))
                    .child(
                        Button::new("settings-up-token")
                            .label(tx(cx, "SAVE_TOKEN"))
                            .disabled(self.up_token_field.trim().is_empty())
                            .on_click(cx.listener(|page, _, _, cx| page.save_update_token(cx))),
                    ),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "ONLY_CHANGED_PARTS_DOWNLOADED_VERIFIED_SHA")))
    }

    fn portal_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);

        let Some(data) = self.portal.clone() else {
            return Self::card_shell(tx(cx, "REMOTE_USERS"), cx).child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_sm().text_color(muted).child(self.portal_error.clone().unwrap_or_default()))
                    .child(
                        Button::new("settings-portal-retry")
                            .label(tx(cx, "CHECK_AGAIN"))
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.portal_error = None;
                                page.load_portal(cx);
                            })),
                    ),
            );
        };

        let model_chips: Vec<_> = MODELS
            .iter()
            .map(|m| {
                let name = (*m).to_string();
                let on = name == self.p_model;
                div()
                    .id(SharedString::from(format!("settings-pmodel-{name}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(name)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.p_model = m.to_string();
                        page.portal_touched = true;
                        cx.notify();
                    }))
            })
            .collect();

        let guests: Vec<Value> = data["guests"].as_array().cloned().unwrap_or_default();
        let guest_rows: Vec<_> = guests
            .iter()
            .map(|g| {
                let id = text(g, "id").to_string();
                let name = text(g, "name");
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(div().flex_1().child(name.clone()))
                    .child(
                        Button::new(SharedString::from(format!("settings-guest-rev-{id}")))
                            .label(tx(cx, "REVOKE"))
                            .on_click(cx.listener(move |page, _, window, cx| page.revoke_guest(id.clone(), name.to_string(), window, cx))),
                    )
            })
            .collect();

        let running = text(&data, "state").to_string();
        let perr = text(&data, "error").to_string();
        let cmd = format!("cloudflared tunnel --url http://127.0.0.1:{}", num_text(&data["settings"]["port"]));
        let code = self.new_code.clone();
        let enabled = self.p_enabled;
        let saving = self.portal_saving;

        Self::card_shell(tx(cx, "REMOTE_USERS"), cx)
            .child(div().text_sm().text_color(muted).child(tx(cx, "SEPARATE_PAGE_OTHER_PEOPLE_THEY_ONLY")))
            .child(
                div()
                    .id("settings-portal-on")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(enabled, |d| d.bg(picked).text_color(accent))
                    .child(Self::toggle_row(tx(cx, "LET_INVITED_PEOPLE_IN").to_string(), enabled))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.p_enabled = !page.p_enabled;
                        page.portal_touched = true;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div().flex().items_center().gap_2().child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "PORT"))).child(div().w(px(120.)).child(Input::new(&self.port_in).small())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "HTTPS_CERTIFICATE_PFX_OPTIONAL")))
                            .child(div().flex_1().min_w(px(140.)).child(Input::new(&self.cert_in).small().w_full())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "CERTIFICATE_PASSWORD")))
                            .child(div().w(px(180.)).child(Input::new(&self.cert_pw_in).small().content_type(InputContentType::Password).w_full())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "SIZE_PER_UPLOAD_MB")))
                            .child(div().w(px(120.)).child(Input::new(&self.mb_in).small())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "JOBS_PER_PERSON_PER_DAY")))
                            .child(div().w(px(120.)).child(Input::new(&self.day_in).small())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "KEEP_RESULTS_HOURS")))
                            .child(div().w(px(120.)).child(Input::new(&self.keep_in).small())),
                    )
                    .child(div().flex().items_center().gap_2().child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "SPEECH_MODEL"))).child(div().flex().flex_wrap().gap_2().children(model_chips))),
            )
            .child(
                div().flex().gap_2().child(
                    Button::new("settings-portal-save")
                        .primary()
                        .label(tx(cx, if saving { "SENDING" } else { "SAVE" }))
                        .disabled(saving)
                        .on_click(cx.listener(|page, _, _, cx| page.save_portal(cx))),
                ),
            )
            .when(!running.is_empty(), |d| d.child(div().text_sm().text_color(accent).child(tx_with(cx, "RUNNING_AT", &[running.as_str()]))))
            .when(!perr.is_empty(), |d| d.child(div().text_sm().text_color(danger).child(tx_with(cx, "COULD_NOT_OPEN", &[perr.as_str()]))))
            .child(div().text_sm().text_color(muted).child(tx_with(cx, "WITHOUT_CERTIFICATE_PAGE_ONLY_OPEN_COMPUTER", &[cmd.as_str()])))
            .child(div().text_sm().text_color(muted).child(tx(cx, "INVITE_CODES_ONE_PER_PERSON")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(120.)).child(Input::new(&self.guest_in).small().w_full()))
                    .child(
                        Button::new("settings-portal-invite")
                            .label(tx(cx, "CREATE_CODE"))
                            .on_click(cx.listener(|page, _, _, cx| page.invite_guest(cx))),
                    ),
            )
            .children(code.map(|c| div().text_sm().text_color(accent).child(tx_with(cx, "NEW_CODE_SHOWN_ONLY_ONCE", &[c.as_str()]))))
            .children(guest_rows)
            .children(self.portal_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
    }
}

impl SettingsPage {
    fn section_present(inspect: Option<&Value>, key: &str) -> bool {
        inspect.and_then(|v| v["sections"].as_array()).map(|a| a.iter().any(|s| s.as_str() == Some(key))).unwrap_or(false)
    }

    fn backup_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);

        let out_parts: Vec<_> = PARTS
            .iter()
            .map(|(k, code)| {
                let on = self.bk_out.contains(*k);
                let label = if code.is_empty() { (*k).to_string() } else { tx(cx, code).to_string() };
                let text = Self::toggle_row(label, on);
                let key = (*k).to_string();
                div()
                    .id(SharedString::from(format!("settings-bk-out-{key}")))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(text)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if !page.bk_out.remove(&key) {
                            page.bk_out.insert(key.clone());
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let out_need_pass = self.bk_out.contains("secrets");

        let groups: Vec<_> = FILE_GROUPS
            .iter()
            .filter_map(|(group, code)| {
                let mine: Vec<Value> = self.bk_files.iter().filter(|i| i["group"].as_str() == Some(*group)).cloned().collect();
                if mine.is_empty() {
                    return None;
                }
                let ids: Vec<String> = mine.iter().filter_map(|i| i["id"].as_str().map(str::to_string)).collect();
                let chosen: usize = ids.iter().filter(|id| self.bk_out_files.contains(*id)).count();
                let bytes: f64 = mine.iter().map(|i| i["size"].as_f64().unwrap_or(0.0)).sum();
                let word = if code.is_empty() { (*group).to_string() } else { tx(cx, code).to_string() };
                let head = tx_with(cx, "ITEMS", &[&word, &chosen.to_string(), &ids.len().to_string(), &mb(bytes)]);
                let all_on = chosen == ids.len();
                let rows: Vec<_> = mine
                    .iter()
                    .filter_map(|i| {
                        let id = i["id"].as_str()?.to_string();
                        let name = from_server(cx, i["nameCode"].as_str(), None, &text(i, "name")).to_string();
                        let size = mb(i["size"].as_f64().unwrap_or(0.0));
                        let on = self.bk_out_files.contains(&id);
                        let label = Self::toggle_row(format!("{name} ({size})"), on);
                        Some(
                            div()
                                .id(SharedString::from(format!("settings-bk-file-{id}")))
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(line)
                                .cursor_pointer()
                                .when(on, |d| d.bg(picked).text_color(accent))
                                .child(label)
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    if !page.bk_out_files.remove(&id) {
                                        page.bk_out_files.insert(id.clone());
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .collect();
                let ids_toggle = ids.clone();
                let gid = (*group).to_string();
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(div().text_sm().text_color(muted).child(head))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("settings-bk-all-{gid}")))
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(line)
                                        .cursor_pointer()
                                        .when(all_on, |d| d.bg(picked).text_color(accent))
                                        .child(Self::toggle_row(tx(cx, "ALL").to_string(), all_on))
                                        .on_click(cx.listener(move |page, _, _, cx| {
                                            let list = ids_toggle.clone();
                                            if page.bk_out_files.len() > 0 && list.iter().all(|id| page.bk_out_files.contains(id)) {
                                                for id in list {
                                                    page.bk_out_files.remove(&id);
                                                }
                                            } else {
                                                for id in list {
                                                    page.bk_out_files.insert(id);
                                                }
                                            }
                                            cx.notify();
                                        })),
                                )
                                .children(rows),
                        ),
                )
            })
            .collect();

        let inspect = self.bk_inspect.clone();
        let in_parts: Vec<_> = PARTS
            .iter()
            .filter(|(k, _)| Self::section_present(inspect.as_ref(), k))
            .map(|(k, code)| {
                let on = self.bk_in.contains(*k);
                let label = if code.is_empty() { (*k).to_string() } else { tx(cx, code).to_string() };
                let text = Self::toggle_row(label, on);
                let key = (*k).to_string();
                div()
                    .id(SharedString::from(format!("settings-bk-in-{key}")))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(text)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if !page.bk_in.remove(&key) {
                            page.bk_in.insert(key.clone());
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let in_rows: Vec<_> = inspect
            .as_ref()
            .and_then(|v| v["items"].as_array().cloned())
            .map(|a| {
                a.iter()
                    .filter_map(|i| {
                        let id = i["id"].as_str()?.to_string();
                        let name = from_server(cx, i["nameCode"].as_str(), None, &text(i, "name")).to_string();
                        let size = mb(i["size"].as_f64().unwrap_or(0.0));
                        let on = self.bk_in_files.contains(&id);
                        // an item holding program-like files says so before it is ticked (BackupCard.jsx:22)
                        let programs = match i["programs"].as_u64().unwrap_or(0) {
                            0 => String::new(),
                            n => format!(" {}", tx_with(cx, "PROGRAM_LIKE_FILES", &[&n.to_string()])),
                        };
                        Some(
                            div()
                                .id(SharedString::from(format!("settings-bk-infile-{id}")))
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(line)
                                .cursor_pointer()
                                .when(on, |d| d.bg(picked).text_color(accent))
                                .child(Self::toggle_row(format!("{name} ({size}){programs}"), on))
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    if !page.bk_in_files.remove(&id) {
                                        page.bk_in_files.insert(id.clone());
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let in_agents = Self::section_present(inspect.as_ref(), "agents");
        let in_secrets = Self::section_present(inspect.as_ref(), "secrets");
        let rights = self.bk_rights;
        let busy = self.bk_busy.clone();
        let msg_lines: Vec<Div> = self
            .bk_msg
            .clone()
            .map(|(ok, m)| {
                m.lines()
                    .map(move |l| {
                        div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(l.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let can_export = (!self.bk_out.is_empty() || !self.bk_out_files.is_empty()) && busy.is_none();
        let can_import = (!self.bk_in.is_empty() || !self.bk_in_files.is_empty()) && busy.is_none();
        let path_empty = self.bk_path.trim().is_empty();

        Self::card_shell(tx(cx, "BACKUP_AND_MIGRATION"), cx)
            .child(div().text_sm().text_color(muted).child(tx(cx, "CHOOSE_ITEMS_TO_EXPORT")))
            .child(div().flex().flex_wrap().gap_2().children(out_parts))
            .when(out_need_pass, |d| d.child(div().w(px(260.)).child(Input::new(&self.bk_pass_in).small().content_type(InputContentType::Password).w_full())))
            .children(groups)
            .child(
                Button::new("settings-bk-export")
                    .label(tx(cx, "EXPORT_FILE"))
                    .disabled(!can_export)
                    .on_click(cx.listener(|page, _, _, cx| page.export_backup(cx))),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "IMPORT_FROM_ZIP_JSON_FILE")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(160.)).child(Input::new(&self.bk_path_in).small().w_full()))
                    .child(
                        Button::new("settings-bk-pick")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_backup_file(cx))),
                    )
                    .child(
                        Button::new("settings-bk-open")
                            .label(tx(cx, "READ_FILE"))
                            .disabled(busy.is_some() || path_empty)
                            .on_click(cx.listener(|page, _, _, cx| page.inspect_backup(cx))),
                    ),
            )
            .when(inspect.is_some(), |d| {
                d.child(div().flex().flex_wrap().gap_2().children(in_parts)).child(div().flex().flex_wrap().gap_2().children(in_rows)).when(in_agents, |x| {
                    x.child(
                        div()
                            .id("settings-bk-rights")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(line)
                            .cursor_pointer()
                            .when(rights, |d| d.bg(picked).text_color(accent))
                            .child(Self::toggle_row(tx(cx, "ALSO_RESTORE_AGENT_PERMISSIONS_LIMITS_ONLY").to_string(), rights))
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.bk_rights = !page.bk_rights;
                                cx.notify();
                            })),
                    )
                }).when(in_secrets, |d| d.child(div().w(px(260.)).child(Input::new(&self.bk_in_pass_in).small().content_type(InputContentType::Password).w_full()))).child(
                    Button::new("settings-bk-import")
                        .primary()
                        .label(tx(cx, "IMPORT"))
                        .disabled(!can_import)
                        .on_click(cx.listener(|page, _, window, cx| page.import_backup(window, cx))),
                )
            })
            .children(busy.map(|b| div().text_sm().text_color(muted).child(b)))
            .children(msg_lines)
            .child(div().text_sm().text_color(muted).child(tx(cx, "EXPORT_GOES_OUTPUT_FOLDER_DATA_ONLY")))
    }

    fn translated_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground);
        let on = self.accents;
        Self::card_shell(tx(cx, "TRANSLATED_TEXT"), cx)
            .child(
                div()
                    .id("settings-accents")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(Self::toggle_row(tx(cx, "WITH_DIACRITICS").to_string(), on))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.accents = !page.accents;
                        page.settings_touched = true;
                        page.save_common(cx);
                        cx.notify();
                    })),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "UNTICK_WRITE_SUBTITLES_VIDEO_TEXT_IMAGE")))
    }

    fn keys_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (picked, accent, muted, danger) = (theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let active = self.refine.clone();
        let chips: Vec<_> = std::iter::once(("", tx(cx, "DO_NOT_USE")))
            .chain(PROVIDERS.iter().map(|(id, label)| (*id, tx(cx, label))))
            .map(|(id, label)| {
                let on = active == id;
                let mine = id.to_string();
                div()
                    .id(SharedString::from(format!("settings-refine-{}", if id.is_empty() { "none" } else { id })))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(label)
                    .on_click(cx.listener(move |page, _, _, cx| page.set_refine(&mine, cx)))
            })
            .collect();
        let detail = (!self.refine.is_empty()).then(|| {
            let row = |label: SharedString, input: &Entity<InputState>| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(220.)).text_sm().text_color(muted).child(label))
                    .child(div().flex_1().min_w(px(140.)).child(Input::new(input).small().w_full()))
            };
            let row_pw = |label: SharedString, input: &Entity<InputState>| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(220.)).text_sm().text_color(muted).child(label))
                    .child(div().flex_1().min_w(px(140.)).child(Input::new(input).small().content_type(InputContentType::Password).w_full()))
            };
            // an account in use is edited on its own box below (TranslationPage.jsx)
            let loose = racct_of(&self.raw_settings).is_empty();
            div()
                .flex()
                .flex_col()
                .gap_2()
                .when(loose, |d| d.child(row(tx(cx, "MODEL_EMPTY_DEFAULT"), &self.rmodel_in)).child(row(tx(cx, "BASE_URL_OPTIONAL"), &self.rurl_in)))
                .child(row_pw(tx(cx, "API key"), &self.rkey_in))
                .child(
                div().text_sm().text_color(muted).child(tx(cx, "STORED_ENCRYPTED_ON_THIS_MACHINE")),
            )
        });
        let word_text = tx(cx, "TEXT").to_string();
        Self::card_shell(tx(cx, "IMPROVE_WORDING_WITH_EXTERNAL_AI"), cx)
            .child(div().text_sm().text_color(muted).child(tx(cx, "PROVIDER")))
            .child(div().flex().flex_wrap().gap_2().children(chips))
            .children(detail)
            .child(self.accounts_box(cx))
            .children(self.settings_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(div().text_sm().text_color(muted).child(tx_with(cx, "AFTER_RAW_TRANSLATION_ONLY_NO_IMAGES", &[word_text.as_str()])))
    }

    /// Named AI accounts (TranslationPage.jsx Accounts + AccountSwitch): the one in use, then one box per account.
    fn accounts_box(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let racct = racct_of(&self.raw_settings).to_string();
        let chip = |key: String, label: SharedString, on: bool| {
            div()
                .id(SharedString::from(key))
                .px_3()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(line)
                .cursor_pointer()
                .when(on, |d| d.bg(picked).text_color(accent))
                .child(label)
        };
        let switch: Vec<_> = std::iter::once((String::new(), tx(cx, "DO_NOT_USE")))
            .chain(self.accounts.iter().map(|a| (a["id"].as_str().unwrap_or_default().to_string(), account_name(a, cx))))
            .map(|(id, label)| {
                let on = id == racct;
                chip(format!("settings-acct-pick-{}", if id.is_empty() { "none" } else { id.as_str() }), label, on)
                    .on_click(cx.listener(move |page, _, _, cx| page.use_account((!id.is_empty()).then_some(id.as_str()), cx)))
            })
            .collect();
        let row = |label: SharedString, value: AnyElement| {
            div().flex().items_center().gap_2().child(div().w(px(220.)).text_sm().text_color(muted).child(label)).child(div().flex_1().min_w(px(140.)).child(value))
        };
        let boxes: Vec<Div> = self
            .accounts
            .iter()
            .map(|a| {
                let id = a["id"].as_str().unwrap_or_default().to_string();
                let field = |k: &str| a[k].as_str().unwrap_or_default().to_string();
                let on = id == racct;
                let open = self.acct_open.as_deref() == Some(id.as_str());
                let name = account_name(a, cx);
                let has_key = self.keys.get(&format!("acct:{id}")).and_then(Value::as_str).is_some_and(|k| !k.is_empty());
                let head_id = id.clone();
                let head = div()
                    .id(SharedString::from(format!("settings-acct-open-{id}")))
                    .cursor_pointer()
                    .text_color(accent)
                    .child(if on { format!("{name} · {}", tx(cx, "IN_USE")) } else { name.to_string() })
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.acct_open = if page.acct_open.as_deref() == Some(head_id.as_str()) { None } else { Some(head_id.clone()) };
                        page.acct_dirty = true;
                        cx.notify();
                    }));
                let provider = field("refine");
                let body = if open {
                    let providers: Vec<_> = PROVIDERS
                        .iter()
                        .map(|(pid, label)| {
                            chip(format!("settings-acct-refine-{id}-{pid}"), tx(cx, label), provider == *pid).on_click(cx.listener(move |page, _, _, cx| {
                                page.edit_open(&[("refine", pid.to_string()), ("rurl", String::new()), ("rmodel", String::new())], cx);
                                page.acct_dirty = true;
                            }))
                        })
                        .collect();
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(row(tx(cx, "NAME"), Input::new(&self.acct_name_in).small().w_full().into_any_element()))
                        .child(row(tx(cx, "PROVIDER"), div().flex().flex_wrap().gap_1().children(providers).into_any_element()))
                        .child(row(tx(cx, "MODEL_EMPTY_DEFAULT"), Input::new(&self.acct_model_in).small().w_full().into_any_element()))
                        .child(row(tx(cx, "BASE_URL_OPTIONAL"), Input::new(&self.acct_url_in).small().w_full().into_any_element()))
                        .child(row(tx(cx, "API key"), Input::new(&self.acct_key_in).small().content_type(InputContentType::Password).w_full().into_any_element()))
                } else {
                    let shown = |v: String| div().text_sm().child(v).into_any_element();
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(row(tx(cx, "PROVIDER"), div().text_sm().child(provider_label(&provider, cx)).into_any_element()))
                        .child(row(tx(cx, "MODEL_EMPTY_DEFAULT"), shown(field("rmodel"))))
                        .child(row(tx(cx, "BASE_URL_OPTIONAL"), shown(field("rurl"))))
                        .child(row(tx(cx, "API key"), shown(if has_key { KEY_MASK.to_string() } else { String::new() })))
                };
                let tried = self.acct_tried.get(&id);
                let busy = matches!(tried, Some(None));
                let said_line = tried.map(|r| match r {
                    None => div().text_sm().text_color(muted).child(tx(cx, "ACC_TESTING")),
                    Some(r) => {
                        let (code, arg) = tested_code(r);
                        div().text_sm().text_color(if code == "ACC_RESULT_OK" { accent } else { danger }).child(tx_with(cx, code, &[arg.as_str()]))
                    }
                });
                let (use_id, test_id, del_id, del_name) = (id.clone(), id.clone(), id.clone(), name.to_string());
                let buttons = div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new(SharedString::from(format!("settings-acct-use-{id}")))
                            .small()
                            .label(if on { tx(cx, "IN_USE") } else { tx(cx, "ACC_USE") })
                            .disabled(on)
                            .on_click(cx.listener(move |page, _, _, cx| page.use_account(Some(use_id.as_str()), cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("settings-acct-test-{id}")))
                            .small()
                            .label(tx(cx, "ACC_TEST"))
                            .disabled(busy)
                            .on_click(cx.listener(move |page, _, _, cx| page.test_account(test_id.clone(), cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("settings-acct-del-{id}")))
                            .small()
                            .label(tx(cx, "DELETE"))
                            .on_click(cx.listener(move |page, _, window, cx| page.delete_account(del_id.clone(), del_name.clone(), window, cx))),
                    );
                div().flex().flex_col().gap_2().p_3().rounded_md().border_1().border_color(line).child(head).child(body).child(buttons).children(said_line)
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().text_color(muted).child(tx(cx, "ACC_SWITCH")))
            .child(div().flex().flex_wrap().gap_2().children(switch))
            .children(boxes)
            .child(Button::new("settings-acct-add").small().label(tx(cx, "ACC_ADD")).on_click(cx.listener(|page, _, _, cx| page.add_account(cx))))
            .child(div().text_sm().text_color(muted).child(tx(cx, "ACC_HINT")))
    }

    fn glossary_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        Self::card_shell(tx(cx, "GLOSSARY"), cx)
            .child(div().h(px(110.)).w_full().child(Textarea::new(&self.gloss_in).h(px(110.))))
            .child(div().text_sm().text_color(muted).child(tx(cx, "REPLACE_EXACT_PHRASES_CASE_INSENSITIVE_VIDEO")))
    }

    /// Một hàng chọn ngôn ngữ cho trang prefetch (which: 0 = gốc, 1 = đích), gồm cả "tự nhận".
    fn pf_lang_chips(&self, cx: &mut Context<Self>, which: u8) -> Vec<AnyElement> {
        let theme = cx.theme();
        let (line, picked, accent) = (theme.border, theme.secondary, theme.primary);
        let current = if which == 0 { self.pf_src.clone() } else { self.pf_tgt.clone() };
        let list: Vec<(&'static str, SharedString)> = std::iter::once(("", lang_label("", cx)))
            .chain(LANGS.iter().map(|(code, name)| (*code, name.show(cx))))
            .collect();
        list.into_iter()
            .map(move |(cc, label)| {
                let on = current == cc;
                div()
                    .id(SharedString::from(format!("settings-pf{which}-{cc}")))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(label)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if which == 0 {
                            page.pf_src = cc.to_string();
                        } else {
                            page.pf_tgt = cc.to_string();
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect()
    }

    fn prefetch_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground);
        let src = self.pf_lang_chips(cx, 0);
        let tgt = self.pf_lang_chips(cx, 1);
        let model = self.pf_model.clone();
        let models: Vec<_> = MODELS
            .iter()
            .map(|m| {
                let on = *m == model;
                let name = (*m).to_string();
                div()
                    .id(SharedString::from(format!("settings-pfmodel-{name}")))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(name)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.pf_model = m.to_string();
                        cx.notify();
                    }))
            })
            .collect();
        let body = json!({ "src": self.pf_src, "tgt": self.pf_tgt, "model": self.pf_model });

        Self::card_shell(tx(cx, "PRE_DOWNLOAD_MODELS_OFFLINE_USE"), cx)
            .child(div().flex().flex_wrap().gap_1().children(src))
            .child(div().flex().flex_wrap().gap_1().children(tgt))
            .child(div().flex().flex_wrap().gap_1().children(models))
            .child(
                Button::new("settings-prefetch")
                    .primary()
                    .label(tx(cx, "SAVE_TO_THIS_COMPUTER"))
                    .disabled(self.aux_busy())
                    .on_click(cx.listener(move |page, _, _, cx| page.start_aux(AuxKind::Prefetch, Method::Post(body.clone()), "/api/prefetch".into(), cx))),
            )
            .children(self.aux_panel(AuxKind::Prefetch, cx))
            .child(div().text_sm().text_color(muted).child(tx(cx, "DOWNLOAD_ONCE_WHILE_ONLINE_AFTER_LANGUAGE")))
    }

    fn export_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let root: SharedString = if self.export_root.is_empty() { "…".into() } else { self.export_root.clone().into() };
        let preview = name_preview(&self.name);
        Self::card_shell(tx(cx, "FILE_EXPORT_PATTERN"), cx)
            .child(div().text_sm().text_color(muted).child(tx(cx, "SUBFOLDER_CUSTOM_PATH_JOBS_RUN_FROM")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(140.)).child(Input::new(&self.exp_in).small().w_full()))
                    .child(
                        Button::new("settings-pick-exp")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_folder(FolderField::Sub, cx))),
                    ),
            )
            .child(div().text_sm().text_color(muted).child(tx_with(cx, "NAME_SUBFOLDER_CREATED", &[root.as_ref()])))
            .child(div().text_sm().text_color(muted).child(tx(cx, "OUTPUT_FILE_NAMING_PATTERN_DEFAULT_EVERY")))
            .child(div().w(px(320.)).child(Input::new(&self.name_in).small().w_full()))
            .child(div().text_sm().text_color(muted).child(tx_with(
                cx,
                "USE_ORIGINAL_FILE_NAME_TARGET_LANGUAGE",
                &["{name}", "{lang}", "{type}", "{date}", "{time}", "{job}", &preview],
            )))
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
            self.load_missing(cx);
        }
        self.seen = Some(Instant::now());
        self.sync_inputs(window, cx);
        self.ask_programs(window, cx);

        // only the cards of the page shown are built: a card that reads the server does so when it is seen
        let mut cards: Vec<gpui::AnyElement> = Vec::new();
        for card in PARTS_OF_SYSTEM[self.part.min(3)] {
            cards.push(match card {
                Card::Language => self.language_card(cx).into_any_element(),
                Card::Theme => self.theme_card(cx).into_any_element(),
                Card::Translated => self.translated_card(cx).into_any_element(),
                Card::Keys => self.keys_card(cx).into_any_element(),
                Card::Glossary => self.glossary_card(cx).into_any_element(),
                Card::Prefetch => self.prefetch_card(cx).into_any_element(),
                Card::Export => self.export_card(cx).into_any_element(),
                Card::Features => self.features_card(cx).into_any_element(),
                Card::Folders => self.folders_card(cx).into_any_element(),
                Card::Libraries => self.libraries_card(cx).into_any_element(),
                Card::Modules => self.modules_card(cx).into_any_element(),
                Card::Limits => self.limits_card(cx).into_any_element(),
                Card::Update => self.update_card(cx).into_any_element(),
                Card::Portal => self.portal_card(cx).into_any_element(),
                Card::Backup => self.backup_card(cx).into_any_element(),
            });
        }
        div().flex().flex_col().gap_4().children(cards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_go_over_a_fresh_copy() {
        let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<HashSet<String>>();
        // local: a edited here, b deleted in the browser (not made here), n made here; fresh: web added, gone deleted here
        let local = vec![json!({"id": "a", "name": "mine"}), json!({"id": "b"}), json!({"id": "n"}), json!({"id": "c", "name": "stale"})];
        let fresh = vec![json!({"id": "a", "name": "old"}), json!({"id": "web"}), json!({"id": "gone"}), json!({"id": "c", "name": "web edit"})];
        let merged = merge_accounts(&local, &fresh, &set(&["n"]), &set(&["a"]), &set(&["gone"]));
        assert_eq!(merged.iter().map(|a| a["id"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "web", "c", "n"], "b stays deleted");
        assert_eq!(merged[0]["name"], "mine", "this page's edit wins");
        assert_eq!(merged[2]["name"], "web edit", "an account not edited here keeps the saved copy");

        let seen: Map<String, Value> = serde_json::from_str(r#"{"racct":"a","refine":"openai","rmodel":"m","imp":"old"}"#).unwrap();
        let mut mine = seen.clone();
        mine.insert("rmodel".into(), json!("m2")); // the only edit here
        let got = settings_write(Some(r#"{"racct":"x","refine":"groq","rmodel":"m","imp":"new","rkey":"k"}"#), &seen, &mine);
        assert_eq!(Value::Object(got), json!({"racct": "x", "refine": "groq", "rmodel": "m2", "imp": "new"}), "only rmodel is written");
        mine.insert("racct".into(), json!("b"));
        assert_eq!(settings_write(Some(r#"{"racct":"x"}"#), &seen, &mine)["racct"], "b", "an account picked here is written");
        assert_eq!(settings_write(Some("not json"), &seen, &seen), seen);

        let wants = |list: &[(&str, bool)]| list.iter().map(|(k, v)| (k.to_string(), *v)).collect::<std::collections::HashMap<_, _>>();
        assert_eq!(fresh_hidden(Some(r#"["web","x"]"#), &wants(&[("x", false)])), ["web"]);
        assert_eq!(fresh_hidden(Some(r#"["web"]"#), &wants(&[("x", true), ("y", true)])), ["web", "x", "y"], "an earlier toggle is not lost");
        assert_eq!(fresh_hidden(None, &wants(&[("x", true)])), ["x"]);
    }

    #[test]
    fn program_files_need_one_explicit_yes() {
        assert!(needs_program_consent(Some("BACKUP_HAS_PROGRAM_FILES"), &json!({"programs": false})));
        assert!(!needs_program_consent(Some("BACKUP_HAS_PROGRAM_FILES"), &json!({"programs": true})), "asked once only");
        assert!(!needs_program_consent(Some("OTHER"), &json!({"programs": false})));
        assert!(!needs_program_consent(None, &json!({})));
    }
    use crate::need::with_required;

    #[test]
    fn the_four_system_pages_share_every_card_once() {
        let all: Vec<Card> = PARTS_OF_SYSTEM.iter().flat_map(|p| p.iter().copied()).collect();
        assert_eq!(all.len(), 15, "the cards of the one settings page");
        for c in &all {
            assert_eq!(all.iter().filter(|x| *x == c).count(), 1, "{c:?}");
        }
        assert_eq!(PARTS_OF_SYSTEM[2], &[Card::Features]);
    }

    #[test]
    fn parses_and_builds_language_prefs() {
        assert_eq!(parse_pref_language(&json!({ "values": { "vt-lang": "en" } })), Some("en"));
        assert_eq!(parse_pref_language(&json!({ "values": { "vt-lang": "xx" } })), None);
        assert_eq!(parse_config_language(&json!({ "language": "zh" })), None); // 'zh' is hidden in 2.0.1: a saved Chinese choice falls back
        assert_eq!(language_pref_body("vi"), json!({ "values": { "vt-lang": "vi" } }));
    }

    #[test]
    fn parses_and_builds_folder_config() {
        let raw = json!({
            "exportRoot": r"D:\Exports",
            "importRoot": r"C:\Videos",
            "dataDir": r"C:\Data",
            "autoExport": true
        });
        assert_eq!(
            parse_config(&raw),
            FolderConfig {
                export_root: r"D:\Exports".into(),
                import_root: r"C:\Videos".into(),
                data_dir: r"C:\Data".into(),
                auto_export: true,
            }
        );
        assert_eq!(
            folders_body(r"D:\Exports", r"C:\Videos", true),
            json!({ "exportRoot": r"D:\Exports", "importRoot": r"C:\Videos", "autoExport": true })
        );
        assert_eq!(
            folders_body("", "", false),
            json!({ "exportRoot": "", "importRoot": "", "autoExport": false })
        );
    }

    #[test]
    fn parses_clamps_and_serializes_limits() {
        let raw = json!({
            "limits": { "threads": 99, "maxJobs": 12, "lowPriority": true, "gpu": false },
            "cores": 8,
            "nvidia": true,
            "amd": false
        });
        let parsed = parse_limits(&raw).unwrap();
        assert_eq!(parsed.cores, 8);
        assert!(parsed.nvidia);
        assert!(!parsed.amd);
        assert_eq!(
            parsed.limits,
            ResourceLimits { threads: 8, max_jobs: 8, low_priority: true, gpu: false }
        );
        assert_eq!(
            limits_body(parsed.limits),
            json!({ "threads": 8, "maxJobs": 8, "lowPriority": true, "gpu": false })
        );
        assert_eq!(parse_limits(&json!({})), None);
    }

    #[test]
    fn parses_modules_and_builds_install_body() {
        let raw = json!([
            {
                "id": "xtts",
                "name": "XTTS-v2",
                "about": "Voice cloning",
                "installed": false,
                "license": "Coqui CPML",
                "removable": false
            },
            {
                "id": "lama",
                "name": "LaMa",
                "about": "Inpainting",
                "installed": true,
                "license": "",
                "removable": true
            }
        ]);
        let list = parse_modules(&raw).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "xtts");
        assert_eq!(list[0].license, "Coqui CPML");
        assert!(!list[0].installed);
        assert!(list[1].installed && list[1].removable);
        assert_eq!(install_module_body("xtts", true), json!({ "id": "xtts", "agree": true }));
        assert_eq!((list[0].disk, list[0].freed), (0, 0), "old servers send none of the new fields");
        assert!(list[0].requires.is_empty() && list[0].leftovers.is_empty());
    }

    fn part(id: &str, installed: bool, removable: bool, requires: &[&str], license: &str) -> ModuleItem {
        ModuleItem {
            id: id.into(),
            name: id.into(),
            about: String::new(),
            name_code: None,
            about_code: None,
            installed,
            license: license.into(),
            removable,
            disk: 0,
            requires: requires.iter().map(|r| r.to_string()).collect(),
            leftovers: Vec::new(),
            freed: 0,
        }
    }

    #[test]
    fn parses_disk_requires_leftovers_and_freed() {
        let raw = json!([{
            "id": "a", "name": "A", "installed": true, "removable": true,
            "disk": 1234.6, "requires": ["b"], "usedBy": ["x"], "freed": 40,
            "leftovers": ["C:\\data\\a.bin", "C:\\data\\b.bin"]
        }]);
        let a = &parse_modules(&raw).unwrap()[0];
        assert_eq!(a.disk, 1235);
        assert_eq!(a.requires, ["b"]);
        assert_eq!(a.freed, 40);
        assert_eq!(a.leftovers, ["C:\\data\\a.bin", "C:\\data\\b.bin"]);
    }

    #[test]
    fn chosen_parts_an_update_dropped_are_found() {
        let list = [part("xtts", false, false, &[], "Lic"), part("ocr", true, true, &[], ""), part("lama", false, false, &[], "")];
        let chosen = ["xtts".to_string(), "ocr".to_string(), "gone-from-list".to_string()];
        assert_eq!(gone_parts(Some(&chosen), &list), ["xtts"], "installed and unlisted parts are not asked again");
        assert!(gone_parts(None, &list).is_empty(), "never asked: nothing to restore");
        assert!(gone_parts(Some(&[]), &list).is_empty(), "answered basic only");
    }

    #[test]
    fn install_takes_the_missing_required_parts_first() {
        let list = [part("c", false, false, &["b"], "Lic C"), part("b", false, false, &["a"], ""), part("a", true, true, &[], ""), part("z", false, false, &[], "")];
        let ids = |id: &str| with_required(id, &list).iter().map(|m| m.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("c"), ["b", "c"], "a is installed: not downloaded again");
        assert_eq!(ids("z"), ["z"]);
        assert!(with_required("c", &list).iter().any(|m| !m.license.is_empty()), "its licence counts");
        assert!(with_required("nope", &list).is_empty());
        let cyc = [part("p", false, false, &["q"], ""), part("q", false, false, &["p"], "")];
        assert_eq!(with_required("p", &cyc).len(), 2, "a loop does not hang");
    }

    #[test]
    fn leftovers_box_is_hidden_when_empty_and_lists_each_path_once() {
        let mut list = vec![part("a", true, true, &[], ""), part("b", false, false, &[], "")];
        assert!(leftover_paths(&list).is_empty(), "empty: no box");
        list[0].leftovers = vec!["C:\\x\\1".into(), "C:\\x\\2".into()];
        list[1].leftovers = vec!["C:\\x\\2".into()];
        assert_eq!(leftover_paths(&list), ["C:\\x\\1", "C:\\x\\2"]);
    }

    #[test]
    fn follow_up_question_after_removal() {
        // removed "video" which needed "ffx" and "gpu"
        let req = vec!["ffx".to_string(), "gpu".to_string()];
        let list = [
            part("ffx", true, true, &[], ""),
            part("gpu", true, true, &[], ""),
            part("other", true, true, &["gpu"], ""),
        ];
        assert_eq!(unused_after(&req, &list), Some("ffx".into()), "gpu still has a user");
        let list = [part("ffx", true, false, &[], ""), part("gpu", false, true, &[], "")];
        assert_eq!(unused_after(&req, &list), None, "not removable, or not installed: no question");
        let list = [part("ffx", true, true, &[], ""), part("other", false, false, &["ffx"], "")];
        assert_eq!(unused_after(&req, &list), Some("ffx".into()), "a part that is not installed does not need it");
        assert_eq!(unused_after(&[], &list), None);
    }

    #[test]
    fn freed_line_rule() {
        assert_eq!(freed_shown(Some(40), false), Some(40));
        assert_eq!(freed_shown(Some(0), false), None, "a download that freed nothing says nothing");
        assert_eq!(freed_shown(Some(0), true), Some(0), "a removal says it, even 0");
        assert_eq!(freed_shown(None, true), None);
    }

    #[test]
    fn key_edit_replaces_the_mask() {
        assert_eq!(key_edit("********", "********abc"), "abc");
        assert_eq!(key_edit("********", "abc********"), "abc");
        assert_eq!(key_edit("********", "abc"), "abc");
        assert_eq!(key_edit("********", "*******"), "");
        assert_eq!(key_edit("********", ""), "");
        assert_eq!(key_edit("********", "********"), "********");
        assert_eq!(key_edit("********", "****a****"), "a");
        assert_eq!(key_edit("********", "***abc*****"), "abc");
        assert_eq!(key_edit("abc", "abcd"), "abcd");
        assert_eq!(key_edit("abc", ""), "");
    }

    #[test]
    fn themes_and_hidden_lists_parse() {
        assert_eq!(parse_theme(&json!({ "values": { "vt-theme": "cinema" } })), "cinema");
        assert_eq!(parse_theme(&json!({ "values": { "vt-theme": "nonsense" } })), "auto");
        assert_eq!(parse_theme(&json!({})), "auto");
        assert_eq!(parse_hidden(r#"["library","result"]"#), vec!["library".to_string(), "result".to_string()]);
        assert_eq!(parse_hidden("not json"), Vec::<String>::new());
    }

    #[test]
    fn a_provider_shows_its_own_key_never_the_previous_one() {
        let keys: Map<String, Value> = serde_json::from_str(r#"{"openai|":"sk-a","openai|http://x":"sk-b"}"#).unwrap();
        assert_eq!(key_for(&keys, "", "openai", ""), "sk-a");
        assert_eq!(key_for(&keys, "", "openai", "http://x"), "sk-b");
        assert_eq!(key_for(&keys, "", "deepseek", ""), "", "another provider starts with no key");
        assert_eq!(key_for(&keys, "", "", ""), "");
    }

    #[test]
    fn the_account_in_use_owns_the_key_box() {
        let keys: Map<String, Value> = serde_json::from_str(r#"{"openai|":"sk-a","acct:ab12":"********"}"#).unwrap();
        assert_eq!(key_slot("ab12", "openai", ""), "acct:ab12");
        assert_eq!(key_slot("", "openai", "http://x"), "openai|http://x");
        assert_eq!(key_for(&keys, "ab12", "openai", ""), "********");
        assert_eq!(key_for(&keys, "zz", "openai", ""), "", "an account without a key never borrows the provider's");
        assert_eq!(key_for(&keys, "ab12", "", ""), "", "no provider, no key");
        assert_eq!(key_put_body("acct:ab12", ""), json!({ "keys": { "acct:ab12": "" } }));
        assert_eq!(key_put_body("acct:ab12", "********"), json!({ "keys": { "acct:ab12": "********" } }));
    }

    #[test]
    fn accounts_parse_and_switch_like_the_web() {
        let list = parse_accounts(r#"[{"id":"a1","name":"Work","refine":"openai","rurl":"","rmodel":"gpt"},{"name":"no id"},{"id":""},5,{"id":"b2","refine":"ollama"}]"#);
        assert_eq!(list.len(), 2);
        assert!(parse_accounts("not json").is_empty());
        let keys = json!({"openai|": "••••"}).as_object().cloned().unwrap();
        let none = Map::new();
        let in_use = json!({"racct": "a1"}).as_object().cloned().unwrap();
        assert!(typed_key_without_account(&none, &keys, "openai", ""), "a typed key with no account: re-read after the switch");
        assert!(!typed_key_without_account(&in_use, &keys, "openai", ""), "an account already in use: nothing to adopt");
        assert!(!typed_key_without_account(&none, &keys, "ollama", ""), "no key for that provider");
        assert!(!typed_key_without_account(&none, &keys, "", ""), "no AI");
        assert!(parse_accounts("").is_empty());
        assert!(parse_accounts(r#"{"id":"a1"}"#).is_empty());

        assert_eq!(account_fields(find_account(&list, "a1")), ("a1".into(), "openai".into(), "".into(), "gpt".into()));
        assert_eq!(account_fields(find_account(&list, "missing")), Default::default(), "none: no AI");
        assert_eq!(account_fields(find_account(&list, "b2")).3, "", "a missing field reads as empty");

        // the switch body: the account's fields and racct, unknown keys kept, no key
        let mut raw: Map<String, Value> = serde_json::from_str(r#"{"imp":"x","rkey":"s"}"#).unwrap();
        let (racct, refine, rurl, rmodel) = account_fields(find_account(&list, "a1"));
        raw.insert("racct".into(), json!(racct));
        let body = settings_body(&raw, true, &refine, &rmodel, &rurl, "", "", "");
        assert_eq!(body["racct"], json!("a1"));
        assert_eq!(body["refine"], json!("openai"));
        assert_eq!(body["rmodel"], json!("gpt"));
        assert_eq!(body["imp"], json!("x"));
        assert!(body.get("rkey").is_none());
        assert_eq!(racct_of(&raw), "a1");
        assert_eq!(racct_of(&Map::new()), "");
    }

    #[test]
    fn old_settings_adopt_their_one_matching_account() {
        let list = parse_accounts(r#"[{"id":"a1","refine":"openai","rurl":"","rmodel":""},{"id":"b2","refine":"ollama","rurl":"http://h","rmodel":"q"}]"#);
        let s = |t: &str| serde_json::from_str::<Map<String, Value>>(t).unwrap();
        assert_eq!(adopt_account(&s(r#"{"refine":"ollama","rurl":"http://h","rmodel":"q"}"#), &list), Some("b2".into()));
        assert_eq!(adopt_account(&s(r#"{"refine":"openai"}"#), &list), Some("a1".into()));
        assert_eq!(adopt_account(&s(r#"{"refine":"openai","racct":""}"#), &list), None, "already chose");
        assert_eq!(adopt_account(&s(r#"{"refine":""}"#), &list), None, "no AI");
        assert_eq!(adopt_account(&s(r#"{"refine":"openai","rmodel":"x"}"#), &list), None, "no match");
        let two = parse_accounts(r#"[{"id":"a","refine":"openai"},{"id":"b","refine":"openai"}]"#);
        assert_eq!(adopt_account(&s(r#"{"refine":"openai"}"#), &two), None, "two matches: not guessed");
    }

    #[test]
    fn a_new_provider_or_address_drops_the_accounts_key() {
        let mut list = parse_accounts(r#"[{"id":"a1","name":"","refine":"openai","rurl":"","rmodel":""}]"#);
        assert_eq!(edit_account(&mut list, "a1", &[("name", "Work".into())]), Some(false), "a name keeps the key");
        assert_eq!(list[0]["name"], json!("Work"));
        assert_eq!(edit_account(&mut list, "a1", &[("rmodel", "gpt".into())]), Some(false));
        assert_eq!(edit_account(&mut list, "a1", &[("rmodel", "gpt".into())]), None, "same value: nothing to save");
        assert_eq!(edit_account(&mut list, "a1", &[("rurl", "https://x".into())]), Some(true));
        assert_eq!(edit_account(&mut list, "a1", &[("refine", "openai".into()), ("rurl", "".into()), ("rmodel", "".into())]), Some(true));
        assert_eq!(list[0]["rmodel"], json!(""));
        assert_eq!(edit_account(&mut list, "a1", &[("refine", "groq".into()), ("rurl", "".into()), ("rmodel", "".into())]), Some(true));
        assert_eq!(list[0]["refine"], json!("groq"));
        assert_eq!(edit_account(&mut list, "zz", &[("name", "x".into())]), None, "unknown account");
    }

    #[test]
    fn new_ids_are_eight_hex_and_unique() {
        let list = parse_accounts(r#"[{"id":"0000000a"}]"#);
        assert_eq!(new_account_id(&list, 0x0a), "0000000b");
        assert_eq!(new_account_id(&list, 0x1_0000_00ff), "000000ff");
        assert_eq!(new_account_id(&[], u32::MAX as u128).len(), 8);
    }

    #[test]
    fn test_answers_map_to_the_webs_codes() {
        let c = |v: Value| tested_code(&v);
        assert_eq!(c(json!({ "result": "ok", "status": 0 })), ("ACC_RESULT_OK", String::new()));
        assert_eq!(c(json!({ "result": "wrong_key", "status": 401 })).0, "ACC_RESULT_WRONG_KEY");
        assert_eq!(c(json!({ "result": "no_quota", "status": 429 })).0, "ACC_RESULT_NO_QUOTA");
        assert_eq!(c(json!({ "result": "unreachable" })).0, "ACC_RESULT_UNREACHABLE");
        assert_eq!(c(json!({ "result": "address" })).0, "AI_ADDRESS_MUST_HTTPS_COMPUTER");
        assert_eq!(c(json!({ "result": "missing" })).0, "ACC_RESULT_MISSING");
        assert_eq!(c(json!({ "result": "failed", "status": 500 })), ("ACC_RESULT_FAILED", " (HTTP 500)".into()));
        assert_eq!(c(json!({ "result": "failed", "status": 0 })), ("ACC_RESULT_FAILED", String::new()));
        assert_eq!(c(json!({})).0, "ACC_RESULT_FAILED");
    }

    #[test]
    fn settings_body_keeps_unknown_keys_and_drops_the_key() {
        let raw: Map<String, Value> = serde_json::from_str(r#"{"rkey":"secret","imp":"","extra":7}"#).unwrap();
        let got = settings_body(&raw, false, "ollama", "qwen", "http://a", "x", "{name}", "a=b");
        assert_eq!(got["rkey"], Value::Null);
        assert!(got.get("rkey").is_none());
        assert_eq!(got["extra"], json!(7));
        assert_eq!(got["accents"], json!(false));
        assert_eq!(got["gloss"], json!("a=b"));
    }

    #[test]
    fn a_refusal_sentence_survives_the_reload_after_it() {
        assert_eq!(error_after_load(Some("changed elsewhere".into()), true).as_deref(), Some("changed elsewhere"));
        assert_eq!(error_after_load(Some("old".into()), false), None, "an ordinary read clears an old message");
        assert_eq!(error_after_load(None, true), None);
    }

    #[test]
    fn portal_body_falls_back_to_server_defaults() {
        let body = portal_body_v(true, "abc", r"C:\a.pfx", "pw", "", "7", "0", "base", "s1");
        assert_eq!(body["seen"], json!("s1"), "the stamp read goes back: settings changed elsewhere are refused");
        assert_eq!(body["settings"]["port"], json!(8443));
        assert_eq!(body["settings"]["maxUploadMb"], json!(500));
        assert_eq!(body["settings"]["jobsPerDay"], json!(7));
        assert_eq!(body["settings"]["keepHours"], json!(24)); // like the web: 0 falls back to the default
        assert_eq!(body["certPassword"], json!("pw"));
        assert_eq!(portal_body_v(false, "8443", "", "", "", "", "", "small", "")["certPassword"], Value::Null);
    }

    #[test]
    fn sizes_and_dates_read_like_the_web() {
        assert_eq!(mb(2_500_000_000.0), "2.5 GB");
        assert_eq!(mb(50_000.0), "0.1 MB");
        assert_eq!(mb(12_345_678.0), "12.3 MB");
        assert_eq!(ceil_mb(1), "1 MB");
        assert_eq!(ceil_mb(1_048_577), "2 MB");
        assert_eq!(fmt_date("2026-12-20T17:00:00+00:00"), "20/12/2026");
        assert_eq!(fmt_date("late"), "late");
        assert_eq!(num_text(&json!(8443.0)), "8443");
        assert_eq!(num_text(&json!("ab")), "ab");
        assert_eq!(num_text(&Value::Null), "");
    }

    #[test]
    fn import_notes_split_into_one_or_many_parts() {
        let notes = json!([
            [{ "code": "COPIED_VOICE_MODEL_FILES", "args": ["3"], "text": "Đã chép 3 file giọng/model" }, { "code": "KEEPING_FILES_ALREADY_MACHINE", "args": ["2"], "text": "" }],
            { "code": "", "text": "Plain sentence" }
        ]);
        let out = split_notes(&notes);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].len(), 2);
        assert_eq!(out[1].len(), 1);
        assert_eq!(out[1][0]["text"], "Plain sentence");
        assert_eq!(split_notes(&json!(null)), Vec::<Vec<Value>>::new());
    }

    #[test]
    fn aux_jobs_lock_while_live() {
        let mut a = AuxJob::new(AuxKind::Lib);
        assert!(a.busy && !a.live());
        a.busy = false;
        a.status = "running".into();
        assert!(a.live());
        a.done = true;
        assert!(!a.live());
    }
}
