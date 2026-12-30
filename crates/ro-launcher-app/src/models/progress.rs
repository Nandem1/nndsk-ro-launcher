#[derive(Debug, Clone)]
pub struct ProgressEvent {
    pub step: String,
    pub percent: u32,
    pub operation_id: Option<String>,
}
