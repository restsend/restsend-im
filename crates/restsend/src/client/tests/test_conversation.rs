use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU32},
        Arc, Mutex,
    },
    time::Duration,
};

use crate::{
    callback,
    client::{
        tests::{test_client::TestCallbackImpl, test_server::LocalTestServer, unique_test_user},
        Client,
    },
    services::auth::{login_with_password, signup},
    utils::{check_until, init_log},
};

#[tokio::test]
async fn test_conversation_source_roundtrip_update_and_clear() {
    init_log("WARN".to_string(), false);
    let server = LocalTestServer::start().await;
    let alice = unique_test_user("sdk-source-a");
    let bob = unique_test_user("sdk-source-b");
    signup(server.endpoint.clone(), alice.clone(), "pass-1".to_string())
        .await
        .expect("signup alice");
    signup(server.endpoint.clone(), bob.clone(), "pass-1".to_string())
        .await
        .expect("signup bob");
    let info = login_with_password(server.endpoint.clone(), alice.clone(), "pass-1".to_string())
        .await
        .expect("login alice");
    let client = Client::new("".to_string(), "".to_string(), &info);
    let topic_id = client
        .create_chat(bob)
        .await
        .expect("create chat")
        .topic_id;

    let updated = client
        .set_conversation_source(topic_id.clone(), " whatsapp ".to_string())
        .await
        .expect("set source");
    assert_eq!(updated.source, "whatsapp");
    let cached = client
        .get_conversation(topic_id.clone())
        .await
        .expect("cached conversation");
    assert_eq!(cached.source, "whatsapp");

    let cleared = client
        .set_conversation_source(topic_id, "   ".to_string())
        .await
        .expect("clear source");
    assert_eq!(cleared.source, "");
}

