use crate::models::update::UpdateFailureClass;
use crate::updater::backend::BackendError;

/// Proof that no game client is launching or running.
/// Private field so callers cannot forge it without `attest`.
#[derive(Debug, Clone, Copy)]
pub struct IdleClients(());

impl IdleClients {
    pub fn attest(active_count: usize) -> Result<Self, usize> {
        if active_count == 0 {
            Ok(Self(()))
        } else {
            Err(active_count)
        }
    }
}

pub fn classify_backend_error(error: BackendError) -> (UpdateFailureClass, String) {
    match error {
        BackendError::Unauthentic(message) => (UpdateFailureClass::Unauthentic, message),
        BackendError::Unreachable(message) => (UpdateFailureClass::Unreachable, message),
        BackendError::Install(message) => (UpdateFailureClass::Install, message),
        BackendError::Other(message) => (UpdateFailureClass::Install, message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_clients_attest_only_zero() {
        assert!(IdleClients::attest(0).is_ok());
        assert_eq!(IdleClients::attest(1).err(), Some(1));
        assert_eq!(IdleClients::attest(3).err(), Some(3));
    }
}
