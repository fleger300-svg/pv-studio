//! Settings: the API keys (Anthropic; Ollama Cloud for the user's plan). A key goes in once
//! (`set_api_key`, `set_ollama_key`) and never comes out: the front end only gets an
//! `ApiKeyStatus`. The key lives in the OS credential store
//! (`pv_secrets`); in memory only while a request is sent.

use pv_copilot::KeyCheck;
use pv_model::command::keys;
use pv_model::CommandError;
use pv_secrets::{ApiKey, ApiKeyStatus, OsStore, Provider, SecretStore};
use zeroize::Zeroizing;

/// Base URL of the Messages API (`ANTHROPIC_BASE_URL` overrides it: tests, proxies).
pub(crate) fn api_base() -> String {
    std::env::var("ANTHROPIC_BASE_URL")
        .ok()
        .map(|b| b.trim().trim_end_matches('/').to_owned())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "https://api.anthropic.com".to_owned())
}

/// Base URL of the local Ollama server (`OLLAMA_HOST` overrides it, as for Ollama itself).
pub(crate) fn ollama_base() -> String {
    std::env::var("OLLAMA_HOST")
        .ok()
        .map(|b| b.trim().trim_end_matches('/').to_owned())
        .filter(|b| !b.is_empty())
        .map(|b| {
            if b.starts_with("http") {
                b
            } else {
                format!("http://{b}")
            }
        })
        .unwrap_or_else(|| "http://127.0.0.1:11434".to_owned())
}

/// Base URL of Ollama Cloud (`OLLAMA_CLOUD_URL` overrides it: tests).
pub(crate) fn ollama_cloud_base() -> String {
    std::env::var("OLLAMA_CLOUD_URL")
        .ok()
        .map(|b| b.trim().trim_end_matches('/').to_owned())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "https://ollama.com".to_owned())
}

/// The key in use (environment first, then the credential store).
///
/// # Errors
/// [`keys::COPILOT_NO_KEY`] when there is none; [`keys::SECRETS_UNAVAILABLE`].
pub(crate) fn current_key() -> Result<ApiKey, CommandError> {
    pv_secrets::resolve_from_env(&OsStore::from_env())?
        .map(|(k, _)| k)
        .ok_or_else(|| CommandError::new(keys::COPILOT_NO_KEY))
}

/// The Ollama Cloud key in use (`OLLAMA_API_KEY` first, then the credential store).
///
/// # Errors
/// [`keys::COPILOT_NO_OLLAMA_KEY`] when there is none; [`keys::SECRETS_UNAVAILABLE`].
pub(crate) fn current_ollama_key() -> Result<ApiKey, CommandError> {
    pv_secrets::resolve_from_env_for(Provider::Ollama, &ollama_store())?
        .map(|(k, _)| k)
        .ok_or_else(|| CommandError::new(keys::COPILOT_NO_OLLAMA_KEY))
}

fn ollama_store() -> OsStore {
    OsStore::from_env().for_provider(Provider::Ollama)
}

fn ollama_status() -> Result<ApiKeyStatus, CommandError> {
    let env = std::env::var(Provider::Ollama.env_var())
        .ok()
        .map(Zeroizing::new);
    pv_secrets::status(env.as_deref().map(String::as_str), &ollama_store())
}

fn status() -> Result<ApiKeyStatus, CommandError> {
    let env = std::env::var(pv_secrets::ENV_VAR).ok().map(Zeroizing::new);
    pv_secrets::status(env.as_deref().map(String::as_str), &OsStore::from_env())
}

fn network(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(keys::COPILOT_NETWORK).with_text("detail", e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn api_key_status() -> Result<ApiKeyStatus, CommandError> {
    status()
}

/// Stores the key typed by the user in the credential store (replacing the previous one).
#[tauri::command]
#[specta::specta]
pub async fn set_api_key(key: String) -> Result<ApiKeyStatus, CommandError> {
    // The IPC string is wiped as soon as it is parsed.
    let raw = Zeroizing::new(key);
    let key = ApiKey::parse(&raw)?;
    OsStore::from_env().save(&key)?;
    status()
}

#[tauri::command]
#[specta::specta]
pub async fn delete_api_key() -> Result<ApiKeyStatus, CommandError> {
    OsStore::from_env().delete()?;
    status()
}

/// Checks the key in use against the API (lists models: free).
#[tauri::command]
#[specta::specta]
pub async fn test_api_key() -> Result<KeyCheck, CommandError> {
    let key = current_key()?;
    let (path, headers) = pv_copilot::key_check_request();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(network)?;
    let mut request = client
        .get(format!("{}{path}", api_base()))
        .header("x-api-key", key.expose());
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let response = request.send().await.map_err(network)?;
    Ok(pv_copilot::key_check_outcome(response.status().as_u16()))
}

#[tauri::command]
#[specta::specta]
pub async fn ollama_key_status() -> Result<ApiKeyStatus, CommandError> {
    ollama_status()
}

/// Stores the Ollama Cloud key typed by the user (replacing the previous one).
#[tauri::command]
#[specta::specta]
pub async fn set_ollama_key(key: String) -> Result<ApiKeyStatus, CommandError> {
    let raw = Zeroizing::new(key);
    let key = ApiKey::parse_for(Provider::Ollama, &raw)?;
    ollama_store().save(&key)?;
    ollama_status()
}

#[tauri::command]
#[specta::specta]
pub async fn delete_ollama_key() -> Result<ApiKeyStatus, CommandError> {
    ollama_store().delete()?;
    ollama_status()
}

/// Checks the Ollama Cloud key (lists the plan's models: free).
#[tauri::command]
#[specta::specta]
pub async fn test_ollama_key() -> Result<KeyCheck, CommandError> {
    let key = current_ollama_key()?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(network)?;
    let response = client
        .get(format!("{}/api/tags", ollama_cloud_base()))
        .bearer_auth(key.expose())
        .send()
        .await
        .map_err(network)?;
    Ok(pv_copilot::key_check_outcome(response.status().as_u16()))
}
