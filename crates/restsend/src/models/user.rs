use super::{conversation::Extra, omit_empty};
use crate::storage::StoreModel;
use restsend_macros::export_wasm_or_ffi;
use serde::{Deserialize, Serialize};
use std::fmt::{Display, Formatter};
use std::str::FromStr;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[export_wasm_or_ffi(#[derive(uniffi::Record)])]
#[serde(rename_all = "camelCase")]
pub struct AuthInfo {
    pub endpoint: String,
    pub user_id: String,
    pub avatar: String,
    pub name: String,
    pub token: String,

    #[serde(default)]
    #[serde(skip_serializing_if = "omit_empty")]
    pub is_staff: bool,

    #[serde(default)]
    #[serde(skip_serializing_if = "omit_empty")]
    pub is_cross_domain: bool,

    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub private_extra: Option<Extra>,
}

impl AuthInfo {
    pub fn new(endpoint: &str, user_id: &str, token: &str) -> Self {
        AuthInfo {
            endpoint: endpoint.to_string(),
            user_id: user_id.to_string(),
            token: token.to_string(),
            name: String::default(),
            avatar: String::default(),
            is_staff: false,
            is_cross_domain: false,
            private_extra: None,
        }
    }
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UserProfile {
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub avatar: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub gender: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub city: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub region: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub country: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub private_extra: Option<Extra>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
#[export_wasm_or_ffi(#[derive(uniffi::Record)])]
pub struct Contact {
    #[serde(default)]
    pub owner_id: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub is_contact: bool,
    #[serde(default)]
    pub is_star: bool,
    #[serde(default)]
    pub is_blocked: bool,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub locale: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub gender: String,
    #[serde(default)]
    pub memo: String,
    #[serde(default)]
    pub extra: Option<Extra>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
#[export_wasm_or_ffi(#[derive(uniffi::Record)])]
pub struct ContactUpdateForm {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_contact: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_star: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_blocked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remark: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
#[export_wasm_or_ffi(#[derive(uniffi::Record)])]
pub struct ContactSettings {
    #[serde(default)]
    pub allow_add_contact: bool,
    #[serde(default)]
    pub require_contact_approval: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
#[export_wasm_or_ffi(#[derive(uniffi::Record)])]
pub struct ContactSettingsUpdateForm {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_add_contact: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_contact_approval: Option<bool>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
#[export_wasm_or_ffi(#[derive(uniffi::Record)])]
pub struct ContactRequest {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub from_user_id: String,
    #[serde(default)]
    pub to_user_id: String,
    #[serde(default)]
    pub from_name: String,
    #[serde(default)]
    pub from_avatar: String,
    #[serde(default)]
    pub to_name: String,
    #[serde(default)]
    pub to_avatar: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
#[export_wasm_or_ffi(#[derive(uniffi::Record)])]
pub struct ContactRequestsResult {
    #[serde(default)]
    pub incoming: Vec<ContactRequest>,
    #[serde(default)]
    pub outgoing: Vec<ContactRequest>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
#[export_wasm_or_ffi(#[derive(uniffi::Record)])]
pub struct ContactAddResult {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub contact: Option<Contact>,
    #[serde(default)]
    pub request: Option<ContactRequest>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
#[export_wasm_or_ffi(#[derive(uniffi::Record)])]
pub struct ListContactsResult {
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub offset: u64,
    #[serde(default)]
    pub limit: u64,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub items: Vec<Contact>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
#[export_wasm_or_ffi(#[derive(uniffi::Record)])]
pub struct User {
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub user_id: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub name: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub avatar: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub public_key: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub remark: String,

    #[serde(skip_serializing_if = "omit_empty")]
    #[serde(default)]
    pub is_contact: bool,

    #[serde(skip_serializing_if = "omit_empty")]
    #[serde(default)]
    pub is_star: bool,

    #[serde(skip_serializing_if = "omit_empty")]
    #[serde(default)]
    pub is_blocked: bool,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub locale: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub city: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub country: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub source: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub created_at: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub gender: String, // f/female, m/male

    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub memo: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default)]
    pub extra: Option<Extra>,

    #[serde(skip_serializing_if = "omit_empty")]
    #[serde(default)]
    pub is_staff: bool,

    #[serde(default)]
    pub cached_at: i64,
    #[serde(default)]
    pub is_partial: bool,
}

impl User {
    pub fn new(user_id: &str) -> Self {
        User {
            user_id: String::from(user_id),
            is_partial: true,
            ..Default::default()
        }
    }
    pub fn merge(&self, user: &User) -> User {
        let mut new_user = self.clone();
        if user.name != self.name {
            new_user.name = user.name.clone();
        }
        if user.avatar != String::default() {
            new_user.avatar = user.avatar.clone();
        }
        if user.public_key != String::default() {
            new_user.public_key = user.public_key.clone();
        }
        if user.remark != String::default() {
            new_user.remark = user.remark.clone();
        }

        new_user.is_contact = user.is_contact;
        new_user.is_star = user.is_star;
        new_user.is_blocked = user.is_blocked;
        new_user.is_staff = user.is_staff;

        new_user.extra = user.extra.clone();
        new_user.memo = user.memo.clone();
        new_user.locale = user.locale.clone();
        new_user.city = user.city.clone();
        new_user.country = user.country.clone();
        new_user.source = user.source.clone();
        new_user.created_at = user.created_at.clone();
        new_user
    }
}

impl FromStr for User {
    type Err = serde_json::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        serde_json::from_str::<User>(s)
    }
}

impl Display for User {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(&serde_json::to_string(self).unwrap_or_default())
    }
}

impl StoreModel for User {
    fn sort_key(&self) -> i64 {
        self.cached_at
    }
}
