mod gateway;
mod uinput_worker;

use std::sync::{Arc, Mutex};

use crate::host::{AppEvent, AppHost};

pub use gateway::{GatewayWriter, InputGateway};
pub use uinput_worker::InputSource;
pub(crate) use uinput_worker::SpamCycleTiming;

pub(crate) fn emit_status_if_changed<T>(
    app: &AppHost,
    status_arc: &Arc<Mutex<T>>,
    event: fn(T) -> AppEvent,
    status: T,
) where
    T: Clone + PartialEq,
{
    let mut prev = status_arc.lock().unwrap();
    if *prev != status {
        *prev = status.clone();
        drop(prev);
        let _ = app.emit(event(status));
    }
}
