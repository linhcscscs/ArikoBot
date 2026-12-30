//! Helpers every job-producing page repeats for polling and error display.
use gpui::App;
use serde_json::Value;

/// The server's error sentence for a job, in the chosen language, or `None` when the job carries no error.
pub fn job_error_text(job: &Value, cx: &App) -> Option<String> {
    let msg = super::from_server(
        cx,
        job["errorCode"].as_str(),
        job["errorArgs"].as_array().map(Vec::as_slice),
        job["error"].as_str().unwrap_or_default(),
    );
    (!msg.is_empty()).then(|| msg.to_string())
}

/// The error a job page shows: the server's sentence, or the generic `ERROR_2` when the server gave none.
pub fn job_error(job: &Value, cx: &App) -> Option<String> {
    job_error_text(job, cx).or_else(|| Some(super::tx(cx, "ERROR_2").to_string()))
}

/// Whether the job is still working (`queued` or `running`).
pub fn job_live(job: &Value) -> bool {
    matches!(super::text(job, "status").as_ref(), "queued" | "running")
}
