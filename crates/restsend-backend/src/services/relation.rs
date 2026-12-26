use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, Condition, DatabaseConnection, EntityTrait,
    IntoActiveModel, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
};
use std::collections::HashMap;

use crate::entity::{contact_request, contact_setting, relation, user};
use crate::services::{DomainError, DomainResult};
use crate::{
    Contact, ContactAddResult, ContactRequest, ContactRequestsResult, ContactSettings,
    ContactSettingsUpdateForm, ContactUpdateForm, OpenApiRelationEditForm, Relation,
};

const MAX_CONTACT_KEYWORD_LEN: usize = 128;
const MAX_CONTACT_REMARK_LEN: usize = 512;
const MAX_CONTACT_SOURCE_LEN: usize = 128;
const MAX_CONTACT_REASON_LEN: usize = 512;

#[derive(Clone)]
pub struct RelationService {
    db: DatabaseConnection,
}

impl RelationService {
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }

    pub async fn update_relation(
        &self,
        owner_id: &str,
        target_id: &str,
        form: OpenApiRelationEditForm,
    ) -> DomainResult<Relation> {
        if owner_id.trim().is_empty() || target_id.trim().is_empty() {
            return Err(DomainError::Validation(
                "owner_id and target_id are required".to_string(),
            ));
        }

        let now = Utc::now().to_rfc3339();
        let existing = relation::Entity::find_by_id((owner_id.to_string(), target_id.to_string()))
            .one(&self.db)
            .await?;

        let updated = if let Some(existing) = existing {
            let mut active = existing.into_active_model();
            if let Some(v) = form.is_contact {
                active.is_contact = Set(v);
            }
            if let Some(v) = form.is_star {
                active.is_star = Set(v);
            }
            if let Some(v) = form.is_blocked {
                active.is_blocked = Set(v);
            }
            if let Some(v) = form.remark {
                active.remark = Set(v);
            }
            if !form.source.is_empty() {
                active.source = Set(form.source);
            }
            active.updated_at = Set(now);
            active.update(&self.db).await?
        } else {
            let rel = Relation {
                owner_id: owner_id.to_string(),
                target_id: target_id.to_string(),
                is_contact: form.is_contact.unwrap_or(false),
                is_star: form.is_star.unwrap_or(false),
                is_blocked: form.is_blocked.unwrap_or(false),
                remark: form.remark.unwrap_or_default(),
                source: form.source,
            };
            let active: relation::ActiveModel = (rel, now.as_str()).into();
            active.insert(&self.db).await?
        };

        Ok(updated.into())
    }

    fn validate_contact_text(name: &str, value: &str, max_len: usize) -> DomainResult<()> {
        if value.len() > max_len || value.chars().any(|ch| ch.is_control()) {
            return Err(DomainError::Validation(format!("{name} is invalid")));
        }
        Ok(())
    }

    async fn build_contacts(
        &self,
        rows: Vec<relation::Model>,
    ) -> DomainResult<Vec<Contact>> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<String> = rows.iter().map(|row| row.target_id.clone()).collect();
        let users = user::Entity::find()
            .filter(user::Column::UserId.is_in(ids))
            .all(&self.db)
            .await?;
        let mut by_id: HashMap<String, user::Model> = users
            .into_iter()
            .map(|row| (row.user_id.clone(), row))
            .collect();
        Ok(rows
            .into_iter()
            .map(|rel| {
                let profile = by_id.remove(&rel.target_id);
                let name = profile
                    .as_ref()
                    .map(|u| {
                        if u.display_name.trim().is_empty() {
                            u.user_id.clone()
                        } else {
                            u.display_name.clone()
                        }
                    })
                    .unwrap_or_else(|| rel.target_id.clone());
                Contact {
                    owner_id: rel.owner_id,
                    user_id: rel.target_id,
                    name,
                    avatar: profile
                        .as_ref()
                        .map(|u| u.avatar.clone())
                        .unwrap_or_default(),
                    remark: rel.remark,
                    is_contact: rel.is_contact,
                    is_star: rel.is_star,
                    is_blocked: rel.is_blocked,
                    source: rel.source,
                    updated_at: rel.updated_at,
                    locale: profile
                        .as_ref()
                        .map(|u| u.locale.clone())
                        .unwrap_or_default(),
                    city: profile
                        .as_ref()
                        .map(|u| u.city.clone())
                        .unwrap_or_default(),
                    country: profile
                        .as_ref()
                        .map(|u| u.country.clone())
                        .unwrap_or_default(),
                    gender: profile
                        .as_ref()
                        .map(|u| u.gender.clone())
                        .unwrap_or_default(),
                    memo: String::new(),
                    extra: None,
                }
            })
            .collect())
    }

    /// Paginated contact list for `owner_id`. Contacts are ordered with starred
    /// contacts first, then most recently updated, then user id for stable pages.
    pub async fn list_contacts(
        &self,
        owner_id: &str,
        offset: u64,
        limit: u64,
        keyword: &str,
        source: &str,
    ) -> DomainResult<(Vec<Contact>, u64)> {
        let keyword = keyword.trim();
        let source = source.trim();
        Self::validate_contact_text("keyword", keyword, MAX_CONTACT_KEYWORD_LEN)?;
        Self::validate_contact_text("source", source, MAX_CONTACT_SOURCE_LEN)?;
        if source.len() > MAX_CONTACT_SOURCE_LEN {
            return Err(DomainError::Validation("source is too long".to_string()));
        }
        let limit = limit.clamp(1, 1000);

        let matching_users: Vec<String> = if keyword.is_empty() {
            Vec::new()
        } else {
            user::Entity::find()
                .filter(user::Column::Enabled.eq(true))
                .filter(
                    Condition::any()
                        .add(user::Column::UserId.contains(keyword))
                        .add(user::Column::DisplayName.contains(keyword)),
                )
                .select_only()
                .column(user::Column::UserId)
                .limit(2000)
                .into_tuple::<String>()
                .all(&self.db)
                .await?
        };

        let build_query = || {
            let mut query = relation::Entity::find()
                .filter(relation::Column::OwnerId.eq(owner_id.to_string()))
                .filter(relation::Column::IsContact.eq(true));
            if !source.is_empty() {
                query = query.filter(relation::Column::Source.eq(source.to_string()));
            }
            if !keyword.is_empty() {
                let mut condition = Condition::any()
                    .add(relation::Column::Remark.contains(keyword.to_string()))
                    .add(relation::Column::Source.contains(keyword.to_string()))
                    .add(relation::Column::TargetId.contains(keyword.to_string()));
                if !matching_users.is_empty() {
                    condition = condition.add(
                        relation::Column::TargetId.is_in(matching_users.iter().cloned()),
                    );
                }
                query = query.filter(condition);
            }
            query
        };

        let total = build_query().count(&self.db).await?;
        let rows = build_query()
            .order_by_desc(relation::Column::IsStar)
            .order_by_desc(relation::Column::UpdatedAt)
            .order_by_asc(relation::Column::TargetId)
            .offset(offset)
            .limit(limit)
            .all(&self.db)
            .await?;
        let items = self.build_contacts(rows).await?;
        Ok((items, total))
    }

    pub async fn get_contact(&self, owner_id: &str, user_id: &str) -> DomainResult<Contact> {
        let row = relation::Entity::find_by_id((owner_id.to_string(), user_id.to_string()))
            .one(&self.db)
            .await?
            .ok_or(DomainError::NotFound)?;
        self.build_contacts(vec![row])
            .await?
            .into_iter()
            .next()
            .ok_or(DomainError::NotFound)
    }

    /// Update a contact relation, creating it if needed. Validates that the
    /// target user exists and that caller-provided text is bounded.
    pub async fn update_contact(
        &self,
        owner_id: &str,
        target_id: &str,
        mut form: ContactUpdateForm,
    ) -> DomainResult<Contact> {
        if owner_id.trim().is_empty() || target_id.trim().is_empty() {
            return Err(DomainError::Validation(
                "owner_id and target_id are required".to_string(),
            ));
        }
        if owner_id == target_id {
            return Err(DomainError::Validation(
                "owner_id and target_id cannot be the same".to_string(),
            ));
        }
        if let Some(remark) = form.remark.as_deref() {
            Self::validate_contact_text("remark", remark.trim(), MAX_CONTACT_REMARK_LEN)?;
        }
        if let Some(source) = form.source.as_deref() {
            Self::validate_contact_text("source", source.trim(), MAX_CONTACT_SOURCE_LEN)?;
        }
        let target = user::Entity::find_by_id(target_id.to_string())
            .one(&self.db)
            .await?
            .ok_or(DomainError::NotFound)?;
        if !target.enabled {
            return Err(DomainError::Forbidden);
        }
        if form.is_star == Some(true) && form.is_contact.is_none() {
            form.is_contact = Some(true);
        }
        if form.is_contact == Some(false) && form.is_star.is_none() {
            form.is_star = Some(false);
        }

        let now = Utc::now().to_rfc3339();
        let existing =
            relation::Entity::find_by_id((owner_id.to_string(), target_id.to_string()))
                .one(&self.db)
                .await?;
        let already_contact = existing.as_ref().is_some_and(|row| row.is_contact);
        if form.is_contact == Some(true) && !already_contact {
            let settings = self.get_contact_settings(target_id).await?;
            if !settings.allow_add_contact {
                return Err(DomainError::Forbidden);
            }
            if settings.require_contact_approval {
                return Err(DomainError::Validation(
                    "contact requires approval; send a contact request".to_string(),
                ));
            }
        }
        if let Some(existing) = existing {
            let mut active = existing.into_active_model();
            if let Some(v) = form.is_contact {
                active.is_contact = Set(v);
            }
            if let Some(v) = form.is_star {
                active.is_star = Set(v);
            }
            if let Some(v) = form.is_blocked {
                active.is_blocked = Set(v);
            }
            if let Some(v) = form.remark {
                active.remark = Set(v.trim().to_string());
            }
            if let Some(v) = form.source {
                active.source = Set(v.trim().to_string());
            }
            active.updated_at = Set(now);
            active.update(&self.db).await?;
        } else {
            let relation = crate::Relation {
                owner_id: owner_id.to_string(),
                target_id: target_id.to_string(),
                is_contact: form.is_contact.unwrap_or(false),
                is_star: form.is_star.unwrap_or(false),
                is_blocked: form.is_blocked.unwrap_or(false),
                remark: form.remark.unwrap_or_default().trim().to_string(),
                source: form.source.unwrap_or_default().trim().to_string(),
            };
            let active: relation::ActiveModel = (&relation, now.as_str()).into();
            active.insert(&self.db).await?;
        }
        self.get_contact(owner_id, target_id).await
    }

    async fn ensure_contact_relation(
        &self,
        owner_id: &str,
        target_id: &str,
        source: &str,
    ) -> DomainResult<()> {
        let now = Utc::now().to_rfc3339();
        if let Some(existing) =
            relation::Entity::find_by_id((owner_id.to_string(), target_id.to_string()))
                .one(&self.db)
                .await?
        {
            let source_empty = existing.source.is_empty();
            let mut active = existing.into_active_model();
            active.is_contact = Set(true);
            if source_empty {
                active.source = Set(source.to_string());
            }
            active.updated_at = Set(now);
            active.update(&self.db).await?;
        } else {
            let relation = crate::Relation {
                owner_id: owner_id.to_string(),
                target_id: target_id.to_string(),
                is_contact: true,
                is_star: false,
                is_blocked: false,
                remark: String::new(),
                source: source.to_string(),
            };
            let active: relation::ActiveModel = (&relation, now.as_str()).into();
            active.insert(&self.db).await?;
        }
        Ok(())
    }

    pub async fn get_contact_settings(&self, user_id: &str) -> DomainResult<ContactSettings> {
        let row = contact_setting::Entity::find_by_id(user_id.to_string())
            .one(&self.db)
            .await?;
        Ok(row
            .map(|model| ContactSettings {
                allow_add_contact: model.allow_add_contact,
                require_contact_approval: model.require_contact_approval,
            })
            .unwrap_or_default())
    }

    pub async fn update_contact_settings(
        &self,
        user_id: &str,
        form: ContactSettingsUpdateForm,
    ) -> DomainResult<ContactSettings> {
        let now = Utc::now().to_rfc3339();
        let existing = contact_setting::Entity::find_by_id(user_id.to_string())
            .one(&self.db)
            .await?;
        if let Some(existing) = existing {
            let mut active = existing.into_active_model();
            if let Some(value) = form.allow_add_contact {
                active.allow_add_contact = Set(value);
            }
            if let Some(value) = form.require_contact_approval {
                active.require_contact_approval = Set(value);
            }
            active.updated_at = Set(now);
            active.update(&self.db).await?;
        } else {
            let defaults = ContactSettings::default();
            let active = contact_setting::ActiveModel {
                user_id: Set(user_id.to_string()),
                allow_add_contact: Set(form
                    .allow_add_contact
                    .unwrap_or(defaults.allow_add_contact)),
                require_contact_approval: Set(form
                    .require_contact_approval
                    .unwrap_or(defaults.require_contact_approval)),
                updated_at: Set(now),
            };
            active.insert(&self.db).await?;
        }
        self.get_contact_settings(user_id).await
    }

    async fn build_contact_requests(
        &self,
        rows: Vec<contact_request::Model>,
    ) -> DomainResult<Vec<ContactRequest>> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let mut ids: Vec<String> = Vec::new();
        for row in &rows {
            if !ids.contains(&row.from_user_id) {
                ids.push(row.from_user_id.clone());
            }
            if !ids.contains(&row.to_user_id) {
                ids.push(row.to_user_id.clone());
            }
        }
        let users = user::Entity::find()
            .filter(user::Column::UserId.is_in(ids))
            .all(&self.db)
            .await?;
        let mut profiles: HashMap<String, user::Model> = users
            .into_iter()
            .map(|row| (row.user_id.clone(), row))
            .collect();
        let name_of = |id: &str, profiles: &mut HashMap<String, user::Model>| {
            profiles
                .get(id)
                .map(|u| {
                    if u.display_name.trim().is_empty() {
                        u.user_id.clone()
                    } else {
                        u.display_name.clone()
                    }
                })
                .unwrap_or_else(|| id.to_string())
        };
        let avatar_of = |id: &str, profiles: &mut HashMap<String, user::Model>| {
            profiles
                .get(id)
                .map(|u| u.avatar.clone())
                .unwrap_or_default()
        };
        Ok(rows
            .into_iter()
            .map(|row| ContactRequest {
                from_name: name_of(&row.from_user_id, &mut profiles),
                from_avatar: avatar_of(&row.from_user_id, &mut profiles),
                to_name: name_of(&row.to_user_id, &mut profiles),
                to_avatar: avatar_of(&row.to_user_id, &mut profiles),
                id: row.id,
                from_user_id: row.from_user_id,
                to_user_id: row.to_user_id,
                reason: row.reason,
                status: row.status,
                created_at: row.created_at,
                updated_at: row.updated_at,
            })
            .collect())
    }

    /// Add a contact target respecting their privacy policy. Returns either an
    /// immediately-created contact or a pending request that needs approval.
    pub async fn add_contact(
        &self,
        from_user_id: &str,
        to_user_id: &str,
        reason: &str,
    ) -> DomainResult<ContactAddResult> {
        if from_user_id.trim().is_empty() || to_user_id.trim().is_empty() {
            return Err(DomainError::Validation(
                "from_user_id and to_user_id are required".to_string(),
            ));
        }
        if from_user_id == to_user_id {
            return Err(DomainError::Validation(
                "cannot add yourself as a contact".to_string(),
            ));
        }
        let reason = reason.trim();
        if reason.len() > MAX_CONTACT_REASON_LEN
            || reason
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
        {
            return Err(DomainError::Validation("invalid reason".to_string()));
        }
        let target = user::Entity::find_by_id(to_user_id.to_string())
            .one(&self.db)
            .await?
            .ok_or(DomainError::NotFound)?;
        if !target.enabled {
            return Err(DomainError::Forbidden);
        }
        if self.is_blocked(to_user_id, from_user_id).await?
            || self.is_blocked(from_user_id, to_user_id).await?
        {
            return Err(DomainError::Forbidden);
        }
        if let Some(existing) =
            relation::Entity::find_by_id((from_user_id.to_string(), to_user_id.to_string()))
                .one(&self.db)
                .await?
        {
            if existing.is_contact {
                let contact = self.get_contact(from_user_id, to_user_id).await?;
                return Ok(ContactAddResult {
                    status: "contact".to_string(),
                    contact: Some(contact),
                    request: None,
                });
            }
        }
        let settings = self.get_contact_settings(to_user_id).await?;
        if !settings.allow_add_contact {
            return Err(DomainError::Forbidden);
        }
        if !settings.require_contact_approval {
            self.ensure_contact_relation(from_user_id, to_user_id, "direct")
                .await?;
            self.ensure_contact_relation(to_user_id, from_user_id, "direct")
                .await?;
            let contact = self.get_contact(from_user_id, to_user_id).await?;
            return Ok(ContactAddResult {
                status: "contact".to_string(),
                contact: Some(contact),
                request: None,
            });
        }

        let now = Utc::now().to_rfc3339();
        let existing_pending = contact_request::Entity::find()
            .filter(contact_request::Column::FromUserId.eq(from_user_id.to_string()))
            .filter(contact_request::Column::ToUserId.eq(to_user_id.to_string()))
            .filter(contact_request::Column::Status.eq("pending"))
            .one(&self.db)
            .await?;
        let row = if let Some(existing) = existing_pending {
            let mut active = existing.into_active_model();
            active.reason = Set(reason.to_string());
            active.updated_at = Set(now);
            active.update(&self.db).await?
        } else {
            let row = contact_request::Model {
                id: format!("request-{}", uuid::Uuid::new_v4().simple()),
                from_user_id: from_user_id.to_string(),
                to_user_id: to_user_id.to_string(),
                reason: reason.to_string(),
                status: "pending".to_string(),
                created_at: now.clone(),
                updated_at: now,
            };
            let active = contact_request::ActiveModel {
                id: Set(row.id.clone()),
                from_user_id: Set(row.from_user_id.clone()),
                to_user_id: Set(row.to_user_id.clone()),
                reason: Set(row.reason.clone()),
                status: Set(row.status.clone()),
                created_at: Set(row.created_at.clone()),
                updated_at: Set(row.updated_at.clone()),
            };
            active.insert(&self.db).await?
        };
        let request = self
            .build_contact_requests(vec![row])
            .await?
            .into_iter()
            .next();
        Ok(ContactAddResult {
            status: "pending".to_string(),
            contact: None,
            request,
        })
    }

    pub async fn list_contact_requests(
        &self,
        user_id: &str,
    ) -> DomainResult<ContactRequestsResult> {
        let incoming = contact_request::Entity::find()
            .filter(contact_request::Column::ToUserId.eq(user_id.to_string()))
            .filter(contact_request::Column::Status.eq("pending"))
            .order_by_desc(contact_request::Column::CreatedAt)
            .all(&self.db)
            .await?;
        let outgoing = contact_request::Entity::find()
            .filter(contact_request::Column::FromUserId.eq(user_id.to_string()))
            .filter(contact_request::Column::Status.eq("pending"))
            .order_by_desc(contact_request::Column::CreatedAt)
            .all(&self.db)
            .await?;
        Ok(ContactRequestsResult {
            incoming: self.build_contact_requests(incoming).await?,
            outgoing: self.build_contact_requests(outgoing).await?,
        })
    }

    pub async fn respond_contact_request(
        &self,
        user_id: &str,
        request_id: &str,
        accept: bool,
    ) -> DomainResult<ContactRequest> {
        let row = contact_request::Entity::find_by_id(request_id.to_string())
            .one(&self.db)
            .await?
            .ok_or(DomainError::NotFound)?;
        if row.to_user_id != user_id {
            return Err(DomainError::Forbidden);
        }
        if row.status != "pending" {
            return Err(DomainError::Conflict);
        }
        if accept
            && (self.is_blocked(user_id, &row.from_user_id).await?
                || self.is_blocked(&row.from_user_id, user_id).await?)
        {
            return Err(DomainError::Forbidden);
        }
        let now = Utc::now().to_rfc3339();
        let mut active = row.into_active_model();
        active.status = Set(if accept { "accepted" } else { "rejected" }.to_string());
        active.updated_at = Set(now);
        let updated = active.update(&self.db).await?;
        if accept {
            self.ensure_contact_relation(&updated.from_user_id, user_id, "request")
                .await?;
            self.ensure_contact_relation(user_id, &updated.from_user_id, "request")
                .await?;
        }
        let view = self
            .build_contact_requests(vec![updated])
            .await?
            .into_iter()
            .next()
            .ok_or(DomainError::NotFound)?;
        Ok(view)
    }

    pub async fn cancel_contact_request(
        &self,
        user_id: &str,
        request_id: &str,
    ) -> DomainResult<ContactRequest> {
        let row = contact_request::Entity::find_by_id(request_id.to_string())
            .one(&self.db)
            .await?
            .ok_or(DomainError::NotFound)?;
        if row.from_user_id != user_id {
            return Err(DomainError::Forbidden);
        }
        if row.status != "pending" {
            return Err(DomainError::Conflict);
        }
        let now = Utc::now().to_rfc3339();
        let mut active = row.into_active_model();
        active.status = Set("cancelled".to_string());
        active.updated_at = Set(now);
        let updated = active.update(&self.db).await?;
        self.build_contact_requests(vec![updated])
            .await?
            .into_iter()
            .next()
            .ok_or(DomainError::NotFound)
    }

    pub async fn remove_contact(&self, owner_id: &str, target_id: &str) -> DomainResult<Contact> {
        self.update_contact(
            owner_id,
            target_id,
            ContactUpdateForm {
                is_contact: Some(false),
                is_star: Some(false),
                ..ContactUpdateForm::default()
            },
        )
        .await
    }

    /// True when `owner_id` has blocked `target_id` (Go relation.blocked).
    pub async fn is_blocked(&self, owner_id: &str, target_id: &str) -> DomainResult<bool> {
        let existing = relation::Entity::find_by_id((owner_id.to_string(), target_id.to_string()))
            .one(&self.db)
            .await?;
        Ok(existing.map(|row| row.is_blocked).unwrap_or(false))
    }

    pub async fn list_blocked(&self, owner_id: &str) -> DomainResult<Vec<String>> {
        let rows = relation::Entity::find()
            .filter(relation::Column::OwnerId.eq(owner_id.to_string()))
            .filter(relation::Column::IsBlocked.eq(true))
            .all(&self.db)
            .await?;

        Ok(rows.into_iter().map(|r| r.target_id).collect())
    }

    pub async fn update_blocked(
        &self,
        owner_id: &str,
        user_ids: &[String],
        blocked: bool,
    ) -> DomainResult<Vec<String>> {
        let mut done = Vec::with_capacity(user_ids.len());
        for user_id in user_ids {
            let form = OpenApiRelationEditForm {
                is_blocked: Some(blocked),
                source: "openapi".to_string(),
                ..OpenApiRelationEditForm::default()
            };
            let _ = self.update_relation(owner_id, user_id, form).await?;
            done.push(user_id.clone());
        }
        Ok(done)
    }
}
