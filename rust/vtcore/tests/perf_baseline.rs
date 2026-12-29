//! Rough timing baseline for the shared Rust core (CLAUDE.md: measure before porting a module).
//! Runs under `cargo test --release`, prints each workload's time, and only asserts very wide
//! ceilings (about 10x the measured values on the author's machine) so CI cannot go flaky while
//! a gross regression still fails. No benchmark crates: the toolchain is stable GNU.

use std::time::{Duration, Instant};
use vtcore::{ai, cluster, input};

fn check(label: &str, took: Duration, ceiling: Duration) {
    println!("perf_baseline {label}: {:.3} ms (ceiling {:.0} ms)", took.as_secs_f64() * 1e3, ceiling.as_secs_f64() * 1e3);
    assert!(took < ceiling, "{label} took {took:?}, over the {ceiling:?} baseline ceiling");
}

#[test]
fn perf_baseline() {
    // ---- input checks: thousands of calls on a fixed mixed set ----
    let urls = ["https://api.openai.com/v1", "http://localhost:11434/v1", "http://example.com", "file:///c:/x", "https://user@example.com/v1"];
    let names = ["../../ch1/001.png", "lời chào.wav", "CON.png", "a*b?c.toolongext", "page (1).jpg"];
    let png = {
        let mut b = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&900u32.to_be_bytes());
        b.extend_from_slice(&300u32.to_be_bytes());
        b.extend_from_slice(&[8, 2, 0, 0, 0]);
        b
    };
    let starts = Instant::now();
    let mut black = 0usize;
    for i in 0..20_000 {
        black += usize::from(input::is_ai_url(urls[i % urls.len()]));
    }
    check("is_ai_url x20000", starts.elapsed(), Duration::from_millis(100));
    assert_eq!(black, 8_000); // 2 of the 5 fixed URLs are allowed, and 20000 % 5 == 0

    let starts = Instant::now();
    for i in 0..20_000 {
        let n = names[i % names.len()];
        std::hint::black_box(input::safe_name(n, i % 2 == 0));
        std::hint::black_box(input::safe_filename(n, i % 2 == 0));
    }
    check("safe_name+safe_filename x20000", starts.elapsed(), Duration::from_millis(300));

    let starts = Instant::now();
    for i in 0..20_000 {
        std::hint::black_box(input::image_format(&png, 0));
        std::hint::black_box(input::is_image(&png, ".png", 0));
        std::hint::black_box(input::media_format(b"\0\0\0\x18ftypmp42\0\0\0\0", if i % 2 == 0 { ".mp4" } else { ".mkv" }));
    }
    check("image/media format x20000", starts.elapsed(), Duration::from_millis(100));

    // ---- clustering: a small fixed voice-print workload ----
    let (n, dim, k) = (200usize, 32usize, 10usize);
    let data: Vec<f64> = (0..n * dim).map(|i| ((i * 1103515245 + 12345) % 1000) as f64 / 1000.0 + 0.001).collect();
    let starts = Instant::now();
    let groups = cluster::average_linkage(&data, dim, k);
    check("average_linkage n=200 dim=32 k=10", starts.elapsed(), Duration::from_millis(150));
    assert_eq!(groups.len(), n);
    assert!(groups.iter().all(|&g| g >= 1 && g <= k as i32));

    // ---- AI request building, offline (no network) ----
    let req = ai::Request { provider: "openai".into(), prompt: "xin chào ".repeat(50), max_tokens: 512, ..Default::default() };
    let starts = Instant::now();
    for i in 0..5_000 {
        let r = ai::Request { max_tokens: if i % 3 == 0 { 0 } else { 512 }, ..clone_req(&req) };
        let (url, body) = ai::build(&r).unwrap();
        std::hint::black_box(&url);
        std::hint::black_box(&body);
        std::hint::black_box(ai::read("openai", "abcdef", &body).is_none());
    }
    check("ai::build+read x5000", starts.elapsed(), Duration::from_millis(200));
}

fn clone_req(r: &ai::Request) -> ai::Request {
    ai::Request {
        provider: r.provider.clone(),
        url: r.url.clone(),
        model: r.model.clone(),
        key: r.key.clone(),
        prompt: r.prompt.clone(),
        max_tokens: r.max_tokens,
        proxy: r.proxy.clone(),
        images: r.images.clone(),
    }
}
