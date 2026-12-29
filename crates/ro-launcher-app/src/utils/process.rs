#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessExit {
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
}

pub fn redact_sensitive_values(line: &str, sensitive_values: &[String]) -> String {
    let mut values: Vec<_> = sensitive_values
        .iter()
        .filter(|value| !value.is_empty())
        .map(String::as_str)
        .collect();
    values.sort_by_key(|value| std::cmp::Reverse(value.len()));
    values.dedup();
    values
        .into_iter()
        .fold(line.to_string(), |redacted, value| {
            redacted.replace(value, "<redacted>")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_every_sensitive_value_without_touching_empty_values() {
        let values = vec!["hunter2".to_string(), "alice".to_string(), String::new()];
        assert_eq!(
            redact_sensitive_values("user=alice password=hunter2", &values),
            "user=<redacted> password=<redacted>"
        );
    }

    #[test]
    fn redacts_overlapping_values_longest_first() {
        let values = vec!["alice".to_string(), "alice123".to_string()];
        assert_eq!(
            redact_sensitive_values("password=alice123 user=alice", &values),
            "password=<redacted> user=<redacted>"
        );
    }
}
