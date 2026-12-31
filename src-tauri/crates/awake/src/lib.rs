//! Keeps the computer awake while it answers for the user's phone. Only when it is plugged in:
//! the battery of who closed the laptop and left is worth more. The screen may turn off.

use std::sync::mpsc::{Receiver, Sender, channel};

/// The computer stays awake until this goes.
#[derive(Debug)]
pub struct Awake {
    _stop: Sender<()>,
}

impl Awake {
    /// Both systems want it asked, and taken back, by the same thread.
    #[must_use]
    pub fn new() -> Self {
        let (stop, stopped) = channel();
        let started = std::thread::Builder::new()
            .name("awake".into())
            .spawn(move || hold(&stopped));
        if started.is_err() {
            // The computer sleeps when it wants: the phone will say that nobody answers.
        }
        Self { _stop: stop }
    }
}

impl Default for Awake {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "macos")]
fn hold(stopped: &Receiver<()>) {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

    // Without it the system slows down an app nobody looks at. It ends when it is dropped.
    let _activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Risponde alle domande del telefono"),
    );
    // `-s`: no sleep on mains power. `-w`: it ends with us, whatever happens.
    let child = std::process::Command::new("/usr/bin/caffeinate")
        .args(["-s", "-w", &std::process::id().to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let _ = stopped.recv();
    if let Ok(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "these calls have no safe wrapper")]
fn hold(stopped: &Receiver<()>) {
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;

    use windows_sys::Win32::System::Power::{
        ES_CONTINUOUS, ES_SYSTEM_REQUIRED, GetSystemPowerStatus, SYSTEM_POWER_STATUS,
        SetThreadExecutionState,
    };

    let plugged = || {
        let mut status = SYSTEM_POWER_STATUS::default();
        // SAFETY: the pointer is to a valid structure that lives through the call.
        let read = unsafe { GetSystemPowerStatus(&raw mut status) };
        // 0 is the battery, 255 a computer that does not know.
        read == 0 || status.ACLineStatus != 0
    };
    loop {
        let state = if plugged() {
            ES_CONTINUOUS | ES_SYSTEM_REQUIRED
        } else {
            ES_CONTINUOUS
        };
        // SAFETY: it only takes flags; they last as long as this thread.
        unsafe { SetThreadExecutionState(state) };
        if stopped.recv_timeout(Duration::from_secs(60)) != Err(RecvTimeoutError::Timeout) {
            break;
        }
    }
    // SAFETY: as above.
    unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
}

#[cfg(not(any(target_os = "macos", windows)))]
fn hold(stopped: &Receiver<()>) {
    let _ = stopped.recv();
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    fn sleepless() -> usize {
        let out = std::process::Command::new("/usr/bin/pgrep")
            .args(["-f", &format!("caffeinate -s -w {}", std::process::id())])
            .output()
            .expect("pgrep runs");
        String::from_utf8_lossy(&out.stdout).lines().count()
    }

    #[test]
    fn it_lasts_as_long_as_it_is_kept() {
        let wait = |many: usize| {
            (0..50).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                sleepless() == many
            })
        };
        let awake = Awake::new();
        assert!(wait(1));
        drop(awake);
        assert!(wait(0));
    }
}
