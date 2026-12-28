#![cfg(not(target_arch = "wasm32"))]

use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    Arc, Mutex,
};

use axum::{
    extract::State,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use tokio::net::TcpListener;

use crate::{
    callback,
    client::{
        tests::{test_server::LocalTestServer, unique_test_user},
        Client,
    },
    models::user::AuthInfo,
    services::auth::{login_with_password, signup},
    utils::{init_log, now_millis},
};

/// Answers `/api/chat/list` with 429 for the first `reject_first` calls and a
/// single-conversation page afterwards, counting every hit.
struct StubState {
    hits: AtomicUsize,
    reject_first: usize,
    retry_after: Option<&'static str>,
}

async fn chat_list(State(state): State<Arc<StubState>>) -> Response {
    let hit = state.hits.fetch_add(1, Ordering::SeqCst) + 1;
    if hit <= state.reject_first {
        let mut response = (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "error": "too many requests" })),
        )
            .into_response();
        if let Some(value) = state.retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, value.parse().unwrap());
        }
        return response;
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "total": 1,
            "hasMore": false,
            "offset": 1,
            "items": [{
                "ownerId": "rl-user",
                "topicId": "rl-topic",
                "attendee": "rl-peer",
                "updatedAt": "2026-01-01T00:00:00Z"
            }],
            "removed": []
        })),
    )
        .into_response()
}

struct StubServer {
    endpoint: String,
    state: Arc<StubState>,
    task: tokio::task::JoinHandle<()>,
}

impl StubServer {
    async fn start(reject_first: usize, retry_after: Option<&'static str>) -> Self {
        let state = Arc::new(StubState {
            hits: AtomicUsize::new(0),
            reject_first,
            retry_after,
        });
        let app = Router::new()
            .route("/api/chat/list", post(chat_list))
            .with_state(state.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        Self {
            endpoint: format!("http://{addr}"),
            state,
            task,
        }
    }
}

impl Drop for StubServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
struct Recorder {
    success_count: AtomicU32,
    synced_count: AtomicU32,
    fail_count: AtomicU32,
    fail_was_rate_limited: AtomicBool,
    /// (delay_ms, attempt) of every backoff the SDK performed on its own.
    rate_limited: Mutex<Vec<(u64, u32)>>,
}

struct RsRecorder(Arc<Recorder>);

impl callback::RsCallback for RsRecorder {
    fn on_rate_limited(&self, retry_after_ms: u64, attempt: u32) {
        self.0
            .rate_limited
            .lock()
            .unwrap()
            .push((retry_after_ms, attempt));
    }
}

struct SyncRecorder(Arc<Recorder>);

impl callback::SyncConversationsCallback for SyncRecorder {
    fn on_success(
        &self,
        _updated_at: String,
        _last_removed_at: Option<String>,
        count: u32,
        _total: u32,
    ) {
        self.0.success_count.fetch_add(1, Ordering::SeqCst);
        self.0.synced_count.store(count, Ordering::SeqCst);
    }

