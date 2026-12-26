use crate::{
    client::{
        tests::{test_server::LocalTestServer, unique_test_user},
        Client,
    },
    models::{ContactSettingsUpdateForm, ContactUpdateForm},
    services::auth::{login_with_password, signup},
    utils::init_log,
};

#[tokio::test]
async fn test_contacts_crud_and_filters() {
    init_log("WARN".to_string(), false);
    let server = LocalTestServer::start().await;
    let alice_id = unique_test_user("sdk-contact-a");
    let bob_id = unique_test_user("sdk-contact-b");
    let carol_id = unique_test_user("sdk-contact-c");
    for user in [&alice_id, &bob_id, &carol_id] {
        signup(server.endpoint.clone(), user.clone(), "pass-1".to_string())
            .await
            .expect("signup");
    }
    let alice_info = login_with_password(
        server.endpoint.clone(),
        alice_id.clone(),
        "pass-1".to_string(),
    )
    .await
    .expect("login alice");
    let bob_info = login_with_password(
        server.endpoint.clone(),
        bob_id.clone(),
        "pass-1".to_string(),
    )
    .await
    .expect("login bob");
    let carol_info = login_with_password(
        server.endpoint.clone(),
        carol_id.clone(),
        "pass-1".to_string(),
    )
    .await
    .expect("login carol");
    let alice = Client::new("".to_string(), "".to_string(), &alice_info);
    let bob_client = Client::new("".to_string(), "".to_string(), &bob_info);
    let carol_client = Client::new("".to_string(), "".to_string(), &carol_info);

    let settings = bob_client
        .update_contact_settings(ContactSettingsUpdateForm {
            allow_add_contact: Some(true),
            require_contact_approval: Some(false),
        })
        .await
        .expect("bob direct add settings");
    assert!(settings.allow_add_contact);
    assert!(!settings.require_contact_approval);

    let bob = alice
        .update_contact(
            bob_id.clone(),
            ContactUpdateForm {
                is_contact: Some(true),
                is_star: Some(true),
                is_blocked: Some(true),
                remark: Some("Bob Remark".into()),
                source: Some("manual".into()),
            },
        )
        .await
        .expect("direct add bob");
    assert_eq!(bob.user_id, bob_id);
    assert_eq!(bob.remark, "Bob Remark");
    assert!(bob.is_contact && bob.is_star && bob.is_blocked);
    assert_eq!(bob.source, "manual");

    // Carol keeps the default approval policy; adding creates a request.
    let pending = alice
        .add_contact(carol_id.clone(), "Please add me".into())
        .await
        .expect("request carol");
    assert_eq!(pending.status, "pending");
    let request = pending.request.expect("request payload");
    assert_eq!(request.reason, "Please add me");
    assert_eq!(request.from_user_id, alice_id);

    let requests = carol_client
        .list_contact_requests()
        .await
        .expect("carol requests");
    assert_eq!(requests.incoming.len(), 1);
    assert_eq!(requests.incoming[0].reason, "Please add me");
    let accepted = carol_client
        .respond_contact_request(request.id.clone(), true)
        .await
        .expect("accept request");
    assert_eq!(accepted.status, "accepted");

    let carol = alice
        .update_contact(
            carol_id.clone(),
            ContactUpdateForm {
                is_star: Some(false),
                source: Some("import".into()),
                ..Default::default()
            },
        )
        .await
        .expect("update carol");
    assert!(carol.is_contact && !carol.is_star);

    let list = alice
        .list_contacts(0, 1, String::new())
        .await
        .expect("list contacts");
    assert_eq!(list.total, 2);
    assert!(list.has_more);
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].user_id, bob_id);

    let found = alice
        .list_contacts(0, 50, "Bob Remark".into())
        .await
        .expect("search contacts");
    assert_eq!(found.total, 1);
    assert_eq!(found.items[0].user_id, bob_id);

    let updated = alice
        .update_contact(
            bob_id.clone(),
            ContactUpdateForm {
                is_blocked: Some(false),
                remark: Some(String::new()),
                ..Default::default()
            },
        )
        .await
        .expect("patch bob");
    assert!(!updated.is_blocked);
    assert!(updated.remark.is_empty());

    let removed = alice
        .remove_contact(carol_id.clone())
        .await
        .expect("remove carol");
    assert!(!removed.is_contact && !removed.is_star);

    let list = alice
        .list_contacts(0, 50, String::new())
        .await
        .expect("list after remove");
    assert_eq!(list.total, 1);
    assert_eq!(list.items[0].user_id, bob_id);

    // Rejecting a request leaves no contact; disabling adds blocks new requests.
    let rejected_request = bob_client
        .add_contact(carol_id.clone(), "Not now".into())
        .await
        .expect("bob request carol");
    let rejected_id = rejected_request.request.expect("request").id;
    let rejected = carol_client
        .respond_contact_request(rejected_id, false)
        .await
        .expect("reject request");
    assert_eq!(rejected.status, "rejected");
    carol_client
        .update_contact_settings(ContactSettingsUpdateForm {
            allow_add_contact: Some(false),
            require_contact_approval: None,
        })
        .await
        .expect("disable adds");
    assert!(bob_client
        .add_contact(carol_id, "again".into())
        .await
        .is_err());
}

#[tokio::test]
async fn test_get_user() {
    init_log("INFO".to_string(), true);
    let server = LocalTestServer::start().await;

    let user_id = unique_test_user("sdk-user");
    signup(server.endpoint.clone(), user_id.clone(), "pass-1".to_string())
        .await
        .expect("signup user");

    let info = login_with_password(
        server.endpoint.clone(),
        user_id.clone(),
        "pass-1".to_string(),
    )
    .await;
    let c = Client::new("".to_string(), "".to_string(), &info.unwrap());

    let user = c.get_user(user_id.clone(), false).await;
    match user {
        Some(u) => {
            assert_eq!(u.user_id, user_id.as_str());
            assert_eq!(u.is_partial, true);
        }
        None => {
            assert!(false);
        }
    }
    let user = c.get_user(user_id.clone(), true).await;
    match user {
        Some(u) => {
            assert_eq!(u.user_id, user_id.as_str());
            assert_eq!(u.is_partial, false);
        }
        None => {
            assert!(false);
        }
    }
}
