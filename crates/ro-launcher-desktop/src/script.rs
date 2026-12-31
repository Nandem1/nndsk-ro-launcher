//! What a window test answers in place of the system. A request waits here until the test decides
//! what comes back and when, so the order of the answers is the test's.

use std::cell::Cell;
use std::sync::Mutex;

use futures::FutureExt;
use futures::channel::oneshot;
use ro_launcher_app::api::Preparation;
use ro_launcher_app::models::dependency::{DependencyStatus, InputAccess};
use ro_launcher_app::models::disk::{DiskSize, StoredEnvironment};
use ro_launcher_app::models::server_tools::ServerToolsStatus;

use crate::backend::{Answer, Census, Launched};
use crate::saves::Delivered;

#[derive(Default)]
pub struct Script {
    pub input: Requests<InputAccess>,
    pub checks: Requests<DependencyStatus>,
    pub tools: Requests<ServerToolsStatus>,
    pub preparations: Requests<Preparation>,
    /// About a server and the arguments its game gets.
    pub launches: Requests<Launched>,
    pub censuses: Requests<Census>,
    /// About a server and the percentage it uses a potion at.
    pub saves: Requests<Option<Delivered>>,
    /// About the default runner.
    pub environments: Requests<Vec<StoredEnvironment>>,
    /// About the folder of an environment.
    pub sizes: Requests<Option<DiskSize>>,
}

/// The unanswered requests of one kind, oldest first, each with what it is about.
pub struct Requests<T>(Mutex<Vec<(String, Reply<T>)>>);

pub struct Reply<T>(oneshot::Sender<Result<T, String>>);

impl<T> Default for Requests<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: 'static> Requests<T> {
    pub fn ask(&self, about: &str) -> Answer<T> {
        let (reply, answer) = oneshot::channel();
        self.0.lock().unwrap().push((about.into(), Reply(reply)));
        async move { answer.await.expect("the test dropped a request unanswered") }.boxed_local()
    }

    /// Takes the oldest request about this, to answer it now or later.
    #[track_caller]
    pub fn take(&self, about: &str) -> Reply<T> {
        let mut waiting = self.0.lock().unwrap();
        let Some(index) = waiting.iter().position(|(asked, _)| asked == about) else {
            let asked: Vec<_> = waiting.iter().map(|(asked, _)| asked).collect();
            panic!("nobody asked about {about:?}; waiting: {asked:?}");
        };
        waiting.remove(index).1
    }

    /// What is still waiting for an answer.
    pub fn waiting(&self) -> Vec<String> {
        let waiting = self.0.lock().unwrap();
        waiting.iter().map(|(asked, _)| asked.clone()).collect()
    }
}

impl<T> Reply<T> {
    pub fn send(self, answer: Result<T, String>) {
        assert!(self.0.send(answer).is_ok(), "nobody waits for this answer");
    }
}

thread_local! {
    /// How many times the window was drawn. A part that changes redraws it whole.
    pub static DRAWN: Cell<usize> = const { Cell::new(0) };
}