    fn on_fail(&self, e: crate::Error) {
        self.0.fail_count.fetch_add(1, Ordering::SeqCst);
        self.0
            .fail_was_rate_limited
            .store(e.is_rate_limited(), Ordering::SeqCst);
    }
}

/// Short backoffs, a bounded retry budget and a recorder for the callbacks.
fn instrument(client: &Client, base_backoff_ms: u64, max_retries: usize) -> Arc<Recorder> {
    client
        .store
        .option
        .rate_limit_base_backoff_ms
        .store(base_backoff_ms, Ordering::Relaxed);
    client
        .store
        .option
        .rate_limit_max_retries
        .store(max_retries, Ordering::Relaxed);
    let recorder = Arc::new(Recorder::default());
    client.set_callback(Some(Box::new(RsRecorder(recorder.clone()))));
    recorder
}

fn stub_client(
    endpoint: &str,
    base_backoff_ms: u64,
    max_retries: usize,
) -> (Arc<Client>, Arc<Recorder>) {
    let info = AuthInfo::new(endpoint, "rl-user", "token");
    let client = Client::new("".to_string(), "".to_string(), &info);
    // Keep the waits short; every delay is still floored at 100ms.
    let recorder = instrument(&client, base_backoff_ms, max_retries);
    (client, recorder)
}

async fn sync(client: &Client, recorder: &Arc<Recorder>) {
    client
        .sync_conversations(
            None,
            None,
            None,
            None,
            50,
            false,
            None,
            None,
            None,
            Box::new(SyncRecorder(recorder.clone())),
        )
        .await;
}

#[tokio::test]
async fn sync_conversations_retries_rate_limited_pages_then_succeeds() {
    let stub = StubServer::start(2, None).await;
    let (client, recorder) = stub_client(&stub.endpoint, 10, 3);

    sync(&client, &recorder).await;

    assert_eq!(stub.state.hits.load(Ordering::SeqCst), 3);
    assert_eq!(recorder.fail_count.load(Ordering::SeqCst), 0);
    assert_eq!(recorder.success_count.load(Ordering::SeqCst), 1);
    assert_eq!(recorder.synced_count.load(Ordering::SeqCst), 1);
    let backoffs = recorder.rate_limited.lock().unwrap().clone();
    let attempts: Vec<u32> = backoffs.iter().map(|(_, attempt)| *attempt).collect();
    assert_eq!(attempts, vec![1, 2], "one backoff per rejected page");
    for (delay_ms, _) in backoffs {
        assert!(
            (crate::client::store::RATE_LIMIT_MIN_DELAY_MS..=150).contains(&delay_ms),
            "unexpected delay {delay_ms}ms"
        );
    }
}

#[tokio::test]
async fn sync_conversations_honours_retry_after_header() {
    let stub = StubServer::start(1, Some("1")).await;
    let (client, recorder) = stub_client(&stub.endpoint, 10, 3);

    sync(&client, &recorder).await;

    assert_eq!(stub.state.hits.load(Ordering::SeqCst), 2);
    assert_eq!(recorder.fail_count.load(Ordering::SeqCst), 0);
    let backoffs = recorder.rate_limited.lock().unwrap().clone();
    assert_eq!(backoffs.len(), 1);
    // The server hint is respected, only stretched (up to +50%) to de-synchronise clients.
    assert!(
        (1000..=1500).contains(&backoffs[0].0),
        "expected the advised ~1000ms, got {}ms",
        backoffs[0].0
    );
}

#[tokio::test]
async fn sync_conversations_gives_up_after_max_rate_limit_retries() {
    let stub = StubServer::start(usize::MAX, None).await;
    let (client, recorder) = stub_client(&stub.endpoint, 10, 2);

    sync(&client, &recorder).await;

    assert_eq!(stub.state.hits.load(Ordering::SeqCst), 1 + 2);
    assert_eq!(recorder.fail_count.load(Ordering::SeqCst), 1);
    assert!(recorder.fail_was_rate_limited.load(Ordering::SeqCst));
    let attempts: Vec<u32> = recorder
        .rate_limited
        .lock()
        .unwrap()
        .iter()
        .map(|(_, attempt)| *attempt)
        .collect();
    assert_eq!(attempts, vec![1, 2]);
    // Giving up leaves a short cool-down behind, so the next sync waits it
    // out and gets its own retry budget instead of failing immediately.
    sync(&client, &recorder).await;
    assert_eq!(stub.state.hits.load(Ordering::SeqCst), 2 * (1 + 2));
    assert_eq!(recorder.fail_count.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn sync_conversations_fails_fast_during_long_cooldown() {
    let stub = StubServer::start(0, None).await;
    let (client, recorder) = stub_client(&stub.endpoint, 10, 3);
    client.store.set_chat_list_cooldown(now_millis(), 60_000);

    sync(&client, &recorder).await;

    assert_eq!(
        stub.state.hits.load(Ordering::SeqCst),
        0,
        "no request may be sent while the cool-down is longer than the max backoff"
    );
    assert_eq!(recorder.fail_count.load(Ordering::SeqCst), 1);
    assert!(recorder.fail_was_rate_limited.load(Ordering::SeqCst));
}

#[test]
fn rate_limit_delay_is_jittered_and_bounded() {
    let store =
        crate::client::store::ClientStore::new("", ":memory:", "http://test", "token", "u1");
    store
        .option
        .rate_limit_base_backoff_ms
        .store(1000, Ordering::Relaxed);
    store
        .option
        .rate_limit_max_backoff_ms
        .store(5000, Ordering::Relaxed);

    for attempt in 1..=6 {
        let delay = store.rate_limit_delay_ms(attempt, None);
        assert!(
            (500..=5000).contains(&delay),
            "attempt {attempt}: {delay}ms must stay within [500, 5000]"
        );
    }
    // The first step of an unhinted backoff doubles per attempt: 1s, 2s, 4s (±50%).
    assert!((500..=1500).contains(&store.rate_limit_delay_ms(1, None)));
    assert!((1000..=3000).contains(&store.rate_limit_delay_ms(2, None)));

    // A server hint is a floor, never shortened.
    for _ in 0..8 {
        let delay = store.rate_limit_delay_ms(1, Some(2000));
        assert!((2000..=3000).contains(&delay), "hinted delay {delay}ms");
    }
    // ...but never exceeds the configured maximum.
    assert_eq!(store.rate_limit_delay_ms(1, Some(60_000)), 5000);
    // Tiny or absent hints still wait a minimum so a broken hint cannot spin.
    assert_eq!(
        store.rate_limit_delay_ms(1, Some(0)),
        crate::client::store::RATE_LIMIT_MIN_DELAY_MS
    );
}

/// End to end against the real backend limiter: one page per request with
/// `HTTP_CHAT_LIST_LIMIT=1` means every follow-up page is rejected and must
/// be recovered by the SDK without surfacing a failure.
#[tokio::test]
async fn sync_conversations_recovers_from_backend_chat_list_limit() {
    init_log("WARN".to_string(), false);
    let server = LocalTestServer::start_with(|config| config.http_chat_list_limit = 1).await;
    let user = unique_test_user("sdk-rl-user");
    let password = "pass-1".to_string();
    signup(server.endpoint.clone(), user.clone(), password.clone())
        .await
        .expect("signup user");
    let info = login_with_password(server.endpoint.clone(), user.clone(), password.clone())
        .await
        .expect("login user");
    let creator = Client::new("".to_string(), "".to_string(), &info);
    for i in 0..3 {
        let peer = unique_test_user(&format!("sdk-rl-peer-{i}"));
        signup(server.endpoint.clone(), peer.clone(), password.clone())
            .await
            .expect("signup peer");
        creator
            .create_chat(peer)
            .await
            .expect("create conversation");
    }

    let reader = Client::new("".to_string(), "".to_string(), &info);
    let recorder = instrument(&reader, 1000, 3);
    reader
        .sync_conversations(
            None,
            None,
            None,
            None,
            1, // one page per conversation
            false,
            None,
            None,
            None,
            Box::new(SyncRecorder(recorder.clone())),
        )
        .await;

    assert_eq!(recorder.fail_count.load(Ordering::SeqCst), 0);
    assert_eq!(recorder.synced_count.load(Ordering::SeqCst), 3);
    let backoffs = recorder.rate_limited.lock().unwrap().clone();
    assert!(
        !backoffs.is_empty(),
        "the second page in the same second must have been rate limited"
    );
    for (delay_ms, _) in backoffs {
        assert!(
            (1000..=1500).contains(&delay_ms),
            "backend advises 1000ms via Retry-After, got {delay_ms}ms"
        );
    }
    assert_eq!(
        reader.store.chat_list_cooldown_remaining_ms(now_millis()),
        0,
        "a sync that recovered leaves no cool-down behind"
    );
}
