//! One question to an outside (or local) language model: Anthropic, or any OpenAI-compatible server.
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::LazyLock;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// [name, address, model used when none is chosen]; the Python pipeline reads the same file
pub const PROVIDERS_JSON: &str = include_str!("../../../arikobot/providers.json");

pub static PROVIDERS: LazyLock<Vec<[String; 3]>> = LazyLock::new(|| serde_json::from_str(PROVIDERS_JSON).expect("providers.json"));

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Request {
    pub provider: String,
    pub url: Option<String>,
    pub model: Option<String>,
    pub key: Option<String>,
    pub prompt: String,
    /// 0 = the provider's usual limit
    pub max_tokens: u32,
    /// the system proxy for this address, as the caller's platform reports it
    pub proxy: Option<String>,
    /// pictures sent with the prompt, each a `data:image/<png|jpeg|webp|gif>;base64,...` URI (vision models only)
    pub images: Vec<String>,
}

pub const BAD_IMAGE: &str = "Ảnh gửi cho AI không hợp lệ";

/// `(media type, base64 data)` of a picture URI; anything else is refused, so no file path or remote address is ever sent.
fn image(uri: &str) -> Option<(&str, &str)> {
    let (media, data) = uri.strip_prefix("data:")?.split_once(";base64,")?;
    let ok = matches!(media, "image/png" | "image/jpeg" | "image/webp" | "image/gif")
        && !data.is_empty()
        && data.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=');
    ok.then_some((media, data))
}

/// The message content: the prompt alone, or the pictures in order and then the prompt, in the vendor's shape.
fn content(r: &Request, anthropic: bool) -> Result<Value, String> {
    if r.images.is_empty() {
        return Ok(json!(r.prompt));
    }
    let mut parts = Vec::with_capacity(r.images.len() + 1);
    for uri in &r.images {
        let (media, data) = image(uri).ok_or(BAD_IMAGE)?;
        parts.push(if anthropic {
            json!({ "type": "image", "source": { "type": "base64", "media_type": media, "data": data } })
        } else {
            json!({ "type": "image_url", "image_url": { "url": uri } })
        });
    }
    parts.push(json!({ "type": "text", "text": r.prompt }));
    Ok(Value::Array(parts))
}

/// A key is only ever sent over https, or to a model on this machine.
pub fn allowed(url: &str) -> bool {
    crate::input::is_ai_url(url)
}

/// The address and the body to post. A name that is not in the table is refused: guessing a vendor would hand it another vendor's key.
pub fn build(r: &Request) -> Result<(String, Value), String> {
    let [_, address, default_model] = PROVIDERS.iter().find(|p| p[0] == r.provider).ok_or("Nhà cung cấp AI không hợp lệ")?;
    let chosen = |v: &Option<String>, other: &str| v.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(other).to_string();
    let base = chosen(&r.url, address).trim_end_matches('/').to_string();
    let anthropic = r.provider == "anthropic";
    let message = content(r, anthropic)?;
    let mut body = json!({ "model": chosen(&r.model, default_model), "messages": [{ "role": "user", "content": message }] });
    if anthropic {
        body["max_tokens"] = json!(if r.max_tokens > 0 { r.max_tokens } else { 1500 });
    } else if r.max_tokens > 0 {
        // OpenAI itself renamed the field; local servers still read the old one
        let field = if base.starts_with("https://api.openai.com") { "max_completion_tokens" } else { "max_tokens" };
        body[field] = json!(r.max_tokens);
    }
    // Gemini counts its thinking as output: keep it short, or a small reply limit is used up before any answer
    if r.provider == "gemini" {
        body["reasoning_effort"] = json!("low");
    }
    Ok((base + if anthropic { "/v1/messages" } else { "/chat/completions" }, body))
}

/// Text and tokens of a reply. A server that reports no usage is counted by length, so limits still hold.
pub fn read(provider: &str, prompt: &str, j: &Value) -> Option<Value> {
    let anthropic = provider == "anthropic";
    let at = if anthropic { "/content/0/text" } else { "/choices/0/message/content" };
    let found = j.pointer(at)?;
    let text = if found.is_null() { "" } else { found.as_str()? }.trim();
    let count = |field: &str, s: &str| j["usage"][field].as_i64().unwrap_or(s.encode_utf16().count() as i64 / 3 + 1);
    let (input, output) = if anthropic { ("input_tokens", "output_tokens") } else { ("prompt_tokens", "completion_tokens") };
    Some(json!({ "text": text, "input": count(input, prompt), "output": count(output, text) }))
}

