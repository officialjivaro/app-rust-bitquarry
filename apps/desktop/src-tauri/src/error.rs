use bitquarry_engine::EngineError;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl CommandError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }
}

impl From<EngineError> for CommandError {
    fn from(error: EngineError) -> Self {
        let code = error.code().to_owned();
        match error {
            EngineError::DestinationConflict(conflict) => Self::new(
                code,
                format!(
                    "The destination contains {} conflicting path{}.",
                    conflict.count,
                    if conflict.count == 1 { "" } else { "s" }
                ),
            )
            .with_details(json!({
                "count": conflict.count,
                "paths": conflict.paths,
            })),
            other => Self::new(code, other.to_string()),
        }
    }
}

impl From<std::io::Error> for CommandError {
    fn from(error: std::io::Error) -> Self {
        Self::new("io_error", error.to_string())
    }
}

impl From<crate::settings::SettingsError> for CommandError {
    fn from(error: crate::settings::SettingsError) -> Self {
        Self::new("invalid_settings", error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use bitquarry_engine::{DestinationConflict, EngineError};
    use serde_json::json;

    use super::CommandError;

    #[test]
    fn plain_errors_omit_empty_details() {
        let value = serde_json::to_value(CommandError::new("invalid_request", "bad input"))
            .expect("serialize command error");
        assert_eq!(
            value,
            json!({ "code": "invalid_request", "message": "bad input" })
        );
    }

    #[test]
    fn explicit_details_use_camel_case_contract() {
        let value = serde_json::to_value(
            CommandError::new("test", "details").with_details(json!({ "retry": true })),
        )
        .expect("serialize command error");
        assert_eq!(value["details"], json!({ "retry": true }));
    }

    #[test]
    fn destination_conflicts_keep_bounded_paths_and_pluralize() {
        let error = CommandError::from(EngineError::DestinationConflict(DestinationConflict {
            count: 3,
            paths: vec!["one.bin".to_owned(), "two.bin".to_owned()],
        }));
        assert_eq!(error.code, "destination_conflict");
        assert_eq!(
            error.message,
            "The destination contains 3 conflicting paths."
        );
        assert_eq!(error.details.expect("conflict details")["count"], 3);
    }

    #[test]
    fn io_errors_use_a_stable_code() {
        let error = CommandError::from(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "denied",
        ));
        assert_eq!(error.code, "io_error");
        assert!(error.message.contains("denied"));
    }
}
