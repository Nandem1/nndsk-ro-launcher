use std::time::Duration;

use ro_tools_core::{KeyPressWriter, ToolsError};
use tokio::sync::watch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GearMode {
    Atk,
    Def,
}

impl GearMode {
    pub fn as_str(self) -> &'static str {
        match self {
            GearMode::Atk => "atk",
            GearMode::Def => "def",
        }
    }
}

/// Presses each key of a set, `switch_delay_ms` apart, without clicking. Answers `false` if it was
/// told to stop before the end: no further key is pressed after that.
pub async fn equip<W>(
    writer: &W,
    keys: &[String],
    switch_delay_ms: u64,
    stop: &mut watch::Receiver<bool>,
) -> Result<bool, ToolsError>
where
    W: KeyPressWriter + Clone + Send + 'static,
{
    for (index, key) in keys.iter().enumerate() {
        let wait = if index > 0 { switch_delay_ms } else { 0 };
        tokio::select! {
            biased;
            _ = stop.wait_for(|stop| *stop) => return Ok(false),
            _ = tokio::time::sleep(Duration::from_millis(wait)) => {}
        }
        let (writer, key) = (writer.clone(), key.clone());
        // Waits for the device, one key at a time.
        tokio::task::spawn_blocking(move || writer.press_key(&key))
            .await
            .map_err(|error| ToolsError::Other(error.to_string()))??;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct Pressed(Arc<Mutex<Vec<String>>>);

    impl KeyPressWriter for Pressed {
        fn press_key(&self, key: &str) -> Result<(), ToolsError> {
            self.0.lock().unwrap().push(key.into());
            Ok(())
        }
    }

    #[tokio::test]
    async fn stopping_leaves_the_rest_of_the_set_alone() {
        let keys = ["F1", "F2", "F3"].map(String::from);
        let writer = Pressed::default();
        let (stop, mut stopped) = watch::channel(false);
        assert!(equip(&writer, &keys, 10, &mut stopped).await.unwrap());
        assert_eq!(*writer.0.lock().unwrap(), ["F1", "F2", "F3"]);

        writer.0.lock().unwrap().clear();
        let asked = std::time::Instant::now();
        let (finished, ()) = tokio::join!(equip(&writer, &keys, 60_000, &mut stopped), async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            stop.send(true).unwrap();
        });
        assert!(!finished.unwrap());
        assert!(asked.elapsed() < Duration::from_secs(5));
        assert_eq!(*writer.0.lock().unwrap(), ["F1"]);
        assert!(!equip(&writer, &keys, 0, &mut stopped).await.unwrap());
        assert_eq!(*writer.0.lock().unwrap(), ["F1"]);
    }
}
