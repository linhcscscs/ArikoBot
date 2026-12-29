//! Imported voices and the shared content model, kept under %APPDATA%\VoiceMod.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};

/// ContentVec (MIT), pinned to one revision so the file can never change under us.
const CONTENT_URL: &str = "https://huggingface.co/NaruseMioShirakana/MoeSS-SUBModel/resolve/3ff2e37e161ebcb3c4711e7ec870472342260842/vec-768-layer-12.onnx";
/// Its SHA-256 as the repository publishes it (the LFS object id at that revision, 377 655 729 bytes).
const CONTENT_SHA256: &str = "b3886e7dff1495cda514f94f4680a7b1261e05d6929f5c764cdb17934b413c2a";

pub fn root() -> PathBuf {
    std::env::var_os("APPDATA")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("VoiceMod")
}

pub fn content_model() -> PathBuf {
    root().join("models").join("contentvec.onnx")
}

fn voices_dir() -> PathBuf {
    root().join("voices")
}

/// (name, path) of every imported voice.
pub fn voices() -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(voices_dir()) else {
        return Vec::new();
    };
    let mut found: Vec<_> = entries
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("onnx"))
        })
        .filter_map(|p| Some((p.file_stem()?.to_string_lossy().into_owned(), p)))
        .collect();
    found.sort();
    found
}

/// Checks a voice file and copies it into the library. Returns its name.
pub fn import(source: &Path) -> Result<String, String> {
    if source
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("pth"))
    {
        return Err(
            "File .pth chưa dùng được: hãy xuất sang .onnx (tab \"Export ONNX\" của RVC WebUI)."
                .into(),
        );
    }
    super::open_voice(source)?;
    let name = source
        .file_stem()
        .ok_or("Tên file không hợp lệ.")?
        .to_string_lossy()
        .into_owned();
    copy_into(source, &voices_dir(), &name)?;
    Ok(name)
}

/// Copies a voice file into `dir` as `<name>.onnx`, which appears only once the copy is whole.
fn copy_into(source: &Path, dir: &Path, name: &str) -> Result<(), String> {
    let target = dir.join(format!("{name}.onnx"));
    if target.exists() {
        return Err(format!(
            "Đã có giọng tên \"{name}\". Đổi tên file rồi nhập lại."
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Không tạo được thư mục: {e}"))?;
    // under a name the list skips until it is whole: a copy cut short must not pass for the voice
    let part = dir.join(format!("{name}.onnx.part"));
    let copied = std::fs::copy(source, &part).and_then(|_| std::fs::rename(&part, &target));
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&part);
        return Err(format!("Không chép được file: {e}"));
    }
    Ok(())
}

pub struct Download {
    curl: Child,
    /// Checks the finished file away from the request loop (a few seconds for 377 MB).
    check: Option<std::thread::JoinHandle<bool>>,
}

impl Download {
    /// Starts fetching the content model with the curl that ships with Windows.
    pub fn start() -> Result<Self, String> {
        Self::start_with("curl.exe", &content_model().with_extension("part"))
    }

    fn start_with(curl: &str, part: &Path) -> Result<Self, String> {
        if let Some(dir) = part.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Không tạo được thư mục: {e}"))?;
        }
        let mut cmd = Command::new(curl);
        // a dead connection ends the download (under 1 kB/s for 30 s), or "download" would stay busy until a restart
        cmd.args(["--location", "--fail", "--silent", "--speed-limit", "1024", "--speed-time", "30"])
            .args(["--proto", "=https", "--proto-redir", "=https", "--output"])
            .arg(part)
            .arg(CONTENT_URL);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
        cmd.stdout(std::process::Stdio::null()); // ours carries the replies to the app
        let curl = cmd
            .spawn()
            .map_err(|e| format!("Không chạy được curl.exe để tải model nền: {e}"))?;
        Ok(Download { curl, check: None })
    }

    pub fn progress_mb(&self) -> u64 {
        std::fs::metadata(content_model().with_extension("part")).map_or(0, |m| m.len() / 1_000_000)
    }

    /// `None` while still running (fetching, then checking).
    pub fn finished(&mut self) -> Option<Result<(), String>> {
        if self.check.is_none() {
            match self.curl.try_wait() {
                Ok(None) => return None,
                Ok(Some(s)) if s.success() => {
                    let part = content_model().with_extension("part");
                    self.check = Some(std::thread::spawn(move || {
                        install_if_pinned(&part, &content_model(), CONTENT_SHA256)
                    }));
                }
                _ => return Some(Err(DOWNLOAD_FAILED.into())),
            }
        }
        if !self.check.as_ref()?.is_finished() {
            return None;
        }
        // other bytes than the pinned file (cut short, altered on the way): deleted, the next try fetches it again
        let installed = self.check.take()?.join().unwrap_or(false);
        Some(if installed { Ok(()) } else { Err(DOWNLOAD_FAILED.into()) })
    }
}

const DOWNLOAD_FAILED: &str = "Tải model nền thất bại. Kiểm tra mạng rồi thử lại.";

/// Moves `part` to `target` only when its SHA-256 is `want`; otherwise deletes it.
fn install_if_pinned(part: &Path, target: &Path, want: &str) -> bool {
    if sha256_file(part).is_ok_and(|got| got == want) && std::fs::rename(part, target).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(part);
    false
}

