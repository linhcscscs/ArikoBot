//! Preference and file-picker helpers that pages copy verbatim.
use gpui::{Context, PathPromptOptions};
use serde_json::Value;
use std::path::PathBuf;

/// Writes one preference key (`PUT /api/prefs` with `{"values": {key: value}}`), in the preference lane.
pub fn put_pref<T: 'static>(
    cx: &mut Context<T>,
    key: &str,
    value: String,
    done: impl FnOnce(&mut T, Result<Value, String>, &mut Context<T>) + 'static,
) {
    super::request(cx, super::Method::Put(serde_json::json!({ "values": { key: value } })), "/api/prefs", done);
}

/// Opens the OS file picker and hands the chosen path to `done`.
/// The common pattern: prompt → await → pick first path → update page.
pub fn pick_file<T: 'static>(
    cx: &mut Context<T>,
    done: impl FnOnce(&mut T, &mut Context<T>, PathBuf) + 'static,
) {
    pick_file_checked(cx, done, |_, _, _| {});
}

/// Like [`pick_file`], but a picker error reaches `failed` as its message (the voice page shows it in its error
/// line); cancelling or a cancelled prompt still does nothing.
pub fn pick_file_checked<T: 'static>(
    cx: &mut Context<T>,
    done: impl FnOnce(&mut T, &mut Context<T>, PathBuf) + 'static,
    failed: impl FnOnce(&mut T, &mut Context<T>, String) + 'static,
) {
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
                    done(page, cx, path);
                    cx.notify();
                })
                .ok();
            }
        }
        Ok(Err(err)) => {
            this.update(cx, |page, cx| {
                failed(page, cx, err.to_string());
                cx.notify();
            })
            .ok();
        }
        Ok(Ok(None)) | Err(_) => {}
    })
    .detach();
}