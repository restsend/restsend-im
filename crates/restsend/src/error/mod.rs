#[cfg(not(target_family = "wasm"))]
pub mod uniffi_wrap;
#[cfg(target_family = "wasm")]
pub mod wasm_wrap;

#[cfg(not(target_family = "wasm"))]
pub use uniffi_wrap::*;

use wasm_bindgen::JsCast;
#[cfg(target_family = "wasm")]
pub use wasm_wrap::*;

impl From<reqwest::Error> for ClientError {
    fn from(e: reqwest::Error) -> ClientError {
        ClientError::HTTP(e.to_string())
    }
}

impl From<std::num::ParseIntError> for ClientError {
    fn from(e: std::num::ParseIntError) -> ClientError {
        ClientError::StdError(e.to_string())
    }
}

impl<T> From<tokio::sync::mpsc::error::SendError<T>> for ClientError {
    fn from(e: tokio::sync::mpsc::error::SendError<T>) -> ClientError {
        ClientError::StdError(e.to_string())
    }
}

impl From<std::io::Error> for ClientError {
    fn from(e: std::io::Error) -> ClientError {
        ClientError::StdError(format!("io error {}", e))
    }
}

impl ClientError {
    /// HTTP 429 from the server. Where the SDK owns the retry loop (e.g.
    /// `sync_conversations`) it backs off and retries on its own.
    pub fn is_rate_limited(&self) -> bool {
        matches!(self, ClientError::RateLimited { .. })
    }

    /// Wait advised by the server (`Retry-After` / `retryAfterMs`) when the
    /// error is rate limited and the server sent a hint.
    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            ClientError::RateLimited { retry_after_ms } => *retry_after_ms,
            _ => None,
        }
    }
}

impl From<ClientError> for wasm_bindgen::JsValue {
    fn from(e: ClientError) -> wasm_bindgen::JsValue {
        #[cfg(target_family = "wasm")]
        if let ClientError::RateLimited { retry_after_ms } = &e {
            return rate_limited_js_error(&e.to_string(), *retry_after_ms);
        }
        wasm_bindgen::JsValue::from_str(&e.to_string())
    }
}

/// A rate limited call surfaces as an `Error` object instead of a plain
/// string so scripts can branch on `error.name === "RateLimited"` or
/// `error.code === 429` without parsing the message; `message` carries the
/// same text the string form has.
#[cfg(target_family = "wasm")]
fn rate_limited_js_error(message: &str, retry_after_ms: Option<u64>) -> wasm_bindgen::JsValue {
    let error = js_sys::Error::new(message);
    error.set_name("RateLimited");
    let mut props = vec![
        ("code", wasm_bindgen::JsValue::from_f64(429.0)),
        ("status", wasm_bindgen::JsValue::from_f64(429.0)),
    ];
    if let Some(retry_after_ms) = retry_after_ms {
        props.push((
            "retryAfterMs",
            wasm_bindgen::JsValue::from_f64(retry_after_ms as f64),
        ));
    }
    for (key, value) in props {
        js_sys::Reflect::set(&error, &wasm_bindgen::JsValue::from_str(key), &value).ok();
    }
    error.into()
}

impl From<wasm_bindgen::JsValue> for ClientError {
    fn from(e: wasm_bindgen::JsValue) -> ClientError {
        match e.dyn_into::<js_sys::Error>() {
            Ok(v) => {
                let msg = v.message();
                ClientError::StdError(msg.as_string().unwrap_or_default())
            }
            Err(e) => ClientError::StdError(e.as_string().unwrap_or_default()),
        }
    }
}

impl From<web_sys::DomException> for ClientError {
    fn from(e: web_sys::DomException) -> ClientError {
        ClientError::StdError(e.message())
    }
}
