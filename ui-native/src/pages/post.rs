//! Posting schedule page (mirroring frontend/src/modules/share/PostPage.jsx): pick a finished video or a
//! path on this machine, write title/description/first comment, tick the platforms, optionally wait until a
//! local time — the app posts on its own clock, so it must stay open. The card below lists the queue and is
//! polled every five seconds (`docs/specs/gpui-14.md`). The web shares one browser-RAM draft between its
//! pages; here every field lives on this page, and the account states are shown as a hint row only — the
//! server still refuses a platform that is not connected, in words (`NOT_CONNECTED_CONNECTIONS_TAB`).
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PathPromptOptions, PromptLevel, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use super::affiliate::{effective_pick, template_markers, LAST_PRODUCT, link_body, parse_templates, with_link, Template};
use crate::kit::{self, from_server, request, text, tx, tx_with, Method};

/// The four destinations with the same fixed labels the web chip row shows (JSX:8, not translated).
/// Past this long without a render the page counts as hidden and the queue is no longer read.
const HIDDEN: Duration = Duration::from_secs(7);
pub(super) const PLATFORMS: [(&str, &str); 4] =[("youtube", "YouTube"), ("facebook", "Facebook Page"), ("instagram", "Instagram"), ("threads", "Threads")];

/// The fixed width of a queue row's buttons, so the columns before it line up row to row.
const ACTIONS_W: f32 = 230.;

/// Extensions the server accepts in `localPath` (`SocialController.VideoExt`).
const VIDEO_EXTS: [&str; 6] = [".mp4", ".mov", ".mkv", ".webm", ".avi", ".m4v"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    /// the "videos made in the app" picker
    Video,
}

// ----------------------------------------------------------------- pure helpers

/// `created`/`publishAt` shown without seconds and offset: `2026-12-21 08:30` (the history row's cut, one shorter).
fn fmt_time(raw: &str) -> String {
    raw.chars().take(16).collect::<String>().replace('T', " ")
}

/// Days since 1970-01-01 of a civil date, and back (Howard Hinnant's algorithms).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// An ISO instant with its offset (`…Z`, `…+00:00`, `…+07:00`, seconds and fractions optional) as UTC
/// (year, month, day, hour, minute). `None` without an offset: such a time is already the one to show.
fn utc_parts(raw: &str) -> Option<(i64, u32, u32, u32, u32)> {
    let s = raw.trim();
    if !s.is_ascii() || s.len() < 17 || !matches!(s.as_bytes()[10], b'T' | b' ') {
        return None;
    }
    let num = |a: usize, b: usize| s.get(a..b).filter(|t| digits(t)).and_then(|t| t.parse::<u32>().ok());
    let (y, mo, d, h, mi) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?);
    let rest = s[16..].trim_start_matches(|c: char| c == ':' || c == '.' || c.is_ascii_digit());
    let offset: i64 = match rest.as_bytes() {
        [b'Z'] | [b'z'] => 0,
        [sign @ (b'+' | b'-'), ..] if rest.len() == 6 && rest.as_bytes()[3] == b':' => {
            let (oh, om) = (rest[1..3].parse::<i64>().ok()?, rest[4..6].parse::<i64>().ok()?);
            if *sign == b'-' { -(oh * 60 + om) } else { oh * 60 + om }
        }
        _ => return None,
    };
    let minutes = days_from_civil(y as i64, mo, d) * 1440 + (h * 60 + mi) as i64 - offset;
    let (y, mo, d) = civil_from_days(minutes.div_euclid(1440));
    let of_day = minutes.rem_euclid(1440);
    Some((y, mo, d, (of_day / 60) as u32, (of_day % 60) as u32))
}