impl Drop for Download {
    fn drop(&mut self) {
        let _ = self.curl.kill();
    }
}

/// SHA-256 (FIPS 180-4) of a file, lowercase hex. Written here so the crate needs no hashing dependency.
fn sha256_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::default();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(hasher.hex());
        }
        hasher.update(&buf[..n]);
    }
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    filled: usize,
    length: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Sha256 {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            block: [0; 64],
            filled: 0,
            length: 0,
        }
    }
}

impl Sha256 {
    fn update(&mut self, mut data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        while !data.is_empty() {
            let take = (64 - self.filled).min(data.len());
            self.block[self.filled..self.filled + take].copy_from_slice(&data[..take]);
            self.filled += take;
            data = &data[take..];
            if self.filled == 64 {
                self.compress();
                self.filled = 0;
            }
        }
    }

    fn compress(&mut self) {
        let mut w = [0u32; 64];
        for (i, word) in self.block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            (h, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(t2));
        }
        for (s, v) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }

    fn hex(mut self) -> String {
        let bits = self.length.wrapping_mul(8);
        self.update(&[0x80]);
        while self.filled != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        self.state.iter().map(|v| format!("{v:08x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(data: &[u8]) -> String {
        let mut h = Sha256::default();
        h.update(data);
        h.hex()
    }

    #[test]
    fn sha256_matches_the_standard_vectors() {
        assert_eq!(hash(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hash(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            hash(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), // padding spills into a second block
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        let mut h = Sha256::default();
        for _ in 0..1000 {
            h.update(&[b'a'; 1000]); // a million 'a', in pieces that cross block edges
        }
        assert_eq!(h.hex(), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    /// Copies VT_COPY_SRC into VT_COPY_DIR: the process that `a_copy_cut_short` kills half-way.
    #[test]
    #[ignore]
    fn copy_child() {
        if let (Some(src), Some(dir)) = (std::env::var_os("VT_COPY_SRC"), std::env::var_os("VT_COPY_DIR")) {
            let _ = copy_into(Path::new(&src), Path::new(&dir), "v");
        }
    }

    fn same_bytes(a: &Path, b: &Path) -> bool {
        use std::io::Read;
        let (mut a, mut b) = (std::fs::File::open(a).unwrap(), std::fs::File::open(b).unwrap());
        let (mut x, mut y) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
        loop {
            let n = a.read(&mut x).unwrap();
            let read = b.read(&mut y[..n.max(1)]).unwrap();
            if n == 0 || n != read || x[..n] != y[..n] {
                return n == 0 && read == 0;
            }
        }
    }

    #[test]
    fn a_copy_cut_short_is_not_listed_and_does_not_block_the_next_import() {
        // the app closing (or the machine stopping) kills the engine in the middle of an import
        let dir = std::env::temp_dir().join(format!("vt-import-{}", std::process::id()));
        let voices = dir.join("voices");
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("big.onnx");
        let block: Vec<u8> = (0..1 << 20).map(|i| (i % 251 + 1) as u8).collect();
        std::fs::write(&source, block.repeat(256)).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "ai::library::tests::copy_child", "--ignored", "--quiet"])
            .env("VT_COPY_SRC", &source)
            .env("VT_COPY_DIR", &voices)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        while std::fs::read_dir(&voices).map_or(true, |mut d| d.next().is_none())
            && started.elapsed() < std::time::Duration::from_secs(60)
        {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let _ = child.kill();
        let _ = child.wait();
        let target = voices.join("v.onnx");
        let cut = target.exists() && !same_bytes(&source, &target);
        let again = copy_into(&source, &voices, "v");
        let whole = same_bytes(&source, &target);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!cut, "a copy cut short sits under the voice's own name");
        assert_eq!(again, Ok(()));
        assert!(whole);
    }

    #[test]
    fn folder_and_curl_failures_carry_a_code() {
        let dir = std::env::temp_dir().join(format!("vt-codes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a-file");
        std::fs::write(&file, b"x").unwrap();
        // a folder cannot be made under a file
        let import = copy_into(&file, &file.join("voices"), "v");
        let models = Download::start_with("curl.exe", &file.join("models").join("m.part")).err();
        let curl = Download::start_with("vt-no-such-program.exe", &dir.join("m.part")).err();
        std::fs::remove_dir_all(&dir).unwrap();
        for e in [import.err(), models] {
            assert!(e.as_deref().is_some_and(|e| e.starts_with("Không tạo được thư mục: ")), "{e:?}");
        }
        assert!(curl.as_deref().is_some_and(|e| e.starts_with("Không chạy được curl.exe để tải model nền: ")), "{curl:?}");
    }

    #[test]
    fn a_download_that_is_not_the_pinned_file_is_deleted_not_installed() {
        let dir = std::env::temp_dir().join(format!("vt-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (part, target) = (dir.join("m.part"), dir.join("m.onnx"));
        std::fs::write(&part, b"abc").unwrap();
        assert!(!install_if_pinned(&part, &target, CONTENT_SHA256));
        assert!(!part.exists() && !target.exists());
        std::fs::write(&part, b"abc").unwrap();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(install_if_pinned(&part, &target, abc));
        assert!(!part.exists() && std::fs::read(&target).unwrap() == b"abc");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