#[tokio::test]
async fn test_sync_conversations_paginates_many_conversations() {
    init_log("WARN".to_string(), false);
    let server = LocalTestServer::start().await;
    let user_a = unique_test_user("sdk-page-a");
    let password = "pass-1".to_string();
    signup(server.endpoint.clone(), user_a.clone(), password.clone())
        .await
        .expect("signup user a");
    let info = login_with_password(server.endpoint.clone(), user_a.clone(), password.clone())
        .await
        .expect("login user a");
    let creator = Client::new("".to_string(), "".to_string(), &info);

    for i in 0..5 {
        let peer = unique_test_user(&format!("sdk-page-peer-{i}"));
        signup(server.endpoint.clone(), peer.clone(), password.clone())
            .await
            .expect("signup peer");
        creator
            .create_chat(peer)
            .await
            .expect("create peer conversation");
    }

    struct SyncCallback {
        success: Arc<AtomicBool>,
        failed: Arc<AtomicBool>,
        count: Arc<AtomicU32>,
    }
    impl callback::SyncConversationsCallback for SyncCallback {
        fn on_success(
            &self,
            _updated_at: String,
            _last_removed_at: Option<String>,
            count: u32,
            _total: u32,
        ) {
            self.success
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.count
                .store(count, std::sync::atomic::Ordering::Relaxed);
        }
        fn on_fail(&self, _e: crate::Error) {
            self.failed
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    let reader = Client::new("".to_string(), "".to_string(), &info);
    let success = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicU32::new(0));
    reader
        .sync_conversations(
            None,
            None,
            None,
            None,
            2, // force multiple remote pages
            false,
            None,
            None,
            None,
            Box::new(SyncCallback {
                success: success.clone(),
                failed: failed.clone(),
                count: count.clone(),
            }),
        )
        .await;
    assert!(success.load(std::sync::atomic::Ordering::Relaxed));
    assert!(!failed.load(std::sync::atomic::Ordering::Relaxed));
    // Every page is loaded; the old cursor logic repeated the first page forever.
    assert_eq!(count.load(std::sync::atomic::Ordering::Relaxed), 5);
    let cached = reader.list_cached_conversations(100).await.unwrap();
    assert_eq!(cached.len(), 5);
}

#[tokio::test]
async fn test_sync_conversations() {
    init_log("INFO".to_string(), true);
    let server = LocalTestServer::start().await;
    let user_a = unique_test_user("sdk-conv-a");
    let user_b = unique_test_user("sdk-conv-b");
    let password = "pass-1".to_string();

    signup(server.endpoint.clone(), user_a.clone(), password.clone())
        .await
        .expect("signup user a");

    signup(server.endpoint.clone(), user_b.clone(), password.clone())
        .await
        .expect("signup user b");

    let info = login_with_password(server.endpoint.clone(), user_a.clone(), password)
        .await
        .expect("login failed");

    let vivian_1 = Client::new("".to_string(), "".to_string(), &info);

    let vivian1_callback = Box::new(TestCallbackImpl {
        is_connected: Arc::new(AtomicBool::new(false)),
        last_topic_id: Arc::new(Mutex::new("".to_string())),
        is_recv_message: Arc::new(AtomicBool::new(false)),
        recv_message_count: Arc::new(AtomicI64::new(0)),
        is_update_conversation: Arc::new(AtomicBool::new(false)),
    });

    vivian_1.set_callback(Some(vivian1_callback));

    vivian_1.connect().await;
    check_until(Duration::from_secs(3), || {
        vivian_1.connection_status() == "connected"
    })
    .await
    .unwrap();

    struct TestSyncConversationCallbackImpl {
        sync_count: AtomicU32,
    }

    impl callback::SyncConversationsCallback for TestSyncConversationCallbackImpl {
        fn on_success(
            &self,
            updated_at: String,
            last_removed_at: Option<String>,
            count: u32,
            total: u32,
        ) {
            log::info!(
                "on_success updated_at: {} last_removed_at: {:?} count: {count} total: {total}",
                updated_at,
                last_removed_at,
            );
            self.sync_count
                .store(count, std::sync::atomic::Ordering::Relaxed);
        }
        fn on_fail(&self, reason: crate::Error) {
            panic!("on_fail {:?}", reason);
        }
    }

    let topic_id = vivian_1.create_chat(user_b).await.unwrap().topic_id;

    let vivian_2 = Client::new("".to_string(), "".to_string(), &info);

    struct TestRemovedCallbackImpl {
        pub removed_topic_ids: Arc<Mutex<HashSet<String>>>,
    }
    struct TestCountableCallbackImpl {}

    impl callback::RsCallback for TestRemovedCallbackImpl {
        fn on_conversation_removed(&self, conversation_id: String) {
            log::info!("on_conversation_removed: {}", conversation_id);
            self.removed_topic_ids
                .lock()
                .unwrap()
                .insert(conversation_id);
        }
    }

    impl callback::CountableCallback for TestCountableCallbackImpl {
        fn is_countable(&self, content: crate::models::Content) -> bool {
            content.content_type == "text"
        }
    }
    let removed_topic_ids = Arc::new(Mutex::new(HashSet::new()));
    let vivian2_callback = Box::new(TestRemovedCallbackImpl {
        removed_topic_ids: removed_topic_ids.clone(),
    });

    vivian_2.set_callback(Some(vivian2_callback));

    vivian_2.connect().await;
    check_until(Duration::from_secs(3), || {
        vivian_2.connection_status() == "connected"
    })
    .await
    .unwrap();

    vivian_1.remove_conversation(topic_id.clone()).await;

    log::info!("must removed: {}", topic_id);
    check_until(Duration::from_secs(2), || {
        removed_topic_ids.lock().unwrap().contains(&topic_id)
    })
    .await
    .unwrap();

    let vivian2_callback = Box::new(TestSyncConversationCallbackImpl {
        sync_count: AtomicU32::new(0),
    });

    let removed_topic_ids = Arc::new(Mutex::new(HashSet::new()));
    let vivian_3 = Client::new("".to_string(), "".to_string(), &info);
    let vivian3_callback = Box::new(TestRemovedCallbackImpl {
        removed_topic_ids: removed_topic_ids.clone(),
    });

    let vivian3_countable_callback = Box::new(TestCountableCallbackImpl {});

    vivian_3.set_callback(Some(vivian3_callback));
    vivian_3.set_countable_callback(Some(vivian3_countable_callback));
    vivian_3
        .sync_conversations(
            None,
            None,
            None,
            None,
            0,
            true,
            None,
            None,
            None,
            vivian2_callback,
        )
        .await;
    assert!(!removed_topic_ids.lock().unwrap().contains(&topic_id));

    let unread_count = vivian_3.get_unread_count().await;
    assert_eq!(unread_count, 0);
}