/// A stored instant on this machine's clock, `2026-12-21 08:30`: a post scheduled in the web interface comes back in
/// UTC (`toISOString()`), which must not be shown as if it were the local time.
fn local_time(raw: &str) -> String {
    use windows::Win32::Foundation::SYSTEMTIME;
    let Some((y, mo, d, h, mi)) = utc_parts(raw) else { return fmt_time(raw) };
    let utc = SYSTEMTIME { wYear: y as u16, wMonth: mo as u16, wDay: d as u16, wHour: h as u16, wMinute: mi as u16, ..Default::default() };
    let mut local = SYSTEMTIME::default();
    if unsafe { windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime(None, &utc, &mut local) }.is_err() {
        return fmt_time(raw);
    }
    format!("{:04}-{:02}-{:02} {:02}:{:02}", local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute)
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// The typed local time `YYYY-MM-DDTHH:MM` (seconds optional, the `T` may be a space) becomes the exact
/// instant `"{date}T{time}:{sec}{offset}"` the server binds as a `DateTimeOffset` (no chrono here).
fn build_publish_at(input: &str, offset: &str) -> Option<String> {
    let s = input.trim();
    // ASCII only: every slice below is by byte, and typed words ("21 giờ 30") must not panic
    if !s.is_ascii() || s.len() < 16 {
        return None;
    }
    let (date, rest) = s.split_at(10);
    let b = date.as_bytes();
    let (y, mo, d) = (&date[..4], &date[5..7], &date[8..10]);
    if b[4] != b'-' || b[7] != b'-' || !digits(y) || !digits(mo) || !digits(d) {
        return None;
    }
    if !matches!(rest.as_bytes().first(), Some(&b'T') | Some(&b' ')) {
        return None;
    }
    let time = &rest[1..];
    if time.len() < 5 || !digits(&time[..2]) || time.as_bytes()[2] != b':' || !digits(&time[3..5]) {
        return None;
    }
    let sec = match time.len() {
        5 => "00",
        8 if time.as_bytes()[5] == b':' && digits(&time[6..8]) => &time[6..8],
        _ => return None,
    };
    let (mo_n, d_n, h_n, m_n, s_n) = (mo.parse::<u32>(), d.parse::<u32>(), time[..2].parse::<u32>(), time[3..5].parse::<u32>(), sec.parse::<u32>());
    if !matches!((mo_n, d_n, h_n, m_n, s_n), (Ok(mo), Ok(d), Ok(h), Ok(m), Ok(s)) if (1..=12).contains(&mo) && (1..=31).contains(&d) && h <= 23 && m <= 59 && s <= 59)
    {
        return None;
    }
    Some(format!("{date}T{}:{sec}{offset}", &time[..5]))
}

/// Minutes the local clock is ahead of UTC, from the same instant written both ways as (year, month, day, hour, minute).
fn offset_minutes(local: (u16, u16, u16, u16, u16), utc: (u16, u16, u16, u16, u16)) -> i32 {
    let of_day = |t: (u16, u16, u16, u16, u16)| t.3 as i32 * 60 + t.4 as i32;
    let days = match (local.0, local.1, local.2).cmp(&(utc.0, utc.1, utc.2)) {
        std::cmp::Ordering::Greater => 1440,
        std::cmp::Ordering::Less => -1440,
        std::cmp::Ordering::Equal => 0,
    };
    of_day(local) - of_day(utc) + days
}

/// The typed local time with the machine's own UTC offset for that date (`…+07:00`), asked from the OS.
/// Never read from data: a post scheduled in the web interface comes back with `+00:00`.
fn publish_instant(input: &str) -> Option<String> {
    use windows::Win32::Foundation::SYSTEMTIME;
    let text = build_publish_at(input, "")?; // checked ASCII: `YYYY-MM-DDTHH:MM:SS`
    let n = |from: usize| text[from..from + 2].parse::<u16>().ok();
    let local = SYSTEMTIME { wYear: text[..4].parse().ok()?, wMonth: n(5)?, wDay: n(8)?, wHour: n(11)?, wMinute: n(14)?, wSecond: n(17)?, ..Default::default() };
    let mut utc = SYSTEMTIME::default();
    // also refuses a day the month does not have (31 February)
    unsafe { windows::Win32::System::Time::TzSpecificLocalTimeToSystemTime(None, &local, &mut utc) }.ok()?;
    let parts = |t: &SYSTEMTIME| (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute);
    let minutes = offset_minutes(parts(&local), parts(&utc));
    Some(format!("{text}{}{:02}:{:02}", if minutes < 0 { '-' } else { '+' }, minutes.abs() / 60, minutes.abs() % 60))
}

/// The whole `POST /api/social/posts` body, camelCase exactly like `PostRequest`; an empty `publish_at`
/// drops the key (the server then posts right away with `DateTimeOffset.Now`).
fn post_body(
    platforms: &[&str],
    job_id: &str,
    local: &str,
    video_url: &str,
    title: &str,
    description: &str,
    comment: &str,
    privacy: &str,
    kids: bool,
    synthetic: bool,
    publish_at: Option<&str>,
) -> Value {
    let mut body = json!({
        "platforms": platforms, "jobId": job_id, "localPath": local, "videoUrl": video_url,
        "title": title, "description": description, "comment": comment, "privacy": privacy,
        "madeForKids": kids, "synthetic": synthetic,
    });
    if let Some(at) = publish_at {
        body["publishAt"] = json!(at);
    }
    body
}

/// `GET /api/social/videos` → (id, file name, created) rows, in the server's newest-first order.
fn parse_videos(val: &Value) -> Vec<(String, String, String)> {
    val.as_array()
        .into_iter()
        .flatten()
        .map(|v| {
            (
                v["id"].as_str().unwrap_or_default().to_string(),
                v["name"].as_str().unwrap_or_default().to_string(),
                v["created"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// `GET /api/social/accounts`: youtube/instagram answer booleans, facebook/threads a page name when set.
fn account_connected(accounts: &Value, platform: &str) -> bool {
    match platform {
        "youtube" | "instagram" => accounts[platform].as_bool().unwrap_or(false),
        _ => accounts[platform].is_string(),
    }
}

/// The label a queue row shows for its status, the same five words the web table maps.
fn status_label(status: &str, cx: &App) -> SharedString {
    match status {
        "scheduled" => tx(cx, "SCHEDULED_2"),
        "uploading" => tx(cx, "POSTING"),
        "done" => tx(cx, "POSTED"),
        "error" => tx(cx, "ERROR_2"),
        "missed" => tx(cx, "OVERDUE_APP_WAS_OFF"),
        other => other.into(),
    }
}

/// A row can be sent again when it failed or was missed — or a posted video only gets its comment retried.
fn can_retry(post: &Value) -> bool {
    let status = post["status"].as_str().unwrap_or_default();
    status == "error" || status == "missed" || (status == "done" && post["commentStatus"].as_str() == Some("error"))
}

/// The error codes of a post that may already be online (SocialPost.Unsure on the server, PostPage.jsx:13).
const UNSURE: [&str; 2] = ["PUBLISH_RESULT_UNKNOWN_CHECK_PAGE", "APP_CLOSED_WHILE_POSTING_CHECK_PAGE"];

/// A post (or its automatic comment) that may be online already: re-sending needs a second yes and `?sure=true`.
/// A missed post never started, so it is never unsure (PostPage.jsx:230).
fn is_unsure(post: &Value) -> bool {
    post["status"].as_str() != Some("missed") && post["errorCode"].as_str().is_some_and(|c| UNSURE.contains(&c))
}

/// `descriptions` of `POST /api/social/posts`: every platform's own text (the groups `platform_texts` made).
fn descriptions_map(groups: &[(String, Vec<&str>)]) -> Value {
    groups.iter().flat_map(|(text, group)| group.iter().map(move |p| (p.to_string(), json!(text)))).collect::<serde_json::Map<_, _>>().into()
}

/// The same body with `again: true`, for a refused double only (POST_ALREADY_SCHEDULED) and only once; the caller
/// sends it after the user said yes.
fn again_body(body: &Value, code: Option<&str>) -> Option<Value> {
    (code == Some("POST_ALREADY_SCHEDULED") && body["again"] != true).then(|| {
        let mut again = body.clone();
        again["again"] = json!(true);
        again
    })
}

/// The query of a comment: nothing, or after the user's yes the consent with the tries the list showed.
fn comment_query(sure: bool, seen: Option<i64>) -> String {
    match (sure, seen) {
        (false, _) => String::new(),
        (true, Some(tries)) => format!("?sure=true&seen={tries}"),
        (true, None) => "?sure=true".into(),
    }
}

/// What a comment is sent to: the post's id, or (by link) the platform and the link. The "may be online" question
/// belongs to that target only: another link typed after a failed send is a new comment, asked nothing.
fn comment_target(target: &Option<Value>, platform: &str, url: &str) -> String {
    match target {
        Some(post) => format!("id:{}", text(post, "id")),
        None => format!("link:{platform}:{}", url.trim()),
    }
}

/// The buttons of a "may already be online, send again?" question and the index that sends: Cancel first (the
/// default), so an Enter held or pressed twice never sends a post or a comment twice.
fn resend_buttons<'a>(send: &'a str, cancel: &'a str) -> ([&'a str; 2], usize) {
    ([cancel, send], 1)
}

/// The query of a retry: an unsure post carries the consent and the tries the list showed (PostPage.jsx:232).
fn retry_query(seen: Option<i64>) -> String {
    seen.map(|tries| format!("?sure=true&seen={tries}")).unwrap_or_default()
}

fn platform_label(platform: &str) -> &str {
    PLATFORMS.iter().find(|(id, _)| *id == platform).map(|(_, name)| *name).unwrap_or(platform)
}

/// The server's `sessionRisk` on a scheduled post: its login may be gone by then (PostPage.jsx / CalendarPage.jsx).
pub(crate) fn risk_code(post: &Value) -> Option<&'static str> {
    match post["sessionRisk"].as_str()? {
        "" => None,
        "reconnect" => Some("SESSION_RISK_RECONNECT"),
        _ => Some("SESSION_RISK_EXPIRES"),
    }
}

/// A published row can get a new comment: it is online and the platform gave its id.
fn can_comment(post: &Value) -> bool {
    post["status"].as_str() == Some("done") && !text(post, "remoteId").is_empty()
}

/// The saved default comment fills the common box only when it is empty, and only when the default changed
/// since this page last read it: a box the user cleared stays empty (PostPage.jsx `seeded`).
fn seed_comment(current: &str, last_seen: &str, fresh: &str) -> Option<String> {
    (fresh != last_seen && !fresh.is_empty() && current.trim().is_empty()).then(|| fresh.to_string())
}

/// `comments` of `POST /api/social/posts`: each ticked platform's own text, "" = the common comment.
fn comments_map(platforms: &[&str], own: &[String; 4]) -> Value {
    let pick = |p: &str| PLATFORMS.iter().position(|(id, _)| *id == p).map(|i| own[i].clone()).unwrap_or_default();
    platforms.iter().map(|p| (p.to_string(), json!(pick(p)))).collect::<serde_json::Map<_, _>>().into()
}

/// One row of `GET /api/post/limits` (PostText.Limit on the server).
#[derive(Clone, Debug, PartialEq)]
struct Limit {
    platform: String,
    has_title: bool,
    title: usize,
    description: usize,
    bytes: bool,
    tags: usize,
    wide: bool,
}

fn parse_limits(v: &Value) -> Vec<Limit> {
    let n = |x: &Value| x.as_u64().unwrap_or(0) as usize;
    v["platforms"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| Limit {
            platform: l["platform"].as_str().unwrap_or_default().to_string(),
            has_title: l["hasTitle"].as_bool().unwrap_or(false),
            title: n(&l["title"]),
            description: n(&l["description"]),
            bytes: l["bytes"].as_bool().unwrap_or(false),
            tags: n(&l["tags"]),
            wide: l["wideBytes"].as_bool().unwrap_or(false),
        })
        .collect()
}

/// As the platform counts (postText.js size): UTF-8 bytes, or JS characters (UTF-16 units) with an emoji as its 4 bytes.
fn text_size(text: &str, l: &Limit) -> usize {
    if l.bytes {
        return text.len();
    }
    text.encode_utf16().count() + if l.wide { 2 * text.chars().filter(|c| u32::from(*c) >= 0x10000).count() } else { 0 }
}

fn hashtag_count(text: &str) -> usize {
    static TAG: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    TAG.get_or_init(|| regex::Regex::new(r"(^|\s)[#＃][\p{L}\p{N}_]+").unwrap()).find_iter(text).count()
}

/// A platform without a title field gets the title as the first line of its text (postText.js effective).
fn effective(l: &Limit, title: &str, description: &str) -> (String, String) {
    let (t, d) = (title.trim(), description.trim());
    if l.has_title {
        (t.to_string(), d.to_string())
    } else {
        (String::new(), [t, d].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n\n"))
    }
}

/// (title too long, description too long or too many hashtags) — postText.js check().
fn text_over(l: &Limit, title: &str, description: &str) -> (bool, bool) {
    let (t, d) = effective(l, title, description);
    let title_over = l.has_title && t.encode_utf16().count() > l.title;
    (title_over, text_size(&d, l) > l.description || hashtag_count(&d) > l.tags)
}

fn squash(text: &str) -> String {
    text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Disclosure {
    None,
    Already,
    Added,
    NoFit,
}

/// The disclosure line (and #ad where the platform keeps hashtags) appended once (postText.js withDisclosure).
fn with_disclosure(l: &Limit, title: &str, description: &str, line: &str) -> (String, Disclosure) {
    let core = line.trim();
    if core.is_empty() {
        return (description.to_string(), Disclosure::None);
    }
    if squash(&effective(l, title, description).1).contains(&squash(core)) {
        return (description.to_string(), Disclosure::Already);
    }
    let has_ad = regex::Regex::new(r"(?i)(^|\s)#ad(\s|$)").unwrap().is_match(description);
    let tags: &[&str] = if l.tags > 0 && !has_ad { &[" #ad", ""] } else { &[""] };
    for tag in tags {
        if !tag.is_empty() && hashtag_count(&effective(l, title, description).1) >= l.tags {
            continue;
        }
        let line = format!("{core}{tag}");
        let next = [description.trim(), line.as_str()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n\n");
        let (_, d) = effective(l, title, &next);
        if text_size(&d, l) <= l.description && hashtag_count(&d) <= l.tags {
            return (next, Disclosure::Added);
        }
    }
    (description.to_string(), Disclosure::NoFit)
}

/// Does a text hold a link the app made: one inserted here, or one built from a saved template (postText.js hasAffiliate).
fn has_affiliate(texts: &[&str], made: &[String], templates: &[Template]) -> bool {
    let all = texts.iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("\n");
    made.iter().filter(|m| !m.is_empty()).cloned().chain(template_markers(templates)).any(|m| all.contains(&m))
}

/// What each picked platform receives, grouped by text as the web sends them (PostPage.jsx:104-142): the description
/// with the disclosure line where an affiliate link is, or the refusal (TEXT_TOO_LONG_FOR_PLATFORM / DISCLOSURE_DOES_NOT_FIT
/// and the platform). Without the limits table (not read yet, or an older server) the text goes as typed.
fn platform_texts<'a>(
    platforms: &[&'a str],
    limits: &[Limit],
    title: &str,
    description: &str,
    comment: &str,
    own: &[String; 4],
    made: &[String],
    templates: &[Template],
    line: &str,
) -> Result<Vec<(String, Vec<&'a str>)>, (&'static str, &'a str)> {
    // (platform, text, too long, disclosure does not fit); the web says "too long" before "does not fit"
    let rows: Vec<(&'a str, String, bool, bool)> = platforms
        .iter()
        .map(|&p| match limits.iter().find(|l| l.platform == p) {
            None => (p, description.to_string(), false, false),
            Some(l) => {
                let own_comment = PLATFORMS.iter().position(|(id, _)| *id == p).map(|i| own[i].as_str()).filter(|c| !c.is_empty()).unwrap_or(comment);
                let (text, status) = if has_affiliate(&[description, own_comment], made, templates) {
                    with_disclosure(l, title, description, line)
                } else {
                    (description.to_string(), Disclosure::None)
                };
                let (t, d) = text_over(l, title, &text);
                (p, text, t || d, status == Disclosure::NoFit)
            }
        })
        .collect();
    if let Some(r) = rows.iter().find(|r| r.2) {
        return Err(("TEXT_TOO_LONG_FOR_PLATFORM", r.0));
    }
    if let Some(r) = rows.iter().find(|r| r.3) {
        return Err(("DISCLOSURE_DOES_NOT_FIT", r.0));
    }
    let mut groups: Vec<(String, Vec<&'a str>)> = Vec::new();
    for (p, text, _, _) in rows {
        match groups.iter_mut().find(|(d, _)| *d == text) {
            Some((_, list)) => list.push(p),
            None => groups.push((text, vec![p])),
        }
    }
    Ok(groups)
}

/// `POST /api/social/comment-defaults` body (PostPage.jsx `saveDefault`): the common text shown here, and only the
/// platform texts changed here (`own` differs from `seen`) laid over the `fresh` ones, so a text the Affiliate page
/// or the web saved meanwhile stays.
fn defaults_body(fresh: &Value, common: &str, own: &[String; 4], seen: &[String; 4]) -> Value {
    let mut platforms = fresh["platforms"].as_object().cloned().unwrap_or_default();
    for (((id, _), mine), seen) in PLATFORMS.iter().zip(own).zip(seen) {
        let mine = mine.trim();
        if mine == seen {
            continue;
        }
        if mine.is_empty() {
            platforms.remove(*id);
        } else {
            platforms.insert(id.to_string(), json!(mine));
        }
    }
    json!({ "comment": common, "platforms": platforms })
}

// ----------------------------------------------------------------- page

struct PostPage {
    videos: Vec<(String, String, String)>,
    /// the picked finished video: its job id and name, kept by id so a reloaded list cannot shift it
    pick: Option<(String, String)>,
    privacy: &'static str,
    platforms: Vec<&'static str>,
    synthetic: bool,
    kids: bool,
    accounts: Option<Value>,
    posts: Vec<Value>,
    msg: Option<(bool, String)>,
    load_error: Option<String>,
    /// other computers running on this data folder now (`GET /api/social/machines`): both may post a post twice
    others: Vec<String>,
    action_error: Option<String>,
    sending: bool,
    /// a refused double (POST_ALREADY_SCHEDULED): the server's sentence and the body to send again only after a yes
    ask_again: Option<(String, Value)>,
    /// the target (`comment_target`) whose last comment's result is unknown (it may be online): the next Send to
    /// that same target asks first and says `sure`
    box_ask: Option<String>,
    open: Option<Menu>,
    /// answers are dropped when an older one arrives after a newer one (comic.rs `poll_token`)
    poll_token: u64,
    polling: bool,
    seen: Option<Instant>,
    visit: u64,
    inputs_dirty: bool,
    /// the product link each product box (form, comment box) was last filled with: a box the user emptied stays empty
    product_seeded: [String; 2],
    path_in: Entity<InputState>,
    title_in: Entity<InputState>,
    desc_in: Entity<TextareaState>,
    comment_in: Entity<TextareaState>,
    url_in: Entity<InputState>,
    when_in: Entity<InputState>,
    // the same texts, mirrored from the inputs on every change
    path: String,
    title: String,
    desc: String,
    comment: String,
    url: String,
    when: String,
    /// a comment per platform, in PLATFORMS order ("" = the common one), and the boxes that edit them
    own: [String; 4],
    own_in: Vec<Entity<TextareaState>>,
    each: bool,
    /// the saved defaults as last read, so a cleared box is not filled again
    seen_default: String,
    seen_own: [String; 4],
    /// the comment form: `Some(None)` adds an existing post by its link, `Some(Some(post))` comments a published one
    cbox: Option<Option<Value>>,
    box_platform: &'static str,
    box_text: String,
    box_msg: Option<String>,
    box_busy: bool,
    templates: Vec<Template>,
    /// `GET /api/post/limits`: the limits per platform and the default disclosure line per language
    limits: Value,
    /// the affiliate links inserted on this page (web `made`)
    made: Vec<String>,
    box_pick: String,
    box_url_in: Entity<InputState>,
    box_text_in: Entity<TextareaState>,
    box_product_in: Entity<InputState>,
    box_sub_in: Entity<InputState>,
    /// the same "insert affiliate link" block under the new post's comment
    form_product_in: Entity<InputState>,
    form_sub_in: Entity<InputState>,
    _subs: Vec<Subscription>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<PostPage>| {
        let path_in = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Videos\phim.mp4"));
        let title_in = cx.new(|cx| InputState::new(window, cx));
        let desc_in = cx.new(|cx| TextareaState::new(window, cx));
        let comment_in = cx.new(|cx| TextareaState::new(window, cx));
        let url_in = cx.new(|cx| InputState::new(window, cx).placeholder("https://…/video.mp4"));
        let when_in = cx.new(|cx| InputState::new(window, cx).placeholder("2026-12-25T21:30"));
        let mut subs = Vec::new();
        // a path typed by hand replaces the picked video, as the web keeps jobId only while nothing is typed
        subs.push(cx.subscribe(&path_in, |page: &mut PostPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.path = input.read(cx).value().to_string();
                page.pick = None;
                cx.notify();
            }
        }));
        // the web uses maxLength: keep the same cuts while typing (JSX:51-53 — title 100, description 5000, comment 2000)
        subs.push(cx.subscribe(&title_in, |page: &mut PostPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let (kept, was_cut) = kit::cut(&input.read(cx).value(), 100);
                page.title = kept;
                page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&desc_in, |page: &mut PostPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let (kept, was_cut) = kit::cut(&input.read(cx).value(), 5000);
                page.desc = kept;
                page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&comment_in, |page: &mut PostPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let (kept, was_cut) = kit::cut(&input.read(cx).value(), 2000);
                page.comment = kept;
                page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&url_in, |page: &mut PostPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.url = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&when_in, |page: &mut PostPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.when = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        let own_in: Vec<_> = (0..PLATFORMS.len()).map(|_| cx.new(|cx| TextareaState::new(window, cx))).collect();
        for (i, input) in own_in.iter().enumerate() {
            let max = if PLATFORMS[i].0 == "threads" { 500 } else { 2000 };
            subs.push(cx.subscribe(input, move |page: &mut PostPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), max);
                    page.own[i] = kept;
                    page.inputs_dirty |= was_cut;
                    cx.notify();
                }
            }));
        }
        let box_url_in = cx.new(|cx| InputState::new(window, cx).placeholder("https://…"));
        let box_text_in = cx.new(|cx| TextareaState::new(window, cx));
        let box_product_in = cx.new(|cx| InputState::new(window, cx).placeholder("https://…"));
        let box_sub_in = cx.new(|cx| InputState::new(window, cx).placeholder("video-12"));
        let form_product_in = cx.new(|cx| InputState::new(window, cx).placeholder("https://…"));
        let form_sub_in = cx.new(|cx| InputState::new(window, cx).placeholder("video-12"));
        subs.push(cx.subscribe(&box_text_in, |page: &mut PostPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let (kept, was_cut) = kit::cut(&input.read(cx).value(), 2000);
                page.box_text = kept;
                page.inputs_dirty |= was_cut;
                cx.notify();
            }
        }));
        PostPage {
            videos: Vec::new(),
            pick: None,
            privacy: "public",
            platforms: Vec::new(),
            synthetic: true,
            kids: false,
            accounts: None,
            posts: Vec::new(),
            msg: None,
            load_error: None,
            others: Vec::new(),
            action_error: None,
            sending: false,
            ask_again: None,
            box_ask: None,
            open: None,
            poll_token: 0,
            polling: false,
            seen: None,
            visit: 0,
            inputs_dirty: false,
            product_seeded: Default::default(),
            path_in,
            title_in,
            desc_in,
            comment_in,
            url_in,
            when_in,
            path: String::new(),
            title: String::new(),
            desc: String::new(),
            comment: String::new(),
            url: String::new(),
            when: String::new(),
            own: Default::default(),
            own_in,
            each: false,
            seen_default: String::new(),
            seen_own: Default::default(),
            cbox: None,
            box_platform: "youtube",
            box_text: String::new(),
            box_msg: None,
            box_busy: false,
            templates: Vec::new(),
            limits: Value::Null,
            made: Vec::new(),
            box_pick: String::new(),
            box_url_in,
            box_text_in,
            box_product_in,
            box_sub_in,
            form_product_in,
            form_sub_in,
            _subs: subs,
        }
    })
    .into()
}

impl PostPage {
    /// On every visit: a video finished or an account connected meanwhile must show without a restart.
    fn start_init(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/social/videos", |page, answer, _| {
            if let Ok(list) = answer {
                page.videos = parse_videos(&list);
            }
        });
        request(cx, Method::Get, "/api/post/limits", |page, answer, _| {
            if let Ok(v) = answer {
                page.limits = v;
            }
        });
        request(cx, Method::Get, "/api/social/accounts", |page, answer, _| {
            if let Ok(v) = answer {
                page.accounts = Some(v);
            }
        });
        // read on every visit: a default or template saved on the Affiliate page meanwhile shows here
        self.load_templates(cx);
        self.inputs_dirty = true; // also pre-fills the empty product boxes
        request(cx, Method::Get, "/api/social/comment-defaults", |page, answer, _| {
            let Ok(d) = answer else { return };
            let fresh = d["comment"].as_str().unwrap_or_default().to_string();
            if let Some(c) = seed_comment(&page.comment, &page.seen_default, &fresh) {
                page.comment = c;
                page.inputs_dirty = true;
            }
            page.seen_default = fresh;
            for (i, (id, _)) in PLATFORMS.iter().enumerate() {
                let fresh = d["platforms"][id].as_str().unwrap_or_default().to_string();
                if fresh != page.seen_own[i] {
                    page.each |= !fresh.is_empty();
                    page.own[i] = fresh.clone();
                    page.seen_own[i] = fresh;
                    page.inputs_dirty = true;
                }
            }
        });
        self.start_polling(cx);
    }

    fn load_templates(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/social/affiliate", |page, answer, _| {
            if let Ok(list) = answer {
                page.templates = parse_templates(&list);
            }
        });
    }

    fn save_default(&mut self, cx: &mut Context<Self>) {
        // read again first: a platform text saved on the Affiliate page or the web meanwhile must not be erased
        request(cx, Method::Get, "/api/social/comment-defaults", |page, answer, cx| {
            let fresh = match answer {
                Ok(fresh) => fresh,
                Err(e) => return page.msg = Some((false, e)),
            };
            let common = page.comment.trim().to_string();
            let body = defaults_body(&fresh, &common, &page.own, &page.seen_own);
            request(cx, Method::Post(body.clone()), "/api/social/comment-defaults", move |page: &mut Self, answer, cx| match answer {
                Ok(_) => {
                    page.seen_default = common;
                    for (i, (id, _)) in PLATFORMS.iter().enumerate() {
                        let saved = body["platforms"][id].as_str().unwrap_or_default().to_string();
                        if page.own[i].trim() == page.seen_own[i] && page.own[i] != saved {
                            page.own[i] = saved.clone(); // not touched here: show the text saved elsewhere
                            page.inputs_dirty = true;
                        }
                        page.seen_own[i] = saved;
                    }
                    page.msg = Some((true, tx(cx, "DEFAULT_COMMENT_SAVED").to_string()));
                }
                Err(e) => page.msg = Some((false, e)),
            });
        });
    }

    /// Opens the comment form empty: for a published row, or (`None`) to add an existing post by its link.
    fn open_box(&mut self, post: Option<Value>, window: &mut Window, cx: &mut Context<Self>) {
        for input in [&self.box_url_in, &self.box_product_in, &self.box_sub_in] {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.box_text_in.update(cx, |s, cx| s.set_value("", window, cx));
        self.box_text.clear();
        self.inputs_dirty = true;
        self.box_msg = None;
        self.box_ask = None;
        self.cbox = Some(post);
        self.load_templates(cx);
        cx.notify();
    }

    /// `POST /api/social/affiliate/link`, the answer appended to the comment form's text (`into_box`) or to
    /// the new post's common comment, as LinkInsert.jsx does in both places.
    fn insert_link(&mut self, into_box: bool, cx: &mut Context<Self>) {
        let (product, sub) = if into_box { (&self.box_product_in, &self.box_sub_in) } else { (&self.form_product_in, &self.form_sub_in) };
        let body = link_body(&effective_pick(&self.templates, &self.box_pick), product.read(cx).value().trim(), sub.read(cx).value().trim());
        request(cx, Method::Post(body), "/api/social/affiliate/link", move |page, answer, _| {
            let (link, disclosure) = match answer {
                Ok(v) => (v["link"].as_str().unwrap_or_default().to_string(), v["disclosure"].as_str().unwrap_or_default().to_string()),
                Err(e) => {
                    if into_box {
                        page.box_msg = Some(e);
                    } else {
                        page.msg = Some((false, e));
                    }
                    return;
                }
            };
            page.made.push(link.clone());
            let text = if into_box { &mut page.box_text } else { &mut page.comment };
            *text = with_link(text, &link, &disclosure);
            page.inputs_dirty = true;
            if into_box {
                page.box_msg = None;
            } else {
                page.msg = None;
            }
        });
    }

    /// Send in the comment form. A post whose last comment may be online already (unsure, or a result this window never
    /// got) is asked about first; only a yes sends `?sure=true` with the tries the list shows (`seen`).
    fn send_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.cbox.clone() else { return };
        if self.box_busy {
            return;
        }
        // the row as the list shows it now, not as it was when the form opened
        let now = target.as_ref().map(|t| self.posts.iter().find(|p| p["id"] == t["id"]).cloned().unwrap_or_else(|| t.clone()));
        let seen = now.as_ref().and_then(|p| p["tries"].as_i64());
        let key = comment_target(&target, self.box_platform, &self.box_url_in.read(cx).value());
        if self.box_ask.as_ref() != Some(&key) && !now.as_ref().is_some_and(is_unsure) {
            return self.post_comment(target, comment_query(false, None), cx);
        }
        let lead = match &now {
            Some(p) if is_unsure(p) => from_server(cx, p["errorCode"].as_str(), p["errorArgs"].as_array().map(Vec::as_slice), p["error"].as_str().unwrap_or_default()).to_string(),
            _ => self.box_msg.clone().unwrap_or_default(),
        };
        let asked = key.clone();
        let question = format!("{lead}\n\n{}", tx(cx, "RESEND_COMMENT"));
        let (send, cancel) = (tx(cx, "RESEND_COMMENT"), tx(cx, "CANCEL"));
        let (buttons, yes) = resend_buttons(send.as_ref(), cancel.as_ref());
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &buttons, cx);
        cx.spawn(async move |this, cx| {
            if prompt.await == Ok(yes) {
                this.update(cx, |page, cx| {
                    // the yes holds only for the target it was asked about: the link may have been changed meanwhile
                    let now = comment_target(&target, page.box_platform, &page.box_url_in.read(cx).value());
                    if now == asked {
                        page.post_comment(target, comment_query(true, seen), cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// `POST …/comment{query}`; the answer is the post, whose `commentStatus` says whether the platform took the comment.
    fn post_comment(&mut self, target: Option<Value>, query: String, cx: &mut Context<Self>) {
        if self.box_busy {
            return;
        }
        self.box_busy = true;
        let key = comment_target(&target, self.box_platform, &self.box_url_in.read(cx).value());
        let (path, body) = match target {
            Some(post) => (format!("/api/social/posts/{}/comment{query}", text(&post, "id")), json!({ "comment": self.box_text })),
            None => (format!("/api/social/comment{query}"), json!({ "platform": self.box_platform, "url": self.box_url_in.read(cx).value().trim(), "comment": self.box_text })),
        };
        kit::request_coded(cx, Method::Post(body), path, move |page, answer, cx| {
            page.box_busy = false;
            match answer {
                Ok(p) if p["commentStatus"].as_str() == Some("error") => {
                    page.box_ask = is_unsure(&p).then_some(key); // it may be online: the same text is not sent again without the question
                    page.box_msg = Some(from_server(cx, p["errorCode"].as_str(), p["errorArgs"].as_array().map(Vec::as_slice), p["error"].as_str().unwrap_or_default()).to_string())
                }
                Ok(_) => page.cbox = None,
                Err((code, e)) => {
                    // a "check the page" refusal, or no answer at all (the comment may have gone out): ask before the next send;
                    // a plain refusal (too long, not connected, tried again since) sent nothing
                    page.box_ask = code.as_deref().is_none_or(|c| UNSURE.contains(&c)).then_some(key);
                    page.box_msg = Some(e);
                }
            }
            page.load_posts(cx);
        });
    }

    /// The queue refreshes every five seconds while the page is shown (the web does the same while mounted).
    fn start_polling(&mut self, cx: &mut Context<Self>) {
        if self.polling {
            return;
        }
        self.polling = true;
        self.load_posts(cx);
        Self::load_machines(cx);
        let mut tick = 0u32;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            tick += 1;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.polling = false;
                    return false;
                }
                kit::poll(cx, "/api/social/posts", Self::posts_loaded(page.poll_token)); // skipped while one is on its way
                if tick % 12 == 0 {
                    Self::load_machines(cx); // once a minute, as social.js does
                }
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn load_machines(cx: &mut Context<Self>) {
        kit::poll(cx, "/api/social/machines", |page, answer, _| {
            if let Ok(m) = answer {
                page.others = m["others"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
            }
        });
    }

    fn load_posts(&mut self, cx: &mut Context<Self>) {
        self.poll_token += 1;
        request(cx, Method::Get, "/api/social/posts", Self::posts_loaded(self.poll_token));
    }

    fn posts_loaded(token: u64) -> impl FnOnce(&mut Self, Result<Value, String>, &mut Context<Self>) {
        move |page, answer, _| {
            if page.poll_token != token {
                return; // a newer read was asked for after an action
            }
            match answer {
                Ok(list) => {
                    page.posts = list.as_array().cloned().unwrap_or_default();
                    page.load_error = None;
                }
                Err(e) => page.load_error = Some(e),
            }
        }
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.inputs_dirty {
            return;
        }
        self.inputs_dirty = false;
        let last = LAST_PRODUCT.lock().map(|l| l.clone()).unwrap_or_default();
        for (input, seeded) in [&self.form_product_in, &self.box_product_in].into_iter().zip(&mut self.product_seeded) {
            if !last.is_empty() && last != *seeded && input.read(cx).value().is_empty() {
                input.update(cx, |s, cx| s.set_value(last.clone(), window, cx));
                seeded.clone_from(&last);
            }
        }
        if self.path_in.read(cx).value().as_ref() != self.path {
            self.path_in.update(cx, |s, cx| s.set_value(self.path.clone(), window, cx));
        }
        if self.title_in.read(cx).value().as_ref() != self.title {
            self.title_in.update(cx, |s, cx| s.set_value(self.title.clone(), window, cx));
        }
        let pairs = [(&self.desc_in, &self.desc), (&self.comment_in, &self.comment), (&self.box_text_in, &self.box_text)];
        for (input, want) in pairs.into_iter().chain(self.own_in.iter().zip(&self.own)) {
            if input.read(cx).value().as_ref() != want {
                input.update(cx, |s, cx| s.set_value(want.clone(), window, cx));
            }
        }
    }

    /// The browse button: any picked file whose extension the server would accept; a wrong one says so early.
    fn pick_video_file(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        let ok = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| VIDEO_EXTS.contains(&&*format!(".{}", e.to_lowercase())));
                        if ok {
                            page.path = path.to_string_lossy().into_owned();
                            page.pick = None;
                            page.inputs_dirty = true;
                            page.msg = None;
                        } else {
                            page.msg = Some((false, tx(cx, "VIDEO_FILE_NOT_FOUND_CHOOSE_FROM").to_string()));
                        }
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.msg = Some((false, err.to_string()));
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    fn toggle_platform(&mut self, platform: &'static str, cx: &mut Context<Self>) {
        if let Some(at) = self.platforms.iter().position(|p| *p == platform) {
            self.platforms.remove(at);
        } else {
            self.platforms.push(platform);
        }
        cx.notify();
    }

    /// The web validation order (JSX:30): platforms first, then the confirm, the file itself the server checks.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        self.open = None;
        self.msg = None;
        if self.platforms.is_empty() {
            self.msg = Some((false, tx(cx, "CHOOSE_WHERE_TO_POST").to_string()));
            cx.notify();
            return;
        }
        let when = self.when.trim().to_string();
        let publish_at = if when.is_empty() {
            None
        } else {
            match publish_instant(&when) {
                Some(iso) => Some(iso),
                None => {
                    self.msg = Some((false, tx(cx, "WRONG_POST_TIME_FORMAT").to_string()));
                    cx.notify();
                    return;
                }
            }
        };
        let line = self.limits["disclosure"][kit::language(cx)].as_str().unwrap_or_default().to_string();
        let platforms = self.platforms.clone();
        let groups = match platform_texts(&platforms, &parse_limits(&self.limits), &self.title, &self.desc, &self.comment, &self.own, &self.made, &self.templates, &line) {
            Ok(groups) => groups,
            Err((code, p)) => {
                self.msg = Some((false, tx_with(cx, code, &[platform_label(p)]).to_string()));
                cx.notify();
                return;
            }
        };
        let plats: Vec<&str> = self.platforms.iter().copied().map(platform_label).collect();
        let when_desc = match &publish_at {
            Some(iso) => format!("{} {}", tx(cx, "AT"), fmt_time(iso)),
            None => tx(cx, "RIGHT_NOW").to_string(),
        };
        let mut question = tx_with(cx, "POST_TO", &[self.title.trim(), &plats.join(", "), &when_desc]).to_string();
        // the question names the video that goes out, picked or typed
        let video = self.pick.as_ref().map(|(_, name)| name.as_str()).unwrap_or(self.path.trim());
        if !video.is_empty() {
            question = format!("{video}\n\n{question}");
        }
        let buttons = [tx(cx, "SCHEDULE"), tx(cx, "CANCEL")];
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        let job_id = self.pick.as_ref().map(|(id, _)| id.clone()).unwrap_or_default();
        // one request for every platform, each with its own description and comment: the server takes all or none
        let mut body = post_body(
            &platforms,
            &job_id,
            self.path.trim(),
            self.url.trim(),
            self.title.trim(),
            self.desc.trim(),
            &self.comment,
            self.privacy,
            self.kids,
            self.synthetic,
            publish_at.as_deref(),
        );
        body["descriptions"] = descriptions_map(&groups);
        body["comments"] = comments_map(&platforms, &self.own);
        cx.spawn(async move |this, cx| {
            if prompt.await == Ok(0) {
                this.update(cx, |page, cx| page.send_post(body, cx)).ok();
            }
        })
        .detach();
    }

    /// `POST /api/social/posts`, once: a second press while it is on its way sends nothing. A double of a post already in
    /// the list is refused (POST_ALREADY_SCHEDULED, nothing saved); the user is asked, and only a yes sends `again`.
    fn send_post(&mut self, body: Value, cx: &mut Context<Self>) {
        if self.sending {
            self.msg = Some((false, tx(cx, "PREVIOUS_POST_STILL_SENDING_NOT_SENT").to_string()));
            cx.notify();
            return;
        }
        self.sending = true;
        self.msg = None;
        cx.notify();
        kit::request_coded(cx, Method::Post(body.clone()), "/api/social/posts", move |page, answer, cx| {
            page.sending = false;
            match answer {
                Ok(_) => page.msg = Some((true, tx(cx, "SCHEDULED_3").to_string())),
                Err((code, e)) => match again_body(&body, code.as_deref()) {
                    Some(again) => page.ask_again = Some((e, again)),
                    None => page.msg = Some((false, e)),
                },
            }
            page.load_posts(cx);
        });
    }

    /// The question after a refused double: the server's sentence (which post, when); Cancel leaves it said.
    fn ask_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((said, body)) = self.ask_again.take() else { return };
        // Cancel first (the default): an Enter held or pressed twice after the first question must not say yes here
        let buttons = [tx(cx, "CANCEL"), tx(cx, "SCHEDULE")];
        let prompt = window.prompt(PromptLevel::Warning, &said, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            let yes = prompt.await == Ok(1);
            this.update(cx, |page, cx| {
                if yes {
                    page.send_post(body, cx);
                } else {
                    page.msg = Some((false, said));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// "Đăng ngay" / "Gửi lại bình luận" — `POST /api/social/posts/{id}/retry` (202; 409 words into action_error).
    /// `unsure` is the lead of the question for a post that may already be online, with the tries this list showed;
    /// the server then wants `?sure=true&seen=<tries>` and refuses (409) a post sent again since the list was read.
    fn retry_post(&mut self, id: String, is_comment: bool, unsure: Option<(String, i64)>, window: &mut Window, cx: &mut Context<Self>) {
        let (send, cancel) = (tx(cx, if is_comment { "RESEND_COMMENT" } else { "POST_NOW" }), tx(cx, "CANCEL"));
        // the unsure question ends with what this retry does: a posted video re-sends only its comment (PostPage.jsx:230)
        let question = match &unsure {
            Some((lead, _)) => format!("{lead}{}", tx(cx, if is_comment { "RESEND_COMMENT" } else { "POST_RIGHT_NOW" })),
            None => tx(cx, "POST_RIGHT_NOW").to_string(),
        };
        let sure = retry_query(unsure.as_ref().map(|(_, tries)| *tries));
        let (buttons, yes) = resend_buttons(send.as_ref(), cancel.as_ref());
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &buttons, cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(yes) {
                return;
            }
            this.update(cx, |page, cx| {
                page.action_error = None;
                request(cx, Method::Post(json!({})), format!("/api/social/posts/{id}/retry{sure}"), |page, answer, cx| {
                    // a refusal (e.g. POST_TRIED_AGAIN_SINCE_RELOAD) means the list is old: read it again under the message
                    if let Err(e) = answer {
                        page.action_error = Some(e);
                    }
                    page.load_posts(cx);
                });
            })
            .ok();
        })
        .detach();
    }

    /// Takes a row out of the queue; the video itself is untouched, and posting rows answer 409.
    fn remove_post(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let prompt = window.prompt(PromptLevel::Warning, &tx(cx, "REMOVE_FROM_LIST_VIDEOS_ALREADY_POSTED"), None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                page.action_error = None;
                request(cx, Method::Delete, format!("/api/social/posts/{id}"), |page, answer, cx| {
                    match answer {
                        Ok(_) => page.load_posts(cx),
                        Err(e) => page.action_error = Some(e),
                    }
                });
            })
            .ok();
        })
        .detach();
    }
}

impl PostPage {
    fn card(&self, cx: &App, title: Option<SharedString>) -> gpui::Div {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border)
            .when_some(title, |d, t| d.child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(t)))
    }

    fn chip(id: SharedString, label: SharedString, on: bool, cx: &App) -> gpui::Stateful<gpui::Div> {
        let theme = cx.theme();
        div()
            .id(id)
            .px_3()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(if on { theme.primary } else { theme.border })
            .cursor_pointer()
            .text_sm()
            .when(on, |d| d.bg(theme.muted).text_color(theme.primary))
            .child(label)
    }

    fn label(text_label: SharedString, cx: &App) -> gpui::Div {
        div().text_xs().text_color(cx.theme().muted_foreground).child(text_label)
    }

    /// The finished-video picker, opening like the comic language panel (spec §1, `source.rs` preset bar).
    fn video_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (line, picked, accent) = (theme.border, theme.muted, theme.primary);
        let mut items: Vec<AnyElement> = Vec::new();
        items.push(
            div()
                .id("post-video-none")
                .px_3()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .text_sm()
                .when(self.pick.is_none(), |d| d.bg(picked).text_color(accent))
                .child(tx(cx, "ENTER_A_PATH_BELOW"))
                .on_click(cx.listener(|page, _, _, cx| {
                    page.pick = None;
                    page.open = None;
                    cx.notify();
                }))
                .into_any_element(),
        );
        for (i, (id, name, created)) in self.videos.iter().enumerate() {
            let on = self.pick.as_ref().is_some_and(|(p, _)| p == id);
            let chosen = (id.clone(), name.clone());
            let shown: SharedString = format!("{name} ({})", fmt_time(created)).into();
            items.push(
                div()
                    .id(SharedString::from(format!("post-video-{i}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(shown)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.pick = Some(chosen.clone());
                        page.open = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        div().flex().flex_col().gap_1().p_2().rounded_md().border_1().border_color(line).children(items).into_any_element()
    }

    /// The `accounts` hint row: connected platforms in the accent colour, the rest plain (the server still
    /// refuses an unconnected one with its own translated sentence — GPUI-14 §4).
    fn accounts_row(&self, cx: &App) -> Option<gpui::Div> {
        let accounts = self.accounts.as_ref()?;
        let theme = cx.theme();
        let (muted, accent) = (theme.muted_foreground, theme.primary);
        let pills = PLATFORMS.iter().map(|(id, name)| {
            let ok = account_connected(accounts, id);
            div()
                .id(SharedString::from(format!("post-acc-{id}")))
                .px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(if ok { accent } else { theme.border })
                .text_xs()
                .when(ok, |d| d.text_color(accent))
                .when(!ok, |d| d.text_color(muted))
                .child(format!("{name} — {}", tx(cx, if ok { "CONNECTED" } else { "NOT_CONNECTED" })))
        });
        Some(div().flex().flex_wrap().gap_2().children(pills))
    }

    /// LinkInsert.jsx: template, tracking code, product link, Insert — nothing while no template exists.
    /// Open, not folded like the web `<details>`: a short block, and one state less.
    fn insert_block(&self, into_box: bool, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if self.templates.is_empty() {
            return None;
        }
        let (product, sub) = if into_box { (&self.box_product_in, &self.box_sub_in) } else { (&self.form_product_in, &self.form_sub_in) };
        let side = if into_box { "box" } else { "form" };
        let chosen = effective_pick(&self.templates, &self.box_pick);
        let chips: Vec<_> = self
            .templates
            .iter()
            .map(|t| {
                let name = t.name.clone();
                Self::chip(SharedString::from(format!("post-{side}-tmpl-{name}")), name.clone().into(), chosen == name, cx).on_click(cx.listener(move |page, _, _, cx| {
                    page.box_pick = name.clone();
                    cx.notify();
                }))
            })
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .child(div().text_sm().child(tx(cx, "INSERT_AFFILIATE_LINK")))
                .child(Self::label(tx(cx, "TEMPLATE"), cx))
                .child(div().flex().flex_wrap().gap_2().children(chips))
                .child(Self::label(tx(cx, "EXTRA_TRACKING_CODE_OPTIONAL_REPLACES_SUB"), cx))
                .child(div().w(px(200.)).child(Input::new(sub).small().w_full()))
                .child(Self::label(tx(cx, "PRODUCT_LINK"), cx))
                .child(Input::new(product).small().w_full())
                .child(
                    div().flex().child(
                        Button::new(SharedString::from(format!("post-{side}-insert")))
                            .label(tx(cx, "INSERT_LINK"))
                            .on_click(cx.listener(move |page, _, _, cx| page.insert_link(into_box, cx))),
                    ),
                ),
        )
    }

    /// "A different comment per platform" once two platforms are ticked (or own texts were loaded).
    fn each_block(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !(self.platforms.len() > 1 || (self.each && !self.platforms.is_empty())) {
            return None;
        }
        let boxes: Vec<_> = PLATFORMS
            .iter()
            .enumerate()
            .filter(|(_, (id, _))| self.each && self.platforms.contains(id))
            .map(|(i, (_, name))| div().flex().flex_col().gap_1().child(Self::label((*name).into(), cx)).child(div().h(px(60.)).w_full().child(Textarea::new(&self.own_in[i]).h(px(60.)))))
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(Checkbox::new("post-each").checked(self.each).label(tx(cx, "DIFFERENT_COMMENT_PER_PLATFORM")).on_click(cx.listener(|page, on: &bool, _, cx| {
                    page.each = *on;
                    cx.notify();
                })))
                .when(self.each, |d| d.child(div().text_xs().text_color(cx.theme().muted_foreground).child(tx(cx, "EMPTY_USES_COMMON_COMMENT"))))
                .children(boxes),
        )
    }

    /// The web CommentDialog as an inline form at the top of the queue card.
    fn comment_box(&self, target: &Option<Value>, cx: &mut Context<Self>) -> gpui::Div {
        let (muted, danger) = (cx.theme().muted_foreground, cx.theme().danger);
        let adding = target.is_none();
        let mut form = self
            .card(cx, Some(tx(cx, if adding { "ADD_EXISTING_POST" } else { "COMMENT_UNDER_POST" })))
            .border_color(cx.theme().primary);
        match target {
            None => {
                let chips: Vec<_> = PLATFORMS
                    .iter()
                    .map(|(id, name)| {
                        let pick: &'static str = id;
                        Self::chip(SharedString::from(format!("post-box-to-{pick}")), (*name).into(), self.box_platform == pick, cx).on_click(cx.listener(move |page, _, _, cx| {
                            page.box_platform = pick;
                            cx.notify();
                        }))
                    })
                    .collect();
                form = form
                    .child(Self::label(tx(cx, "PLATFORM"), cx))
                    .child(div().flex().flex_wrap().gap_2().children(chips))
                    .child(Self::label(tx(cx, "POST_LINK"), cx))
                    .child(Input::new(&self.box_url_in).small().w_full())
                    .child(div().text_xs().text_color(muted).child(tx(cx, "ONLY_POSTS_OF_CONNECTED_ACCOUNT")));
            }
            Some(post) => {
                let shown = [text(post, "title"), text(post, "link"), text(post, "remoteId")].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
                form = form.child(div().text_xs().text_color(muted).child(format!("{} · {shown}", platform_label(post["platform"].as_str().unwrap_or_default()))));
            }
        }
        form.child(Self::label(tx(cx, if adding { "COMMENT_EMPTY_ONLY_ADD" } else { "COMMENT" }), cx))
            .child(div().h(px(84.)).w_full().child(Textarea::new(&self.box_text_in).h(px(84.))))
            .children(self.insert_block(true, cx))
            .children(self.box_msg.clone().map(|m| div().text_sm().text_color(danger).child(m)))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("post-box-send")
                            .primary()
                            .label(tx(cx, if adding { "ADD" } else { "SEND" }))
                            .disabled(self.box_busy)
                            .on_click(cx.listener(|page, _, window, cx| page.send_comment(window, cx))),
                    )
                    .child(Button::new("post-box-cancel").label(tx(cx, "CANCEL")).on_click(cx.listener(|page, _, _, cx| {
                        page.cbox = None;
                        cx.notify();
                    }))),
            )
    }

    fn form_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (muted, accent, danger, card_bg, card_line) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.primary, theme.danger, theme.secondary, theme.border)
        };
        let video_label: SharedString = match &self.pick {
            Some((_, name)) => name.clone().into(),
            None if !self.path.trim().is_empty() => self.path.clone().into(),
            None => tx(cx, "ENTER_A_PATH_BELOW"),
        };
        let open = self.open == Some(Menu::Video);
        let panel = open.then(|| self.video_panel(cx));
        let platform_chips: Vec<_> = PLATFORMS
            .iter()
            .map(|(id, name)| {
                let on = self.platforms.contains(id);
                let pick: &'static str = *id;
                Self::chip(SharedString::from(format!("post-to-{pick}")), (*name).into(), on, cx)
                    .on_click(cx.listener(move |page, _, _, cx| page.toggle_platform(pick, cx)))
            })
            .collect();
        let privacy_chips: Vec<_> = ["public", "unlisted", "private"]
            .iter()
            .map(|value| {
                let on = self.privacy == *value;
                let pick: &'static str = *value;
                Self::chip(SharedString::from(format!("post-privacy-{pick}")), tx(cx, &pick.to_uppercase()), on, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.privacy = pick;
                        cx.notify();
                    }))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(card_bg)
            .border_1()
            .border_color(card_line)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "NEW_POST_2")))
            .child(Self::label(tx(cx, "VIDEOS_MADE_IN_THE_APP"), cx))
            .child(div().flex().child(Self::chip("post-pick-video".into(), video_label, open, cx).on_click(cx.listener(|page, _, _, cx| {
                page.open = if page.open == Some(Menu::Video) { None } else { Some(Menu::Video) };
                cx.notify();
            }))))
            .children(panel)
            .child(Self::label(tx(cx, "VIDEO_FILE_MACHINE"), cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.path_in).small().w_full()))
                    .child(
                        Button::new("post-pick-file")
                            .label(tx(cx, "FILE_ON_THIS_MACHINE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_video_file(cx))),
                    ),
            )
            .child(Self::label(tx(cx, "TITLE"), cx))
            .child(Input::new(&self.title_in).small().w_full())
            .child(Self::label(tx(cx, "DESCRIPTION"), cx))
            .child(div().h(px(84.)).w_full().child(Textarea::new(&self.desc_in).h(px(84.))))
            .child(div().flex().flex_wrap().gap_2().children(platform_chips))
            .children(self.accounts_row(cx))
            .child(Self::label(tx(cx, "FIRST_COMMENT_PUT_LINK_HERE_EMPTY"), cx))
            .child(div().h(px(84.)).w_full().child(Textarea::new(&self.comment_in).h(px(84.))))
            .children(self.insert_block(false, cx))
            .children(self.each_block(cx))
            .child(
                div().flex().child(
                    Button::new("post-default")
                        .label(tx(cx, "SAVE_AS_DEFAULT_COMMENT"))
                        .on_click(cx.listener(|page, _, _, cx| page.save_default(cx))),
                ),
            )
            .child(Self::label(tx(cx, "PUBLIC_VIDEO_LINK_THREADS_OPTIONAL_HTTPS"), cx))
            .child(Input::new(&self.url_in).small().w_full())
            .child(div().text_xs().text_color(muted).child(tx(cx, "THREADS_DOES_NOT_ACCEPT_LOCAL_FILES")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(Self::label(tx(cx, "POST_TIME_EMPTY_NOW"), cx))
                            .child(div().w(px(210.)).child(Input::new(&self.when_in).small().w_full())),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(Self::label(tx(cx, "VISIBILITY_YOUTUBE"), cx))
                            .child(div().flex().flex_wrap().gap_2().children(privacy_chips)),
                    ),
            )
            .child(Checkbox::new("post-synthetic").checked(self.synthetic).label(tx(cx, "CONTAINS_AI_GENERATED_VOICE_VISUALS_DECLARED")).on_click(cx.listener(|page, on: &bool, _, cx| {
                page.synthetic = *on;
                cx.notify();
            })))
            .child(Checkbox::new("post-kids").checked(self.kids).label(tx(cx, "MADE_FOR_KIDS_2")).on_click(cx.listener(|page, on: &bool, _, cx| {
                page.kids = *on;
                cx.notify();
            })))
            .child(
                Button::new("post-go")
                    .primary()
                    .label(tx(cx, "SCHEDULE"))
                    .disabled(self.sending)
                    .on_click(cx.listener(|page, _, window, cx| page.submit(window, cx))),
            )
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
            .child(div().text_xs().text_color(muted).child(tx(cx, "SCHEDULE_RUN_BY_APP_MACHINE_MUST")))
    }

    fn queue_row(&self, post: &Value, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (muted, line, accent, danger) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.border, theme.primary, theme.danger)
        };
        let id = text(post, "id").to_string();
        let status = post["status"].as_str().unwrap_or_default();
        let comment_status = post["commentStatus"].as_str().unwrap_or_default();
        let mut shown = status_label(status, cx).to_string();
        if post["added"].as_bool() == Some(true) {
            shown.push_str(" · ");
            shown.push_str(&tx(cx, "ADDED_BY_LINK"));
        }
        if comment_status == "done" {
            shown.push(' ');
            shown.push_str(&tx(cx, "COMMENTED"));
        }
        // the post stores the server code with its arguments: from_server, not said (kit.rs:252)
        let err = from_server(cx, post["errorCode"].as_str(), post["errorArgs"].as_array().map(Vec::as_slice), post["error"].as_str().unwrap_or_default());
        let retry = can_retry(post);
        let is_comment = status == "done";
        let title = text(post, "title");
        let platform: SharedString = platform_label(post["platform"].as_str().unwrap_or_default()).into();
        let when = local_time(post["publishAt"].as_str().unwrap_or_default());
        let (retry_id, del_id) = (id.clone(), id.clone());
        let (link, remote) = (text(post, "link").to_string(), text(post, "remoteId"));
        let commentable = can_comment(post).then(|| post.clone());
        let risk = risk_code(post);
        // may already be online (PostPage.jsx:231): the question carries the "check the page" sentence and the post itself
        let unsure = is_unsure(post).then(|| {
            let lead = format!("{err}\n\n{platform}: {title}{}\n\n", if link.is_empty() { String::new() } else { format!("\n{link}") });
            (lead, post["tries"].as_i64().unwrap_or(0))
        });
        div()
            .flex()
            .gap_3()
            .py_1()
            .border_b_1()
            .border_color(line)
            .child(div().w(px(130.)).flex_none().child(when))
            .child(div().w(px(110.)).flex_none().text_xs().text_color(muted).child(platform))
            .child(
                div()
                    .flex_1()
                    .min_w(px(160.))
                    .flex()
                    .flex_col()
                    .child(title)
                    .when(!link.is_empty(), |d| {
                        d.child(div().flex().child(
                            Button::new(SharedString::from(format!("post-open-{id}"))).link().label(tx(cx, "OPEN_POST")).on_click(move |_, _, cx| cx.open_url(&link)),
                        ))
                    })
                    .when(!remote.is_empty(), |d| d.child(div().text_xs().text_color(muted).child(format!("ID {remote}")))),
            )
            .child(
                div()
                    .w(px(150.))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_sm()
                            .when(status == "error" || status == "missed", |d| d.text_color(danger))
                            .when(status == "done", |d| d.text_color(accent))
                            .child(shown),
                    )
                    .children((!err.is_empty()).then(|| div().text_xs().text_color(danger).child(err)))
                    .when_some(risk, |d, code| {
                        d.child(div().text_xs().text_color(danger).child(tx(cx, code))).child(div().flex().child(
                            Button::new(SharedString::from(format!("po-reconnect-{id}"))).small().label(tx(cx, "CONNECT_ACCOUNT")).on_click(|_, _, cx| kit::goto("CONNECT_ACCOUNT", cx)),
                        ))
                    }),
            )
            .child(
                div()
                    .w(px(ACTIONS_W))
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .when_some(commentable, |d, post| {
                        d.child(
                            Button::new(SharedString::from(format!("post-comment-{id}")))
                                .label(tx(cx, "COMMENT"))
                                .on_click(cx.listener(move |page, _, window, cx| page.open_box(Some(post.clone()), window, cx))),
                        )
                    })
                    .when(retry, |d| {
                        d.child(
                            Button::new(SharedString::from(format!("post-retry-{retry_id}")))
                                .label(tx(cx, if is_comment { "RESEND_COMMENT" } else { "POST_NOW" }))
                                .on_click(cx.listener(move |page, _, window, cx| page.retry_post(retry_id.clone(), is_comment, unsure.clone(), window, cx))),
                        )
                    })
                    .child(
                        Button::new(SharedString::from(format!("post-del-{del_id}")))
                            .label(tx(cx, "DELETE"))
                            .on_click(cx.listener(move |page, _, window, cx| page.remove_post(del_id.clone(), window, cx))),
                    ),
            )
    }

    fn queue_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (muted, line, danger, warn) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.border, theme.danger, theme.warning)
        };
        // `listed()` of the web: "a, b" (、 in Chinese)
        let others = self.others.iter().cloned().reduce(|all, name| tx_with(cx, "LIST_NEXT", &[&all, &name]).to_string());
        let head = div()
            .flex()
            .gap_3()
            .pb_1()
            .border_b_1()
            .border_color(line)
            .text_xs()
            .text_color(muted)
            .child(div().w(px(130.)).flex_none().child(tx(cx, "POST_TIME")))
            .child(div().w(px(110.)).flex_none().child(tx(cx, "POSTING_DESTINATION")))
            .child(div().flex_1().min_w(px(160.)).child(tx(cx, "TITLE")))
            .child(div().w(px(150.)).flex_none().child(tx(cx, "STATUS")))
            .child(div().w(px(ACTIONS_W)).flex_none());
        let rows: Vec<_> = self.posts.iter().map(|p| self.queue_row(p, cx)).collect();
        let form = self.cbox.clone().map(|target| self.comment_box(&target, cx));
        self.card(cx, Some(tx(cx, "POSTING_SCHEDULE")))
            .children(others.map(|names| div().text_sm().text_color(warn).child(tx_with(cx, "OTHER_MACHINE_SAME_DATA", &[&names]))))
            .child(
                div().flex().child(
                    Button::new("post-add-existing")
                        .label(tx(cx, "ADD_EXISTING_POST"))
                        .on_click(cx.listener(|page, _, window, cx| page.open_box(None, window, cx))),
                ),
            )
            .children(form)
            .child(head)
            .children(self.action_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(self.load_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .when(rows.is_empty(), |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "NO_POSTS_YET"))))
            .children(rows)
            // the queue rows are jobs too: the same window opens the job history with one click (kit::goto)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(Button::new("post-open-history").link().label(tx(cx, "HISTORY")).on_click(|_, _, cx| kit::goto("HISTORY", cx))),
            )
    }
}

