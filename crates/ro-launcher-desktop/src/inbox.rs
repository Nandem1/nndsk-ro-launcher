//! Carries backend events to the window without ever blocking the backend.
//!
//! Each kind of event is kept the way it matters: logs in a bounded buffer, progress and status as
//! the latest value, and exits one by one, because an unexpected exit code is told only once. The
//! client list itself is not here: the window asks the backend for it whenever `clients_changed`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use futures::StreamExt;
use futures::channel::mpsc::{Receiver, Sender, channel};
use ro_launcher_app::host::{AppEvent, ExitEvent};
use ro_launcher_app::models::autobuff::AutobuffStatusEvent;
use ro_launcher_app::models::autopot::AutopotStatusEvent;
use ro_launcher_app::models::progress::ProgressEvent;
use ro_launcher_app::models::spammer::SpammerStatusEvent;
use ro_launcher_app::models::update::UpdatePhase;

pub const MAX_LOG_LINES: usize = 500;

#[derive(Default)]
pub struct Mail {
    pub logs: VecDeque<String>,
    pub progress: Option<ProgressEvent>,
    pub exits: Vec<ExitEvent>,
    pub clients_changed: bool,
    pub autopot: Option<AutopotStatusEvent>,
    pub autobuff: Option<AutobuffStatusEvent>,
    pub spammer: Option<SpammerStatusEvent>,
    pub update: Option<UpdatePhase>,
}

#[derive(Clone)]
pub struct Outbox {
    mail: Arc<Mutex<Mail>>,
    /// One shared sender. Every clone of a `Sender` gets a slot of its own, so waking up through
    /// clones would queue one wake-up per event.
    wake: Arc<Mutex<Sender<()>>>,
}

pub struct Inbox {
    mail: Arc<Mutex<Mail>>,
    wake: Receiver<()>,
}

pub fn pair() -> (Outbox, Inbox) {
    let mail = Arc::new(Mutex::new(Mail::default()));
    let (wake, woken) = channel(0);
    let outbox = Outbox {
        mail: mail.clone(),
        wake: Arc::new(Mutex::new(wake)),
    };
    (outbox, Inbox { mail, wake: woken })
}

impl Outbox {
    pub fn post(&self, event: AppEvent) {
        {
            let mut mail = self.mail.lock().unwrap_or_else(PoisonError::into_inner);
            match event {
                AppEvent::Log(log) | AppEvent::ToolLog(log) => {
                    if mail.logs.len() == MAX_LOG_LINES {
                        mail.logs.pop_front();
                    }
                    mail.logs.push_back(log.line);
                }
                AppEvent::Progress(progress) => mail.progress = Some(progress),
                AppEvent::GameExit(exit) => {
                    mail.exits.push(exit);
                    mail.clients_changed = true;
                }
                AppEvent::GameClient(_) => mail.clients_changed = true,
                AppEvent::AutopotStatus(status) => mail.autopot = Some(status),
                AppEvent::AutobuffStatus(status) => mail.autobuff = Some(status),
                AppEvent::SpammerStatus(status) => mail.spammer = Some(status),
                AppEvent::Update(update) => mail.update = Some(update.phase),
            }
        }
        // A full channel means a wake-up is already pending and will find this mail too.
        let mut wake = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = wake.try_send(());
    }
}

impl Inbox {
    /// Waits for news and takes everything that arrived. `None` once the backend is gone.
    pub async fn next(&mut self) -> Option<Mail> {
        self.wake.next().await?;
        let mut mail = self.mail.lock().unwrap_or_else(PoisonError::into_inner);
        Some(std::mem::take(&mut *mail))
    }
}

#[cfg(test)]
mod tests {
    use futures::FutureExt;
    use ro_launcher_app::host::LogEvent;

    use super::*;

    fn log(line: usize) -> AppEvent {
        AppEvent::Log(LogEvent {
            line: line.to_string(),
        })
    }

    fn exit(code: i32) -> AppEvent {
        AppEvent::GameExit(ExitEvent {
            client_id: "c".into(),
            server_id: "s".into(),
            server_name: "S".into(),
            code,
            requested: false,
        })
    }

    #[test]
    fn a_flood_of_logs_stays_bounded_and_does_not_hide_an_exit() {
        let (outbox, mut inbox) = pair();
        outbox.post(exit(3));
        for line in 0..10_000 {
            outbox.post(log(line));
        }
        outbox.post(exit(4));

        let mail = inbox.next().now_or_never().unwrap().unwrap();
        assert_eq!(mail.logs.len(), MAX_LOG_LINES);
        assert_eq!(mail.logs.back().unwrap(), "9999");
        assert!(mail.clients_changed);
        let codes: Vec<_> = mail.exits.iter().map(|exit| exit.code).collect();
        assert_eq!(codes, [3, 4]);
        // One wake-up may still be pending, never one per line.
        let _ = inbox.next().now_or_never();
        assert!(inbox.next().now_or_never().is_none());
    }

    #[test]
    fn mail_posted_after_a_read_wakes_the_window_again() {
        let (outbox, mut inbox) = pair();
        for code in 0..5 {
            outbox.post(exit(code));
            let mut codes = Vec::new();
            while let Some(Some(mail)) = inbox.next().now_or_never() {
                codes.extend(mail.exits.iter().map(|exit| exit.code));
            }
            assert_eq!(codes, [code]);
        }
    }

    #[test]
    fn the_window_stops_waiting_when_the_backend_is_gone() {
        let (outbox, mut inbox) = pair();
        drop(outbox);
        assert!(inbox.next().now_or_never().unwrap().is_none());
    }
}
