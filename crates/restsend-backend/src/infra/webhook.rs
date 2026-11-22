use crate::infra::netguard::{self, Options};
use serde::Serialize;
use std::time::Duration;

#[derive(Clone)]
pub struct WebhookSender {
    timeout: Duration,
    retries: usize,
    options: Options,
}

impl WebhookSender {
    pub fn new(timeout_secs: u64, retries: usize, options: Options) -> Self {
        Self {
            timeout: Duration::from_secs(timeout_secs.max(1)),
            retries: retries.max(1),
            options,
        }
    }

    /// Send a user/topic-controlled webhook. Private/internal targets are
    /// rejected unless explicitly allowlisted.
    pub async fn send_json<T: Serialize + ?Sized>(
        &self,
        url: &str,
        payload: &T,
    ) -> Result<(), String> {
        self.send(url, payload, false).await
    }

    /// Send an operator-configured (global) webhook. It may target internal
    /// services, but still requires an http(s) URL.
    pub async fn send_json_trusted<T: Serialize + ?Sized>(
        &self,
        url: &str,
        payload: &T,
    ) -> Result<(), String> {
        self.send(url, payload, true).await
    }

    async fn send<T: Serialize + ?Sized>(
        &self,
        url: &str,
        payload: &T,
        trusted: bool,
    ) -> Result<(), String> {
        let mut options = self.options.clone();
        if trusted {
            options.allow_private = true;
        }
        let parsed = netguard::validate_url(url, &options).map_err(|err| err.to_string())?;
        let client = netguard::client_for_url(&parsed, &options, self.timeout)
            .await
            .map_err(|err| err.to_string())?;

        let mut attempt = 0usize;
        loop {
            let resp = client.post(parsed.clone()).json(payload).send().await;
            match resp {
                Ok(resp) => match resp.error_for_status() {
                    Ok(_) => return Ok(()),
                    Err(err) => {
                        attempt += 1;
                        if attempt >= self.retries {
                            return Err(err.to_string());
                        }
                    }
                },
                Err(err) => {
                    attempt += 1;
                    if attempt >= self.retries {
                        return Err(err.to_string());
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(attempt as u64)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WebhookSender;
    use crate::infra::netguard::Options;
    use axum::http::StatusCode;
    use axum::routing::post;
    use axum::Router;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::net::TcpListener;

    fn test_sender(retries: usize) -> WebhookSender {
        WebhookSender::new(
            2,
            retries,
            Options {
                allow_private: true,
                allowed_hosts: vec![],
            },
        )
    }

    #[tokio::test]
    async fn send_json_retries_until_success() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let app = Router::new().route(
            "/hook",
            post({
                let attempts = attempts.clone();
                move || {
                    let attempts = attempts.clone();
                    async move {
                        let attempt = attempts.fetch_add(1, Ordering::SeqCst) + 1;
                        if attempt == 1 {
                            StatusCode::INTERNAL_SERVER_ERROR
                        } else {
                            StatusCode::OK
                        }
                    }
                }
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let sender = test_sender(2);
        let url = format!("http://{addr}/hook");
        let payload = serde_json::json!({"name": "chat"});

        let result = sender.send_json(&url, &payload).await;
        assert!(result.is_ok(), "expected retry to eventually succeed");
        assert_eq!(attempts.load(Ordering::SeqCst), 2);

        server.abort();
    }

    #[tokio::test]
    async fn send_json_returns_error_after_max_retries() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let app = Router::new().route(
            "/hook",
            post({
                let attempts = attempts.clone();
                move || {
                    let attempts = attempts.clone();
                    async move {
                        attempts.fetch_add(1, Ordering::SeqCst);
                        StatusCode::INTERNAL_SERVER_ERROR
                    }
                }
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let sender = test_sender(2);
        let url = format!("http://{addr}/hook");
        let payload = serde_json::json!({"name": "chat"});

        let result = sender.send_json(&url, &payload).await;
        assert!(result.is_err(), "expected retries exhausted error");
        assert_eq!(attempts.load(Ordering::SeqCst), 2);

        server.abort();
    }

    #[tokio::test]
    async fn send_json_rejects_private_targets_by_default() {
        let sender = WebhookSender::new(2, 1, Options::default());
        let result = sender
            .send_json("http://127.0.0.1:1/hook", &serde_json::json!({}))
            .await;
        assert!(result.is_err());
    }
}