impl Render for PostPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        if kit::shown_again(&mut self.visit, cx) {
            self.start_init(cx);
        }
        self.start_polling(cx);
        self.sync_inputs(window, cx);
        self.ask_again(window, cx);
        div().flex().flex_col().gap_4().pb_6().child(self.form_card(cx)).child(self.queue_card(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_display_without_seconds_and_offset() {
        assert_eq!(fmt_time("2026-12-21T08:30:15+07:00"), "2026-12-21 08:30");
        assert_eq!(fmt_time(""), "");
    }

    #[test]
    fn a_stored_instant_is_read_back_in_utc_whatever_its_offset() {
        let at = Some((2026, 12, 21, 1, 30));
        assert_eq!(utc_parts("2026-12-21T01:30:00.000Z"), at, "toISOString() of the web");
        assert_eq!(utc_parts("2026-12-21T01:30:00+00:00"), at, "the same, as DateTimeOffset writes it back");
        assert_eq!(utc_parts("2026-12-21T08:30:00+07:00"), at, "scheduled here");
        assert_eq!(utc_parts("2026-12-21T08:30:15.1234567+07:00"), at);
        assert_eq!(utc_parts("2027-01-01T03:00:00+07:00"), Some((2026, 12, 31, 20, 0)), "back over the new year");
        assert_eq!(utc_parts("2026-02-28T23:00:00-05:00"), Some((2026, 3, 1, 4, 0)), "forward over a month end");
        assert_eq!(utc_parts("2026-12-21T08:30:00"), None, "no offset: shown as written");
        assert_eq!(utc_parts("21 giờ 30"), None);
        assert_eq!(local_time("2026-12-21T08:30:00"), "2026-12-21 08:30");
        // the machine's own zone: the UTC instant and the local one it was written in show the same
        let typed = publish_instant("2026-12-21T08:30").unwrap();
        assert_eq!(local_time(&typed), "2026-12-21 08:30");
        let (y, mo, d, h, mi) = utc_parts(&typed).unwrap();
        assert_eq!(local_time(&format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:00.000Z")), "2026-12-21 08:30", "a web post shows local time");
    }

    #[test]
    fn a_local_time_becomes_an_exact_instant() {
        assert_eq!(build_publish_at("2026-12-25T21:30", "+07:00").as_deref(), Some("2026-12-25T21:30:00+07:00"));
        assert_eq!(build_publish_at("  2026-12-25 21:30  ", "+07:00").as_deref(), Some("2026-12-25T21:30:00+07:00"));
        assert_eq!(build_publish_at("2026-12-25T21:30:45", "+07:00").as_deref(), Some("2026-12-25T21:30:45+07:00"));
        assert_eq!(build_publish_at("2026-13-25T21:30", "+07:00"), None, "month 13");
        assert_eq!(build_publish_at("2026-12-00T21:30", "+07:00"), None, "day 0");
        assert_eq!(build_publish_at("2026-12-25T24:00", "+07:00"), None, "hour 24");
        assert_eq!(build_publish_at("2026/12/25T21:30", "+07:00"), None, "a wrong separator");
        assert_eq!(build_publish_at("2026-12-25T21", "+07:00"), None, "minutes are not optional");
        assert_eq!(build_publish_at("", "+07:00"), None);
    }

    #[test]
    fn typed_words_are_refused_not_sliced() {
        assert_eq!(build_publish_at("21 giờ 30 ngày 25/12", "+07:00"), None);
        assert_eq!(build_publish_at("2026-12-25T21:30 tối", "+07:00"), None);
        assert_eq!(publish_instant("21 giờ 30 ngày 25/12"), None);
    }

    #[test]
    fn the_offset_comes_from_the_two_clocks_not_from_data() {
        assert_eq!(offset_minutes((2026, 12, 25, 21, 30), (2026, 12, 25, 14, 30)), 420);
        assert_eq!(offset_minutes((2026, 12, 26, 1, 0), (2026, 12, 25, 18, 0)), 420, "past midnight here, still yesterday in UTC");
        assert_eq!(offset_minutes((2026, 12, 31, 20, 0), (2027, 1, 1, 1, 0)), -300, "behind UTC across the new year");
        assert_eq!(offset_minutes((2026, 12, 26, 4, 0), (2026, 12, 25, 14, 0)), 840, "+14:00 exists");
        assert_eq!(offset_minutes((2026, 6, 1, 5, 45), (2026, 6, 1, 0, 0)), 345);

        let iso = publish_instant("2026-12-25 21:30").expect("a real local time");
        assert_eq!(iso.len(), 25, "{iso}");
        assert!(iso.starts_with("2026-12-25T21:30:00") && matches!(iso.as_bytes()[19], b'+' | b'-'), "{iso}");
        assert_eq!(publish_instant("2026-02-31T10:00"), None, "a day the month does not have");
        assert_eq!(publish_instant(""), None);
    }

    #[test]
    fn the_post_body_is_camel_case_and_drops_an_empty_time() {
        let body = post_body(&["youtube", "threads"], "ab12cd34ef56", r"C:\V\phim.mp4", "https://x/v.mp4", "Tiêu đề", "mô tả", "comment", "unlisted", true, false, Some("2026-12-25T21:30:00+07:00"));
        assert_eq!(body["platforms"].as_array().unwrap().len(), 2);
        assert_eq!(body["jobId"], "ab12cd34ef56");
        assert_eq!(body["localPath"], r"C:\V\phim.mp4");
        assert_eq!(body["videoUrl"], "https://x/v.mp4");
        assert_eq!(body["madeForKids"], json!(true));
        assert_eq!(body["synthetic"], json!(false));
        assert_eq!(body["privacy"], "unlisted");
        assert_eq!(body["publishAt"], "2026-12-25T21:30:00+07:00");

        let now = post_body(&["facebook"], "", "", "", "t", "", "", "public", false, true, None);
        assert!(now.get("publishAt").is_none(), "an immediate post sends no publishAt at all");
        assert_eq!(now["jobId"], "");
        assert!(now["madeForKids"].is_boolean());
    }

    #[test]
    fn videos_accounts_and_rows_follow_the_server_shapes() {
        let val = json!([{"id": "a1", "name": "phim.mp4", "created": "2026-12-20T09:00:00+07:00"}]);
        assert_eq!(parse_videos(&val), vec![("a1".into(), "phim.mp4".into(), "2026-12-20T09:00:00+07:00".into())]);
        assert_eq!(parse_videos(&json!({})), Vec::new());

        let accounts = json!({"youtube": true, "facebook": "Fan", "instagram": false, "threads": null});
        assert!(account_connected(&accounts, "youtube"));
        assert!(account_connected(&accounts, "facebook"));
        assert!(!account_connected(&accounts, "instagram"));
        assert!(!account_connected(&accounts, "threads"));
        assert!(!account_connected(&Value::Null, "youtube"));

        assert!(can_retry(&json!({"status": "error"})));
        assert!(can_retry(&json!({"status": "missed"})));
        assert!(can_retry(&json!({"status": "done", "commentStatus": "error"})));
        assert!(!can_retry(&json!({"status": "scheduled"})));
        assert!(!can_retry(&json!({"status": "done"})));
    }

    fn limits() -> Vec<Limit> {
        parse_limits(&json!({"platforms": [
            {"platform": "youtube", "hasTitle": true, "title": 100, "description": 5000, "bytes": true, "tags": 15},
            {"platform": "threads", "hasTitle": false, "title": 100, "description": 500, "bytes": false, "tags": 1, "wideBytes": true}
        ]}))
    }

    #[test]
    fn disclosure_is_added_once_and_refused_when_it_does_not_fit() {
        let (yt, th) = (&limits()[0], &limits()[1]);
        let (d, st) = with_disclosure(yt, "T", "Mua đi", "Có link tiếp thị.");
        assert_eq!((d.as_str(), st), ("Mua đi\n\nCó link tiếp thị. #ad", Disclosure::Added));
        assert_eq!(with_disclosure(yt, "T", &d, "có  LINK tiếp thị.").1, Disclosure::Already);
        assert_eq!(with_disclosure(yt, "T", "x", " ").1, Disclosure::None);
        // threads keeps one tag: a text that has one gets the line without #ad
        assert_eq!(with_disclosure(th, "T", "#a x", "Line").0, "#a x\n\nLine");
        let long = "a".repeat(495);
        assert_eq!(with_disclosure(th, "", &long, "Line that is too long").1, Disclosure::NoFit);
        // an emoji counts 4 on Threads, its UTF-8 bytes on YouTube
        assert_eq!(text_size("😀", th), 4);
        assert_eq!(text_size("é", yt), 2);
        assert_eq!(hashtag_count("#a #b c#d ＃e"), 3);
    }

    #[test]
    fn texts_per_platform_group_and_refuse_like_the_web() {
        let own: [String; 4] = Default::default();
        let tpl = parse_templates(&json!([{"name": "s", "template": "https://shp.ee/x?u={url_enc}"}]));
        let made = vec!["https://aff.example/1".to_string()];
        // no affiliate link: one group, the text as typed
        let g = platform_texts(&["youtube", "threads"], &limits(), "T", "D", "", &own, &made, &tpl, "L").unwrap();
        assert_eq!(g, vec![("D".to_string(), vec!["youtube", "threads"])]);
        // a link the page inserted, in the comment: the line is added; equal texts share one request
        let g = platform_texts(&["youtube", "threads"], &limits(), "T", "D", "👉 https://aff.example/1", &own, &made, &tpl, "L").unwrap();
        assert_eq!(g, vec![("D\n\nL #ad".to_string(), vec!["youtube", "threads"])]);
        // a description already holding a tag: Threads (one tag) gets the line without #ad, so two requests
        let g = platform_texts(&["youtube", "threads"], &limits(), "T", "#x D", "https://aff.example/1", &own, &made, &tpl, "L").unwrap();
        assert_eq!(g, vec![("#x D\n\nL #ad".to_string(), vec!["youtube"]), ("#x D\n\nL".to_string(), vec!["threads"])]);
        // a template link in the description counts too
        assert!(has_affiliate(&["buy https://shp.ee/x?u=abc"], &[], &tpl));
        assert_eq!(platform_texts(&["threads"], &limits(), "", &"a".repeat(501), "", &own, &made, &tpl, "L"), Err(("TEXT_TOO_LONG_FOR_PLATFORM", "threads")));
        assert_eq!(
            platform_texts(&["threads"], &limits(), "", &"a".repeat(495), "https://aff.example/1", &own, &made, &tpl, "Line too long"),
            Err(("DISCLOSURE_DOES_NOT_FIT", "threads"))
        );
        // without the table the text goes as typed
        assert!(platform_texts(&["threads"], &[], "", &"a".repeat(900), "", &own, &made, &tpl, "L").is_ok());
    }

    #[test]
    fn one_request_carries_every_platforms_texts_and_again_only_after_a_double() {
        let groups = vec![("long text".to_string(), vec!["youtube", "facebook"]), ("short".to_string(), vec!["threads"])];
        let mut body = post_body(&["youtube", "facebook", "threads"], "j1", "", "", "Title", "long text", "hi", "public", false, false, None);
        body["descriptions"] = descriptions_map(&groups);
        body["comments"] = comments_map(&["youtube", "facebook", "threads"], &["".into(), "fb only".into(), "".into(), "".into()]);
        assert_eq!(body["platforms"], json!(["youtube", "facebook", "threads"]));
        assert_eq!(body["descriptions"], json!({ "youtube": "long text", "facebook": "long text", "threads": "short" }));
        assert_eq!(body["comments"], json!({ "youtube": "", "facebook": "fb only", "threads": "" }));
        assert!(body.get("again").is_none(), "a first send never says again");
        assert!(again_body(&body, Some("TITLE_1_100_CHARACTERS_NO")).is_none());
        assert!(again_body(&body, None).is_none());
        let again = again_body(&body, Some("POST_ALREADY_SCHEDULED")).expect("a double may be sent again after the yes");
        assert_eq!((&again["again"], &again["descriptions"]), (&json!(true), &body["descriptions"]));
        assert!(again_body(&again, Some("POST_ALREADY_SCHEDULED")).is_none(), "never asked twice for the same body");
    }

    #[test]
    fn a_comment_says_sure_only_with_the_yes_and_the_tries_shown() {
        assert_eq!(comment_query(false, Some(3)), "");
        assert_eq!(comment_query(true, Some(3)), "?sure=true&seen=3");
        assert_eq!(comment_query(true, None), "?sure=true", "a post added by its link: no tries shown");
    }

    #[test]
    fn unsure_posts_need_the_extra_yes() {
        assert!(is_unsure(&json!({"status": "error", "errorCode": "PUBLISH_RESULT_UNKNOWN_CHECK_PAGE"})));
        assert!(is_unsure(&json!({"status": "error", "errorCode": "APP_CLOSED_WHILE_POSTING_CHECK_PAGE"})));
        assert!(!is_unsure(&json!({"status": "error", "errorCode": "OTHER"})));
        assert!(!is_unsure(&json!({"status": "error"})));
        // a published video whose comment may be online already: the comment retry asks too
        assert!(is_unsure(&json!({"status": "done", "commentStatus": "error", "errorCode": "APP_CLOSED_WHILE_POSTING_CHECK_PAGE"})));
        assert!(!is_unsure(&json!({"status": "done", "commentStatus": "error", "errorCode": "OTHER"})));
        assert!(!is_unsure(&json!({"status": "missed", "errorCode": "PUBLISH_RESULT_UNKNOWN_CHECK_PAGE"})));
        assert_eq!(retry_query(Some(3)), "?sure=true&seen=3");
    }

    #[test]
    fn a_send_again_question_has_cancel_first_and_only_the_second_button_sends() {
        assert_eq!(resend_buttons("Gửi lại", "Huỷ"), (["Huỷ", "Gửi lại"], 1));
    }

    #[test]
    fn the_may_be_online_question_belongs_to_one_target() {
        let link = comment_target(&None, "facebook", " https://fb.com/p/1 ");
        assert_eq!(link, comment_target(&None, "facebook", "https://fb.com/p/1"));
        assert_ne!(link, comment_target(&None, "facebook", "https://fb.com/p/2"), "another link: a new comment");
        assert_ne!(link, comment_target(&None, "threads", "https://fb.com/p/1"));
        assert_ne!(comment_target(&Some(json!({"id": "a"})), "", ""), comment_target(&Some(json!({"id": "b"})), "", ""));
        assert_eq!(retry_query(None), "");
        assert_eq!(platform_label("facebook"), "Facebook Page");
        assert_eq!(platform_label("mystery"), "mystery");

        assert!(can_comment(&json!({"status": "done", "remoteId": "abc"})));
        assert_eq!(risk_code(&json!({"sessionRisk": "reconnect"})), Some("SESSION_RISK_RECONNECT"));
        assert_eq!(risk_code(&json!({"sessionRisk": "expires"})), Some("SESSION_RISK_EXPIRES"));
        assert_eq!(risk_code(&json!({"sessionRisk": null})), None);
        assert_eq!(risk_code(&json!({})), None);
        assert!(!can_comment(&json!({"status": "done"})), "no platform id, nothing to comment under");
        assert!(!can_comment(&json!({"status": "scheduled", "remoteId": "abc"})));
    }

    #[test]
    fn the_default_comment_fills_only_an_empty_box_and_only_once() {
        assert_eq!(seed_comment("", "", "👉 link").as_deref(), Some("👉 link"), "first read");
        assert_eq!(seed_comment("  ", "👉 link", "👉 link"), None, "a box the user cleared stays empty");
        assert_eq!(seed_comment("", "old", "new").as_deref(), Some("new"), "a default saved elsewhere meanwhile");
        assert_eq!(seed_comment("typed", "", "new"), None, "typed text is never replaced");
        assert_eq!(seed_comment("", "old", ""), None);
    }

    #[test]
    fn per_platform_comments_go_only_for_ticked_platforms() {
        let own = ["yt".to_string(), String::new(), String::new(), "th".to_string()];
        assert_eq!(comments_map(&["youtube", "facebook"], &own), json!({"youtube": "yt", "facebook": ""}));
        assert_eq!(comments_map(&[], &own), json!({}));
    }

    #[test]
    fn saving_defaults_writes_only_the_platform_texts_changed_here_over_the_fresh_ones() {
        let seen = ["yt".to_string(), String::new(), "ig".to_string(), String::new()];
        let own = ["yt2".to_string(), String::new(), String::new(), String::new()];
        // the Affiliate page saved a Facebook and a Threads text meanwhile
        let fresh = json!({"comment": "cũ", "platforms": {"youtube": "yt", "facebook": "fb", "instagram": "ig", "threads": "th"}});
        assert_eq!(
            defaults_body(&fresh, "chung", &own, &seen),
            json!({"comment": "chung", "platforms": {"youtube": "yt2", "facebook": "fb", "threads": "th"}}),
            "youtube edited, instagram cleared here; facebook and threads kept as saved"
        );
        assert_eq!(defaults_body(&json!(null), "c", &own, &seen), json!({"comment": "c", "platforms": {"youtube": "yt2"}}));
    }
}