/// A failure in words, and for the sentences that carry a value: the language code and its values, so the caller can say it in the user's language.
struct Failure(String, Option<(&'static str, Vec<String>)>);

impl From<String> for Failure {
    fn from(error: String) -> Self {
        Failure(error, None)
    }
}

impl From<&str> for Failure {
    fn from(error: &str) -> Self {
        Failure(error.into(), None)
    }
}

/// A sentence without values, with its language code.
fn coded(error: String, code: &'static str) -> Failure {
    Failure(error, Some((code, Vec::new())))
}

/// The sentence without the key, nor a word that shares its start or end (some vendors echo part of a wrong key).
/// Same rule as Python's ai_engines.scrub; done before any cut, so no fragment of the key survives.
fn scrub(text: &str, key: &str) -> String {
    let key = key.trim();
    let n = key.chars().count();
    if n < 4 {
        return text.into();
    }
    let text = text.replace(key, "***");
    if n < 12 {
        return text;
    }
    let head: String = key.chars().take(6).collect();
    let tail: String = key.chars().skip(n - 6).collect();
    text.split(' ').map(|w| if w.contains(&head) || w.contains(&tail) { "***" } else { w }).collect::<Vec<_>>().join(" ")
}

/// What the server said when it refused ("model not found", "quota exceeded" and "invalid key" must not look alike).
fn refused(code: u16, said: Option<&str>, key: &str) -> Failure {
    match said {
        Some(s) => {
            let s: String = scrub(s, key).chars().take(200).collect();
            Failure(format!("Máy chủ trả {code}: {s}"), Some(("SERVER_RETURNED_3", vec![code.to_string(), s])))
        }
        None => Failure(format!("Máy chủ trả {code}"), Some(("SERVER_RETURNED", vec![code.to_string()]))),
    }
}

fn ask(r: &Request) -> Result<Value, Failure> {
    // build refuses only an unknown provider
    let (url, body) = build(r).map_err(|e| {
        let code = if e == BAD_IMAGE { "AI_IMAGE_INVALID" } else { "INVALID_AI_PROVIDER" };
        coded(e, code)
    })?;
    if !allowed(&url) {
        return Err(coded("Địa chỉ AI phải là https (hoặc máy này).".into(), "AI_ADDRESS_MUST_HTTPS_COMPUTER"));
    }
    // a model on this machine: a proxy elsewhere cannot reach it, and would be shown the text and the key
    let local = url.parse::<ureq::http::Uri>().is_ok_and(|u| u.host().is_some_and(crate::input::is_loopback));
    let proxy = match r.proxy.as_deref().filter(|p| !p.is_empty() && !local) {
        Some(p) => Some(ureq::Proxy::new(p).map_err(|e| e.to_string())?),
        None => None,
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(180)))
        .max_redirects(0) // a redirect could carry the key to another host
        .http_status_as_error(false)
        .proxy(proxy)
        // the certificates Windows trusts, including a company's inspecting proxy
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into();
    let key = r.key.as_deref().unwrap_or("").trim();
    let request = if r.provider == "anthropic" {
        agent.post(&url).header("x-api-key", key).header("anthropic-version", "2023-06-01")
    } else {
        agent.post(&url).header("authorization", format!("Bearer {key}"))
    };
    let mut reply = request.send_json(&body).map_err(|e| e.to_string())?;
    if !reply.status().is_success() {
        let code = reply.status().as_u16();
        let said = reply.body_mut().read_json::<Value>().ok();
        return Err(refused(code, said.as_ref().and_then(|j| j.pointer("/error/message")?.as_str()), key));
    }
    let j: Value = reply.body_mut().read_json().map_err(|e| e.to_string())?;
    read(&r.provider, &r.prompt, &j).ok_or_else(|| coded("AI trả lời không đúng định dạng".into(), "AI_REPLY_WRONG_FORMAT"))
}

/// `{provider, url?, model?, key?, prompt, maxTokens?, proxy?}` -> `{text, input, output}` or `{error, code?, args?}`.
pub fn handle(request: &str) -> String {
    let result = serde_json::from_str::<Request>(request).map_err(|e| Failure::from(e.to_string())).and_then(|r| ask(&r));
    result
        .unwrap_or_else(|Failure(error, coded)| match coded {
            Some((code, args)) => json!({ "error": error, "code": code, "args": args }),
            None => json!({ "error": error }),
        })
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(provider: &str, max_tokens: u32) -> Request {
        Request { provider: provider.into(), prompt: "hi".into(), max_tokens, ..Default::default() }
    }

    #[test]
    fn each_provider_gets_its_address_and_fields() {
        let (url, body) = build(&request("anthropic", 0)).unwrap();
        assert_eq!(url, "https://api.anthropic.com/v1/messages");
        assert_eq!(body["max_tokens"], 1500);
        let (url, body) = build(&request("openai", 9)).unwrap();
        assert_eq!(url, "https://api.openai.com/v1/chat/completions");
        assert_eq!(body["max_completion_tokens"], 9);
        let (_, body) = build(&request("gemini", 9)).unwrap();
        assert_eq!((&body["max_tokens"], &body["reasoning_effort"]), (&json!(9), &json!("low")));
    }

    #[test]
    fn pictures_go_before_the_prompt_in_each_vendor_shape() {
        let png = "data:image/png;base64,iVBORw0KGgo=";
        let mut r = request("openai", 0);
        r.images = vec![png.into(), "data:image/jpeg;base64,/9j/4A==".into()];
        let (_, body) = build(&r).unwrap();
        assert_eq!(
            body["messages"][0]["content"],
            json!([
                { "type": "image_url", "image_url": { "url": png } },
                { "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,/9j/4A==" } },
                { "type": "text", "text": "hi" }
            ])
        );
        r.provider = "anthropic".into();
        r.images.truncate(1);
        let (_, body) = build(&r).unwrap();
        assert_eq!(
            body["messages"][0]["content"],
            json!([
                { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo=" } },
                { "type": "text", "text": "hi" }
            ])
        );
        // no pictures: the content stays a plain string, as every text-only server expects
        assert_eq!(build(&request("qwen", 0)).unwrap().1["messages"][0]["content"], json!("hi"));
    }

    #[test]
    fn only_inline_pictures_are_sent() {
        for bad in ["https://x.example/a.png", "file:///c:/a.png", "data:text/html;base64,PGI+", "data:image/png;base64,", "data:image/png;base64,a b", "data:image/svg+xml;base64,PHN2Zz4="] {
            let got: Value = serde_json::from_str(&handle(&json!({ "provider": "openai", "prompt": "hi", "images": [bad] }).to_string())).unwrap();
            assert_eq!(got["code"], json!("AI_IMAGE_INVALID"), "{bad}");
        }
    }

    #[test]
    fn a_key_only_travels_encrypted_or_stays_here() {
        for good in ["https://x.example/v1", "http://localhost:11434/v1", "http://127.0.0.1:1"] {
            assert!(allowed(good), "{good}");
        }
        for bad in ["http://example.com", "http://localhost.example.com", "http://localhost@example.com", "file:///c:/x", "ftp://localhost"] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn an_unknown_provider_is_refused_not_sent_to_another_vendor() {
        for request in [r#"{"provider":"claude","prompt":"hi","key":"k"}"#, r#"{"provider":"","url":"http://localhost:1","prompt":"hi"}"#] {
            assert_eq!(handle(request), r#"{"args":[],"code":"INVALID_AI_PROVIDER","error":"Nhà cung cấp AI không hợp lệ"}"#);
        }
    }

    #[test]
    fn a_key_for_a_plain_http_address_is_refused_with_a_code() {
        let got: Value = serde_json::from_str(&handle(r#"{"provider":"openai","url":"http://example.com/v1","prompt":"hi"}"#)).unwrap();
        assert_eq!((&got["code"], &got["args"]), (&json!("AI_ADDRESS_MUST_HTTPS_COMPUTER"), &json!([])));
    }

    #[test]
    fn what_the_server_said_carries_a_code_for_every_language() {
        let Failure(text, coded) = refused(429, Some("quota"), "");
        assert_eq!((text.as_str(), coded), ("Máy chủ trả 429: quota", Some(("SERVER_RETURNED_3", vec!["429".to_string(), "quota".to_string()]))));
        let Failure(text, coded) = refused(500, None, "");
        assert_eq!((text.as_str(), coded), ("Máy chủ trả 500", Some(("SERVER_RETURNED", vec!["500".to_string()]))));
    }

    #[test]
    fn the_key_is_scrubbed_before_the_sentence_is_cut() {
        let key = "sk-proj-ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        // the key straddles the 200-character cut: cutting first would leave "sk-proj-ABCDE..." in the text
        let said = format!("{} Incorrect API key provided: {key}. Echoed: sk-proj-ABC...6789.", "x".repeat(150));
        let Failure(text, coded) = refused(401, Some(&said), key);
        let (_, args) = coded.unwrap();
        for out in [&text, &args[1]] {
            assert!(!out.contains("sk-proj") && !out.contains("6789"), "{out}");
        }
        assert!(text.contains("key provided: ***"), "{text}");
        // a short or missing key leaves the sentence as it is
        assert_eq!(scrub("bad key abc", "abc"), "bad key abc");
    }

    #[test]
    fn tokens_are_counted_when_the_server_does_not() {
        let got = read("openai", "abcdef", &json!({ "choices": [{ "message": { "content": " ok " } }] })).unwrap();
        assert_eq!(got, json!({ "text": "ok", "input": 3, "output": 1 }));
        assert!(read("anthropic", "p", &json!({ "choices": [] })).is_none());
    }
}
