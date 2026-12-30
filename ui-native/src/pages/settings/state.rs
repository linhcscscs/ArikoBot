//! State: settings structs/enums, card catalog, constants, SettingsPage entity.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FolderConfig {
    pub(super) export_root: String,
    pub(super) import_root: String,
    pub(super) data_dir: String,
    pub(super) auto_export: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ResourceLimits {
    pub(super) threads: u32,
    pub(super) max_jobs: u32,
    pub(super) low_priority: bool,
    pub(super) gpu: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LimitsState {
    pub(super) limits: ResourceLimits,
    pub(super) cores: u32,
    pub(super) nvidia: bool,
    pub(super) amd: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FolderField {
    Export,
    Import,
    /// the subfolder box of the export-pattern card (`s.exp`), not the output folder of the Folders card
    Sub,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AuxKind {
    Lib,
    Prefetch,
}

/// A queued job the page polls until it ends: switching libraries, fetching models offline.
pub(super) struct AuxJob {
    pub(super) kind: AuxKind,
    pub(super) id: String,
    pub(super) status: String,
    pub(super) step: String,
    pub(super) percent: u64,
    pub(super) error: Option<String>,
    pub(super) done: bool,
    pub(super) busy: bool,
    /// reads of the job that failed in a row: one lost answer is not the end of a job that still runs
    pub(super) fails: u32,
}

impl AuxJob {
    pub(super) fn new(kind: AuxKind) -> Self {
        Self { kind, id: String::new(), status: String::new(), step: String::new(), percent: 0, error: None, done: false, busy: true, fails: 0 }
    }

    pub(super) fn live(&self) -> bool {
        !self.done && (self.status == "queued" || self.status == "running")
    }
}

/// (pref id, name code, swatches) — `THEMES` in frontend/src/lib/theme.js.
pub(super) const THEMES: [(&str, &str, [u32; 3]); 7] = [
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
pub(super) const PARTS: &[(&str, &str)] = &[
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
pub(super) const FILE_GROUPS: &[(&str, &str)] = &[
    ("voices", "READING_VOICE"),
    ("profiles", "TRAINED_VOICES_INCLUDING_VOICE_RECORDINGS"),
    ("models", ""),
];

pub(super) const POLL_FAILS: u32 = 5;

pub(super) const HIDDEN: Duration = Duration::from_secs(5);

pub(super) struct SettingsPage {
    /// Which of the four system pages is drawn (`PARTS_OF_SYSTEM`); one page state serves them all, so no copy of the
    /// preferences can go stale behind another.
    pub(super) part: usize,
    pub(super) lang_touched: bool,
    pub(super) lang_synced: bool,
    pub(super) loading_prefs: bool,
    pub(super) lang_error: Option<String>,

    pub(super) export_root: String,
    pub(super) import_root: String,
    pub(super) data_dir: String,
    pub(super) auto_export: bool,
    pub(super) folders_loaded: bool,
    pub(super) loading_config: bool,
    pub(super) folders_dirty: bool,
    pub(super) folders_saving: bool,
    pub(super) folders_saved: bool,
    pub(super) folders_error: Option<String>,

    pub(super) limits: Option<LimitsState>,
    pub(super) loading_limits: bool,
    pub(super) threads_open: bool,
    pub(super) limits_saving: bool,
    pub(super) limits_error: Option<String>,

    pub(super) modules: Option<Vec<ModuleItem>>,
    pub(super) loading_modules: bool,
    /// `GET /api/modules/chosen`: the parts picked at first start (None: never asked)
    pub(super) chosen: Option<Vec<String>>,
    /// chosen parts an update dropped, downloaded one after another (FirstRun.jsx `again`)
    pub(super) gone_queue: Vec<String>,
    pub(super) agreed: HashSet<String>,
    pub(super) modules_error: Option<String>,
    pub(super) module_sending: bool,
    pub(super) module_removing: bool,
    pub(super) module_job: Option<Value>,
    pub(super) module_job_error: Option<String>,
    /// the part the running job installs or removes, with the parts it needs (read before the job changes the list)
    pub(super) module_act: Option<(String, Vec<String>)>,
    /// the job is done: the next list says what it freed and whether a part is left unused
    pub(super) module_finished: bool,
    pub(super) module_freed: Option<u64>,
    /// a part nothing needs any more after a removal: asked, never removed unasked
    pub(super) module_unused: Option<String>,
    pub(super) poll_token: u64,
    pub(super) poll_fails: u32,
    pub(super) seen: Option<Instant>,
    pub(super) quit_done: bool,

    // the look and the menu (prefs vt-theme, vt-hidden)
    pub(super) theme: String,
    pub(super) theme_touched: bool,
    pub(super) hidden_synced: bool,

    // vt-settings: the common form every job reads
    pub(super) accents: bool,
    pub(super) refine: String,
    pub(super) rmodel: String,
    pub(super) rurl: String,
    pub(super) rkey: String,
    /// every saved key by `provider|url` slot, as `GET /api/prefs` sent them (context.jsx `keys`): a mask, never the key;
    /// requests send the mask back and the app fills the saved key in, saving the mask keeps it, saving "" removes it
    pub(super) keys: Map<String, Value>,
    pub(super) key_dirty: bool,
    pub(super) gloss: String,
    pub(super) exp: String,
    pub(super) name: String,
    pub(super) raw_settings: Map<String, Value>,
    pub(super) settings_touched: bool,
    pub(super) settings_error: Option<String>,

    // named AI accounts (pref vt-accounts, lib/accounts.js): the one in use is `raw_settings.racct`
    pub(super) accounts: Vec<Value>,
    /// accounts deleted here: a fresh copy of the list must not bring them back
    pub(super) acct_deleted: HashSet<String>,
    /// accounts created and accounts edited on this page: only these go over a fresh copy of the list
    pub(super) acct_added: HashSet<String>,
    pub(super) acct_edited: HashSet<String>,
    /// `vt-settings` as last read or written: a field whose value differs from it was edited here
    pub(super) settings_seen: Map<String, Value>,
    /// features shown (false) or hidden (true) here: every write of `vt-hidden` applies all of them to a fresh copy
    pub(super) hidden_wants: std::collections::HashMap<String, bool>,
    /// the account whose boxes are open for editing
    pub(super) acct_open: Option<String>,
    /// the answer of `POST /api/prefs/test` per account; None while it runs
    pub(super) acct_tried: std::collections::HashMap<String, Option<Value>>,
    /// the open account's boxes must show what is stored
    pub(super) acct_dirty: bool,

    // offline model prefetch
    pub(super) pf_src: String,
    pub(super) pf_tgt: String,
    pub(super) pf_model: String,

    // python libraries
    pub(super) lib_mode: String,
    pub(super) lib: Option<Value>,
    pub(super) lib_loading: bool,
    pub(super) lib_error: Option<String>,

    // updates
    pub(super) up: Option<Value>,
    pub(super) up_loading: bool,
    pub(super) up_error: Option<String>,
    pub(super) up_token: u64,
    pub(super) up_days: String,
    pub(super) up_token_field: String,

    // portal
    pub(super) portal: Option<Value>,
    pub(super) portal_loading: bool,
    pub(super) portal_saving: bool,
    pub(super) portal_error: Option<String>,
    /// the next portal read keeps `portal_error`: it reloads after a refused save or revoke, whose sentence must stay
    pub(super) portal_keep_error: bool,
    pub(super) portal_touched: bool,
    pub(super) p_enabled: bool,
    pub(super) p_model: String,
    pub(super) p_port: String,
    pub(super) p_cert: String,
    pub(super) p_pw: String,
    pub(super) p_mb: String,
    pub(super) p_day: String,
    pub(super) p_keep: String,
    /// the server's stamp of the portal settings the form was filled from: a save over settings changed elsewhere is refused
    pub(super) p_seen: String,
    pub(super) guest_name: String,
    pub(super) new_code: Option<String>,

    // backup
    pub(super) bk_files: Vec<Value>,
    pub(super) bk_loading: bool,
    pub(super) bk_out: HashSet<String>,
    pub(super) bk_out_files: HashSet<String>,
    pub(super) bk_pass: String,
    pub(super) bk_path: String,
    pub(super) bk_inspect: Option<Value>,
    pub(super) bk_in: HashSet<String>,
    pub(super) bk_in_files: HashSet<String>,
    pub(super) bk_in_pass: String,
    pub(super) bk_rights: bool,
    pub(super) bk_busy: Option<String>,
    pub(super) bk_msg: Option<(bool, String)>,
    /// a refused import that holds program-like files: the server's sentence and the body to send again with
    /// `programs: true` once the user agrees (asked from `render`, which has the window)
    pub(super) bk_ask_programs: Option<(String, Value)>,

    pub(super) aux: Option<AuxJob>,
    pub(super) aux_token: u64,
    pub(super) inputs_dirty: bool,

    pub(super) rmodel_in: Entity<InputState>,
    pub(super) rurl_in: Entity<InputState>,
    pub(super) rkey_in: Entity<InputState>,
    pub(super) acct_name_in: Entity<InputState>,
    pub(super) acct_model_in: Entity<InputState>,
    pub(super) acct_url_in: Entity<InputState>,
    pub(super) acct_key_in: Entity<InputState>,
    pub(super) gloss_in: Entity<TextareaState>,
    pub(super) exp_in: Entity<InputState>,
    pub(super) name_in: Entity<InputState>,
    pub(super) up_days_in: Entity<InputState>,
    pub(super) up_token_in: Entity<InputState>,
    pub(super) port_in: Entity<InputState>,
    pub(super) cert_in: Entity<InputState>,
    pub(super) cert_pw_in: Entity<InputState>,
    pub(super) mb_in: Entity<InputState>,
    pub(super) day_in: Entity<InputState>,
    pub(super) keep_in: Entity<InputState>,
    pub(super) guest_in: Entity<InputState>,
    pub(super) bk_pass_in: Entity<InputState>,
    pub(super) bk_path_in: Entity<InputState>,
    pub(super) bk_in_pass_in: Entity<InputState>,
    pub(super) _subs: Vec<Subscription>,
}

/// The four children of System in the web (frontend/src/modules/system/index.js): their cards, in the web's order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Card {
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

pub(super) const PARTS_OF_SYSTEM: [&[Card]; 4] = [
    &[Card::Language, Card::Theme],
    &[Card::Translated, Card::Keys, Card::Glossary, Card::Prefetch, Card::Export],
    &[Card::Features],
    &[Card::Folders, Card::Libraries, Card::Modules, Card::Limits, Card::Update, Card::Portal, Card::Backup],
];

/// The one settings page behind the four system pages.
pub(super) struct Shared(pub(super) Entity<SettingsPage>);

impl gpui::Global for Shared {}

/// One system page: it tells the shared page which cards to draw, then draws it.
pub(super) struct Part {
    pub(super) page: Entity<SettingsPage>,
    pub(super) part: usize,
}
