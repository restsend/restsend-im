use super::api_call;
use crate::Result;
use crate::{
    models::{
        Contact, ContactAddResult, ContactRequest, ContactRequestsResult, ContactSettings,
        ContactSettingsUpdateForm, ContactUpdateForm, ListContactsResult, User,
    },
    utils::now_millis,
};

fn normalize_contact_avatar(endpoint: &str, contact: &mut Contact) {
    if !contact.avatar.is_empty() && !contact.avatar.starts_with("http") {
        contact.avatar = format!("{}{}", endpoint.trim_end_matches('/'), contact.avatar);
    }
}

fn normalize_request_avatars(endpoint: &str, request: &mut ContactRequest) {
    if !request.from_avatar.is_empty() && !request.from_avatar.starts_with("http") {
        request.from_avatar = format!("{}{}", endpoint.trim_end_matches('/'), request.from_avatar);
    }
    if !request.to_avatar.is_empty() && !request.to_avatar.starts_with("http") {
        request.to_avatar = format!("{}{}", endpoint.trim_end_matches('/'), request.to_avatar);
    }
}

pub async fn list_contacts(
    endpoint: &str,
    token: &str,
    offset: u32,
    limit: u32,
    keyword: &str,
) -> Result<ListContactsResult> {
    let data = serde_json::json!({
        "offset": offset,
        "limit": limit,
        "keyword": keyword,
    })
    .to_string();
    api_call(endpoint, "/contacts/list", token, Some(data))
        .await
        .map(|mut result: ListContactsResult| {
            result
                .items
                .iter_mut()
                .for_each(|contact| normalize_contact_avatar(endpoint, contact));
            result
        })
}

pub async fn update_contact(
    endpoint: &str,
    token: &str,
    user_id: &str,
    form: &ContactUpdateForm,
) -> Result<Contact> {
    let data = serde_json::to_string(form).unwrap_or_else(|_| "{}".to_string());
    api_call(
        endpoint,
        &format!("/contacts/update/{}", user_id),
        token,
        Some(data),
    )
    .await
    .map(|mut contact: Contact| {
        normalize_contact_avatar(endpoint, &mut contact);
        contact
    })
}

pub async fn remove_contact(endpoint: &str, token: &str, user_id: &str) -> Result<Contact> {
    api_call(
        endpoint,
        &format!("/contacts/remove/{}", user_id),
        token,
        None,
    )
    .await
    .map(|mut contact: Contact| {
        normalize_contact_avatar(endpoint, &mut contact);
        contact
    })
}

pub async fn get_contact_settings(
    endpoint: &str,
    token: &str,
) -> Result<ContactSettings> {
    api_call(
        endpoint,
        "/contacts/settings/get",
        token,
        None,
    )
    .await
}

pub async fn update_contact_settings(
    endpoint: &str,
    token: &str,
    form: &ContactSettingsUpdateForm,
) -> Result<ContactSettings> {
    let data = serde_json::to_string(form).unwrap_or_else(|_| "{}".to_string());
    api_call(
        endpoint,
        "/contacts/settings/update",
        token,
        Some(data),
    )
    .await
}

pub async fn add_contact(
    endpoint: &str,
    token: &str,
    user_id: &str,
    reason: &str,
) -> Result<ContactAddResult> {
    let data = serde_json::json!({ "reason": reason }).to_string();
    api_call(
        endpoint,
        &format!("/contacts/add/{}", user_id),
        token,
        Some(data),
    )
    .await
    .map(|mut result: ContactAddResult| {
        if let Some(contact) = result.contact.as_mut() {
            normalize_contact_avatar(endpoint, contact);
        }
        if let Some(request) = result.request.as_mut() {
            normalize_request_avatars(endpoint, request);
        }
        result
    })
}

pub async fn list_contact_requests(
    endpoint: &str,
    token: &str,
) -> Result<ContactRequestsResult> {
    api_call(endpoint, "/contacts/requests/list", token, None)
        .await
        .map(|mut result: ContactRequestsResult| {
            result
                .incoming
                .iter_mut()
                .for_each(|request| normalize_request_avatars(endpoint, request));
            result
                .outgoing
                .iter_mut()
                .for_each(|request| normalize_request_avatars(endpoint, request));
            result
        })
}

