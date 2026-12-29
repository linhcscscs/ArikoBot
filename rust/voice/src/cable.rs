//! Virtual microphone drivers. VB-Cable ships next to the program in `drivers/vbcable`, or the
//! user points at their own copy. Its setup only runs if the author's signature checks out.

use std::path::Path;
use std::process::Command;

/// The folder arrives through an environment variable so no path is ever parsed as code.
const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
try {
    $name = if ([Environment]::Is64BitOperatingSystem) { 'VBCABLE_Setup_x64.exe' } else { 'VBCABLE_Setup.exe' }
    $setup = Join-Path $env:VOICEMOD_DRIVER_DIR $name
    $sig = Get-AuthenticodeSignature -LiteralPath $setup
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notlike 'CN=BUREL VINCENT*') { exit 2 }
    Start-Process -FilePath $setup -WorkingDirectory $env:VOICEMOD_DRIVER_DIR -Verb RunAs -Wait
    exit 0
} catch { exit 1 }
"#;

/// Output devices that other programs can record from.
pub fn is_virtual(device: &str) -> bool {
    is_cable(device) || (device.contains("VoiceMeeter") && device.contains("Input"))
}

/// The recording end of a virtual cable: never a sensible microphone for this program.
pub fn is_virtual_mic(device: &str) -> bool {
    device.contains("CABLE Output") || (device.contains("VoiceMeeter") && device.contains("Out"))
}

pub fn is_cable(device: &str) -> bool {
    device.contains("CABLE Input")
}

pub fn has_setup(dir: &Path) -> bool {
    dir.join("VBCABLE_Setup_x64.exe").is_file()
}

/// Blocks until the VB-Cable setup window is closed.
pub fn install(dir: &Path) -> Result<(), String> {
    install_with("powershell.exe", dir)
}

fn install_with(shell: &str, dir: &Path) -> Result<(), String> {
    if !has_setup(dir) {
        return Err(
            "Thư mục này không có VBCABLE_Setup_x64.exe (hãy giải nén gói VB-Cable trước).".into(),
        );
    }
    let mut cmd = Command::new(shell);
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("VOICEMOD_DRIVER_DIR", dir);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
    cmd.stdout(std::process::Stdio::null()); // ours carries the replies to the app
    let status = cmd
        .status()
        .map_err(|e| format!("Không chạy được powershell.exe để cài driver: {e}"))?;
    match status.code() {
        Some(0) => Ok(()),
        Some(2) => Err("Chữ ký số của trình cài không phải của VB-Audio, đã dừng.".into()),
        _ => Err("Chưa cài được driver (có thể bạn đã từ chối quyền quản trị).".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_virtual_devices_only() {
        assert!(is_virtual("CABLE Input (VB-Audio Virtual Cable)"));
        assert!(is_virtual("VoiceMeeter Input (VB-Audio VoiceMeeter VAIO)"));
        assert!(!is_virtual("Speakers (Realtek(R) Audio)"));
        assert!(is_virtual_mic("CABLE Output (VB-Audio Virtual Cable)"));
        assert!(!is_virtual_mic("Microphone Array (Realtek(R) Audio)"));
    }

    #[test]
    fn a_folder_without_the_setup_is_refused_before_anything_runs() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        assert!(install(&dir).unwrap_err().contains("VBCABLE_Setup_x64.exe"));
    }

    #[test]
    fn a_shell_that_cannot_start_carries_a_code() {
        let dir = std::env::temp_dir().join(format!("vt-cable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("VBCABLE_Setup_x64.exe"), b"not run").unwrap();
        let result = install_with("vt-no-such-shell.exe", &dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let e = result.unwrap_err();
        assert!(e.starts_with("Không chạy được powershell.exe để cài driver: "), "{e}");
    }
}
