//! System-wide shortcuts, so the voice can be switched while a game has the keyboard.

use std::sync::mpsc;

const ALT: u32 = 1;
const CONTROL: u32 = 2;
const SHIFT: u32 = 4;
const WIN: u32 = 8;
const NO_REPEAT: u32 = 0x4000;

/// "Ctrl+Alt+1", "F9", "Num3" -> (modifiers, virtual key). A letter or digit alone is refused:
/// it would be taken away from every program.
pub fn parse(text: &str) -> Option<(u32, u32)> {
    let (mut modifiers, mut key, mut alone_ok) = (0, None, false);
    for part in text.split('+') {
        let part = part.trim().to_ascii_uppercase();
        match part.as_str() {
            "CTRL" => modifiers |= CONTROL,
            "ALT" => modifiers |= ALT,
            "SHIFT" => modifiers |= SHIFT,
            "WIN" => modifiers |= WIN,
            _ if key.is_some() => return None,
            _ => {
                if let Some(n) = part.strip_prefix("NUM").and_then(|n| n.parse::<u32>().ok()) {
                    (key, alone_ok) = ((n <= 9).then(|| 0x60 + n), true);
                } else if let Some(n) = part.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
                    (key, alone_ok) = ((1..=24).contains(&n).then(|| 0x6F + n), true);
                } else if part.len() == 1 && part.as_bytes()[0].is_ascii_alphanumeric() {
                    key = Some(u32::from(part.as_bytes()[0]));
                }
                key?;
            }
        }
    }
    let key = key?;
    (alone_ok || modifiers & (CONTROL | ALT | WIN) != 0).then_some((modifiers, key))
}

#[repr(C)]
struct Message {
    window: usize,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: [i32; 2],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterHotKey(window: usize, id: i32, modifiers: u32, key: u32) -> i32;
    fn GetMessageW(message: *mut Message, window: usize, first: u32, last: u32) -> i32;
    fn PostThreadMessageW(thread: u32, message: u32, wparam: usize, lparam: isize) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

/// The registered shortcuts; dropping this releases them.
pub struct Hotkeys {
    thread: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Hotkeys {
    /// Sends the index of a pressed shortcut to `pressed`. Returns those another program already holds.
    pub fn register<T: Send + 'static>(
        keys: Vec<(u32, u32)>,
        pressed: mpsc::Sender<T>,
        event: fn(usize) -> T,
    ) -> (Self, Vec<usize>) {
        let (ready, started) = mpsc::channel();
        // Windows delivers a shortcut to the thread that registered it, and frees it when that thread ends
        let join = std::thread::spawn(move || {
            let taken: Vec<usize> = keys
                .iter()
                .enumerate()
                .filter(|(i, (modifiers, key))| unsafe {
                    RegisterHotKey(0, *i as i32, modifiers | NO_REPEAT, *key) == 0
                })
                .map(|(i, _)| i)
                .collect();
            let mut message = unsafe { std::mem::zeroed::<Message>() };
            // the first GetMessage creates the queue that the quit message needs
            let _ = ready.send((unsafe { GetCurrentThreadId() }, taken));
            while unsafe { GetMessageW(&mut message, 0, 0, 0) } > 0 {
                if message.message == 0x0312 && pressed.send(event(message.wparam)).is_err() {
                    break;
                }
            }
        });
        let (thread, taken) = started.recv().unwrap_or_default();
        (
            Hotkeys {
                thread,
                join: Some(join),
            },
            taken,
        )
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        // the queue may not exist for an instant yet: try until the message is accepted
        for _ in 0..100 {
            if unsafe { PostThreadMessageW(self.thread, 0x0012, 0, 0) } != 0 {
                if let Some(join) = self.join.take() {
                    let _ = join.join();
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_read_and_plain_typing_keys_refused() {
        assert_eq!(parse("Ctrl+Alt+1"), Some((CONTROL | ALT, 0x31)));
        assert_eq!(parse("F9"), Some((0, 0x78)));
        assert_eq!(parse("shift + num3"), Some((SHIFT, 0x63)));
        for bad in ["a", "Shift+a", "", "Ctrl+", "Ctrl+AB", "Ctrl+A+B", "F25", "Num10"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