pub async fn respond_contact_request(
    endpoint: &str,
    token: &str,
    request_id: &str,
    accept: bool,
) -> Result<ContactRequest> {
    let data = serde_json::json!({ "accept": accept }).to_string();
    api_call(
        endpoint,
        &format!("/contacts/requests/respond/{}", request_id),
        token,
        Some(data),
    )
    .await
    .map(|mut request: ContactRequest| {
        normalize_request_avatars(endpoint, &mut request);
        request
    })
}

pub async fn cancel_contact_request(
    endpoint: &str,
    token: &str,
    request_id: &str,
) -> Result<ContactRequest> {
    api_call(
        endpoint,
        &format!("/contacts/requests/cancel/{}", request_id),
        token,
        None,
    )
    .await
    .map(|mut request: ContactRequest| {
        normalize_request_avatars(endpoint, &mut request);
        request
    })
}

pub async fn get_user(endpoint: &str, token: &str, user_id: &str) -> Result<User> {
    api_call(endpoint, &format!("/profile/{}", user_id), token, None)
        .await
        .map(|mut user: User| {
            user.cached_at = now_millis();
            if !user.avatar.is_empty() && !user.avatar.starts_with("http") {
                user.avatar = format!("{}{}", endpoint.trim_end_matches('/'), user.avatar);
            }
            user
        })
}

pub async fn get_users(endpoint: &str, token: &str, user_ids: Vec<String>) -> Result<Vec<User>> {
    let data = serde_json::json!({
        "ids": user_ids,
    })
    .to_string();

    api_call(endpoint, "/profile", token, Some(data))
        .await
        .map(|mut users: Vec<User>| {
            users.iter_mut().for_each(|user| {
                user.cached_at = now_millis();
                if !user.avatar.is_empty() && !user.avatar.starts_with("http") {
                    user.avatar = format!("{}{}", endpoint.trim_end_matches('/'), user.avatar);
                }
            });
            users
        })
}

pub async fn set_user_block(endpoint: &str, token: &str, user_id: &str, block: bool) -> Result<()> {
    let action = if block { "block" } else { "unblock" };
    api_call(endpoint, &format!("/{}/{}", action, user_id), token, None)
        .await
        .map(|_: bool| ())
}

pub async fn set_user_remark(
    endpoint: &str,
    token: &str,
    user_id: &str,
    remark: &str,
) -> Result<()> {
    let data = serde_json::json!({ "remark": remark }).to_string();
    api_call(
        endpoint,
        &format!("/relation/{}", user_id),
        token,
        Some(data),
    )
    .await
    .map(|_: bool| ())
}

pub async fn set_user_star(
    endpoint: &str,
    token: &str,
    user_id: &str,
    favorite: bool,
) -> Result<()> {
    let data = serde_json::json!({ "favorite": favorite }).to_string();
    api_call(
        endpoint,
        &format!("/relation/{}", user_id),
        token,
        Some(data),
    )
    .await
    .map(|_: bool| ())
}

pub async fn set_user_contact(
    endpoint: &str,
    token: &str,
    user_id: &str,
    contact: bool,
) -> Result<()> {
    let data = serde_json::json!({ "isContact": contact }).to_string();
    api_call(
        endpoint,
        &format!("/relation/{}", user_id),
        token,
        Some(data),
    )
    .await
    .map(|_: bool| ())
}

pub async fn update_user_profile(
    endpoint: &str,
    token: &str,
    display_name: Option<&str>,
    avatar: Option<&str>,
) -> Result<()> {
    let mut data = serde_json::Map::new();
    if let Some(name) = display_name.filter(|v| !v.trim().is_empty()) {
        data.insert("displayName".into(), serde_json::json!(name.trim()));
    }
    if let Some(avatar) = avatar.filter(|v| !v.trim().is_empty()) {
        data.insert("avatar".into(), serde_json::json!(avatar.trim()));
    }
    if data.is_empty() {
        return Ok(());
    }
    api_call::<bool>(
        endpoint,
        "/profile/update",
        token,
        Some(serde_json::Value::Object(data).to_string()),
    )
    .await
    .map(|_| ())
}

pub async fn set_allow_guest_chat(endpoint: &str, token: &str, allowed: bool) -> Result<()> {
    let data = serde_json::json!({ "allowGuest": allowed }).to_string();
    api_call(endpoint, "/profile/update", token, Some(data))
        .await
        .map(|_: bool| ())
}
