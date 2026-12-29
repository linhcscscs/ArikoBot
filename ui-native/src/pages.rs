//! One module per page. To add one: a module with `new(window, cx) -> AnyView`, and a line in `PAGES`.
use gpui::{AnyView, App, Window};

mod affiliate;
mod agent;
mod analyze;
mod bot_editor;
mod bio;
mod bots;
mod calendar;
mod changer;
mod channels;
mod comic;
mod compose;
mod connect;
mod crawl;
mod download;
mod excel;
mod guide;
mod history;
mod ledger;
mod live;
mod market;
mod overview;
mod post;
mod products;
mod pvideo;
mod result;
mod screen;
mod skills;
mod thumbnail;
mod script;
mod settings;
mod shorts;
mod sound;
mod stats;
mod source;
mod voices;
mod voice;
mod watch;
mod workflow;

pub type New = fn(&mut Window, &mut App) -> AnyView;

/// (language code of the title, constructor), in menu order.
pub const PAGES: &[(&str, New)] = &[
    ("OVERVIEW", overview::new), // web id 'home' (modules/home/index.js): the start page
    ("VIDEO", source::new),
    ("DOWNLOAD_VIDEOS", download::new), // web id 'download' (modules/translate/index.js, page in modules/share)
    ("SHORTS", shorts::new),            // web id 'shorts'
    ("THUMB_PICTURE", thumbnail::new),  // web id 'thumbnail'
    ("IMAGE_TRANSLATION", comic::new),
    ("SCREEN_TRANSLATION", screen::new), // web id 'screen' (modules/translate/index.js)
    ("VOICE_TRANSLATION", live::new),    // web id 'live'
    ("READ_SCRIPT", script::new),
    ("RESULT", result::new),
    ("HISTORY", history::new),
    ("GD_NAME", guide::new), // web id 'guide' (modules/home/index.js)
    ("VOICE_LIBRARY", voices::new),
    ("POSTING_SCHEDULE", post::new),           // web id 'post' (modules/share/index.js)
    ("PRODUCTS_BOOK", products::new),          // web id 'products'
    ("CREATE_AFFILIATE_LINK", affiliate::new), // web id 'aff'
    ("PRODUCT_VIDEO", pvideo::new),            // web id 'pvideo'
    ("CAL_TITLE", calendar::new),              // web id 'calendar'
    ("CONNECT_ACCOUNT", connect::new),         // web id 'connect'
    ("POST_STATS", stats::new),                // web id 'stats'
    ("BIO_TITLE", bio::new),                   // web id 'bio'
    ("DATA_COLLECTION", crawl::new),           // web id 'crawl'
    ("LEDGER_TITLE", ledger::new),             // web id 'ledger'
    ("CREATE_VOICE", voice::new),
    ("LIVE_VOICE_CHANGER", changer::new),  // web id 'changer' (modules/changer/index.js)
    ("SOUNDS_AND_SHORTCUTS", sound::new),  // web id 'sounds'
    ("WORKFLOW", workflow::new),           // web id 'workflow' (modules/auto/index.js, first feature)
    ("COMPOSE", compose::new),             // web id 'compose'
    ("ANALYZE", analyze::new),             // web id 'analyze'
    ("WATCHED_FOLDER", watch::new),
    ("CHANNEL_WATCH", channels::new), // web id 'channels'
    ("AGENT", agent::new),
    ("SKILLS", skills::new),
    ("SKILL_STORE", market::new),
    ("SY_APPEARANCE", settings::appearance), // web id 'settings' (modules/system/index.js)
    ("SY_TRANSLATION", settings::translation),
    ("SY_FEATURES", settings::features),
    ("SY_MACHINE", settings::machine),
];
