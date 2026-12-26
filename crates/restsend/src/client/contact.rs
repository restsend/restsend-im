use super::Client;
use crate::models::{
    Contact, ContactAddResult, ContactRequest, ContactRequestsResult, ContactSettings,
    ContactSettingsUpdateForm, ContactUpdateForm, ListContactsResult,
};
use crate::services::user::{
    add_contact, cancel_contact_request, get_contact_settings, list_contact_requests,
    list_contacts, remove_contact, respond_contact_request, update_contact,
    update_contact_settings,
};
use crate::Result;
use restsend_macros::export_wasm_or_ffi;

#[export_wasm_or_ffi]
impl Client {
    /// List the current user's contacts, newest/starred first.
    pub async fn list_contacts(
        &self,
        offset: u32,
        limit: u32,
        keyword: String,
    ) -> Result<ListContactsResult> {
        list_contacts(
            &self.endpoint,
            &self.token,
            offset,
            limit,
            keyword.trim(),
        )
        .await
    }

    /// Update contact fields (contact flag, star, block, remark, source).
    pub async fn update_contact(
        &self,
        user_id: String,
        form: ContactUpdateForm,
    ) -> Result<Contact> {
        update_contact(&self.endpoint, &self.token, &user_id, &form).await
    }

    /// Add a contact; the server may return a pending request when approval is required.
    pub async fn add_contact(&self, user_id: String, reason: String) -> Result<ContactAddResult> {
        add_contact(&self.endpoint, &self.token, &user_id, &reason).await
    }

    /// Remove a contact while preserving the target user profile.
    pub async fn remove_contact(&self, user_id: String) -> Result<Contact> {
        remove_contact(&self.endpoint, &self.token, &user_id).await
    }

    pub async fn get_contact_settings(&self) -> Result<ContactSettings> {
        get_contact_settings(&self.endpoint, &self.token).await
    }

    pub async fn update_contact_settings(
        &self,
        form: ContactSettingsUpdateForm,
    ) -> Result<ContactSettings> {
        update_contact_settings(&self.endpoint, &self.token, &form).await
    }

    pub async fn list_contact_requests(&self) -> Result<ContactRequestsResult> {
        list_contact_requests(&self.endpoint, &self.token).await
    }

    pub async fn respond_contact_request(
        &self,
        request_id: String,
        accept: bool,
    ) -> Result<ContactRequest> {
        respond_contact_request(&self.endpoint, &self.token, &request_id, accept).await
    }

    pub async fn cancel_contact_request(&self, request_id: String) -> Result<ContactRequest> {
        cancel_contact_request(&self.endpoint, &self.token, &request_id).await
    }
}
