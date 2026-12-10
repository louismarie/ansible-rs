use thiserror::Error;

/// Unified typed error for all `ansible_rs-core` operations.
#[derive(Debug, Error)]
pub enum AnsibleError {
    #[error("inventory error: {0}")]
    Inventory(String),

    #[error("host pattern error: {0}")]
    Pattern(String),

    #[error("template error: {0}")]
    Template(String),

    #[error("playbook parse error: {0}")]
    Playbook(String),

    #[error("module '{module}' error: {message}")]
    Module { module: String, message: String },

    #[error("vault error: {0}")]
    Vault(String),

    #[error("ssh transport error: {0}")]
    Ssh(String),

    #[error("config error: {0}")]
    Config(String),

    #[error("I/O error on '{path}': {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("YAML error: {0}")]
    Yaml(#[from] serde_yaml::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("regex error: {0}")]
    Regex(#[from] regex::Error),
}

impl AnsibleError {
    pub fn io(path: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    pub fn module(module: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Module {
            module: module.into(),
            message: message.into(),
        }
    }
}
