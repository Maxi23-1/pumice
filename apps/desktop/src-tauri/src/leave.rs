//! Quitting. Work that changes files is finished first, with the window hidden and the tray icon
//! left as a sign of life. Quitting again asks whether to drop that work.

use crate::window::{self, Shell};
use pumice_core::Pumice;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

/// Where quitting stands.
#[derive(Debug, Default, PartialEq)]
pub enum Leaving {
    #[default]
    No,
    /// Work is being finished. The number tells one attempt from the next.
    Waiting(u64),
    /// Nothing is left to wait for.
    Ready,
    /// The user does not want to wait.
    Forced,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    Exit,
    /// Start to wait, as this attempt.
    Wait(u64),
    /// Already waiting, and the user asks to quit again.
    Ask,
    /// Already waiting, and nobody asked for anything.
    Stay,
}

#[derive(Debug, Default)]
pub struct Quit {
    state: Leaving,
    attempts: u64,
}

impl Quit {
    /// Something wants the process to end. `explicit` is false when only the last window closed.
    pub fn request(&mut self, busy: bool, explicit: bool) -> Step {
        match self.state {
            Leaving::Ready | Leaving::Forced => Step::Exit,
            Leaving::Waiting(_) if explicit => Step::Ask,
            Leaving::Waiting(_) => Step::Stay,
            Leaving::No if busy => {
                self.attempts += 1;
                self.state = Leaving::Waiting(self.attempts);
                Step::Wait(self.attempts)
            }
            Leaving::No => Step::Exit,
        }
    }

    /// The work of an attempt is done. False when the user came back in the meantime.
    pub fn finished(&mut self, attempt: u64) -> bool {
        let ours = self.state == Leaving::Waiting(attempt);
        if ours {
            self.state = Leaving::Ready;
        }
        ours
    }

    /// False when there is nothing to force any more.
    pub fn force(&mut self) -> bool {
        let waiting = matches!(self.state, Leaving::Waiting(_));
        if waiting {
            self.state = Leaving::Forced;
        }
        waiting
    }

    /// The user opened the window again, so they are not leaving.
    pub fn come_back(&mut self) {
        if matches!(self.state, Leaving::Waiting(_)) {
            self.state = Leaving::No;
        }
    }

    pub fn forced(&self) -> bool {
        self.state == Leaving::Forced
    }
}

/// Decide about a request to exit. Returns true when the process has to stay for now.
pub fn requested(app: &AppHandle, code: Option<i32>) -> bool {
    let pumice = app.state::<Pumice>();
    let busy = !pumice.unfinished().is_empty() || pumice.hosts_something();
    let step = app.state::<Shell>().quit.lock().request(busy, code.is_some());
    match step {
        Step::Exit => return false,
        Step::Stay => {}
        Step::Ask => ask(app),
        Step::Wait(attempt) => {
            tracing::info!("finishing the work in progress before closing");
            window::step_back(app);
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                app.state::<Pumice>().shutdown().await;
                if app.state::<Shell>().quit.lock().finished(attempt) {
                    app.exit(code.unwrap_or(0));
                }
            });
        }
    }
    true
}

/// A native box, because the window may be gone.
fn ask(app: &AppHandle) {
    let work: Vec<String> = app.state::<Pumice>().unfinished().iter().map(|t| format!("• {}", t.title)).collect();
    let work = if work.is_empty() { "• Saving and stopping your servers".to_string() } else { work.join("\n") };
    let handle = app.clone();
    app.dialog()
        .message(format!(
            "Pumice is still working:\n\n{work}\n\nIt closes by itself when this is done. Quitting now can leave files half changed."
        ))
        .title("Pumice")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Quit anyway".into(), "Keep waiting".into()))
        .show(move |now| {
            if now && handle.state::<Shell>().quit.lock().force() {
                handle.exit(0);
            }
        });
}

/// The process ends now.
pub async fn last_words(app: &AppHandle) {
    let pumice = app.state::<Pumice>();
    // Even in a hurry, servers save their worlds.
    if app.state::<Shell>().quit.lock().forced() { pumice.stop_servers().await } else { pumice.shutdown().await }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_to_do_ends_at_once() {
        assert_eq!(Quit::default().request(false, true), Step::Exit);
        assert_eq!(Quit::default().request(false, false), Step::Exit);
    }

    #[test]
    fn work_is_finished_first() {
        let mut q = Quit::default();
        assert_eq!(q.request(true, false), Step::Wait(1));
        assert_eq!(q.request(true, false), Step::Stay);
        assert_eq!(q.request(true, true), Step::Ask);
        assert!(q.finished(1));
        assert_eq!(q.request(true, true), Step::Exit, "a task that started just now does not hold it up again");
        assert!(!q.forced());
    }

    #[test]
    fn coming_back_calls_it_off() {
        let mut q = Quit::default();
        assert_eq!(q.request(true, true), Step::Wait(1));
        q.come_back();
        assert!(!q.finished(1), "the window is in use again");
        assert!(!q.force(), "an answer to an old question");
        assert_eq!(q.request(true, true), Step::Wait(2));
        assert!(!q.finished(1) && q.finished(2));
    }

    #[test]
    fn the_user_can_insist() {
        let mut q = Quit::default();
        q.request(true, true);
        assert!(q.force() && q.forced());
        assert_eq!(q.request(true, true), Step::Exit);
        q.come_back();
        assert!(q.forced());
    }
}
