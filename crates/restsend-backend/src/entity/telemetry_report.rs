use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "telemetry_reports")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    #[sea_orm(default_value = "")]
    pub report_id: String,
    #[sea_orm(default_value = "")]
    pub app: String,
    #[sea_orm(default_value = "")]
    pub event: String,
    #[sea_orm(default_value = "")]
    pub version: String,
    #[sea_orm(default_value = "")]
    pub build_date: String,
    #[sea_orm(default_value = "")]
    pub build_time: String,
    #[sea_orm(default_value = "")]
    pub git_commit: String,
    #[sea_orm(default_value = "")]
    pub os: String,
    #[sea_orm(default_value = "")]
    pub arch: String,
    #[sea_orm(default_value = "")]
    pub environment: String,
    #[sea_orm(default_value = "")]
    pub oem: String,
    pub ts: i64,
    pub received_at: String,
    #[sea_orm(default_value = "")]
    pub remote_ip: String,
    #[sea_orm(default_value = "")]
    pub detail_json: String,
    #[sea_orm(default_value = "")]
    pub raw_text: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
