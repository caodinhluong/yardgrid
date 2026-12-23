use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct YardBlock {
    pub code: String,
    pub name: String,
    pub bays: i32,
    pub rows: i32,
    pub max_tiers: i32,
    pub has_reefer_plugs: bool,
    pub allow_hazmat: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ContainerRecord {
    pub id: Uuid,
    pub container_no: String,
    pub shipping_line: String,
    pub size_ft: i32,       // 20 or 40
    pub cargo_type: String, // DRY | REEFER | HAZMAT
    pub weight_tons: f64,
    pub expected_pickup_days: i32,
    pub block_code: Option<String>,
    pub bay: Option<i32>,
    pub row_num: Option<i32>,
    pub tier: Option<i32>,
    pub status: String, // IN_YARD | GATED_OUT
    pub on_hold: bool,
    pub hold_reason: Option<String>,
    pub reefer_setpoint_c: Option<f64>,
    pub last_temp_c: Option<f64>,
    pub temp_alert: bool,
    pub gate_in_at: DateTime<Utc>,
    pub gate_out_at: Option<DateTime<Utc>>,
    pub total_billed_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct YardMovement {
    pub id: Uuid,
    pub container_id: Uuid,
    pub container_no: String,
    pub move_type: String, // GATE_IN | SHIFT | RELOCATE | GATE_OUT
    pub from_slot: Option<String>,
    pub to_slot: Option<String>,
    pub notes: String,
    pub actor_email: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ReeferReading {
    pub id: Uuid,
    pub container_id: Uuid,
    pub container_no: String,
    pub temp_c: f64,
    pub setpoint_c: f64,
    pub power_ok: bool,
    pub is_excursion: bool,
    pub severity: String, // OK | WARNING | CRITICAL
    pub recorded_by: String,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AuditLogEntry {
    pub id: Uuid,
    pub actor_email: String,
    pub actor_role: String,
    pub action: String,
    pub entity_id: Option<String>,
    pub summary: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct UserRow {
    pub id: Uuid,
    pub email: String,
    pub full_name: String,
    pub role: String,
    #[serde(skip_serializing)]
    pub password_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserProfile {
    pub id: Uuid,
    pub email: String,
    pub full_name: String,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YardSlot {
    pub block_code: String,
    pub bay: i32,
    pub row_num: i32,
    pub tier: i32,
}

impl YardSlot {
    pub fn format_code(&self) -> String {
        format!(
            "{}-{:02}-{:02}-T{}",
            self.block_code, self.bay, self.row_num, self.tier
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotRecommendation {
    pub slot: YardSlot,
    pub slot_code: String,
    pub score: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RehandlingMove {
    pub step: usize,
    pub container_id: Uuid,
    pub container_no: String,
    pub from_slot: YardSlot,
    pub to_slot: YardSlot,
    pub from_code: String,
    pub to_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemDetLine {
    pub label: String,
    pub days: i32,
    pub rate_usd: f64,
    pub subtotal_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemDetInvoice {
    pub dwell_days: i32,
    pub free_days: i32,
    pub chargeable_days: i32,
    pub demurrage_usd: f64,
    pub reefer_power_usd: f64,
    pub rehandling_moves: usize,
    pub rehandling_fee_usd: f64,
    pub gate_lift_fee_usd: f64,
    pub total_usd: f64,
    pub lines: Vec<DemDetLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GateOutPlan {
    pub target_container: ContainerRecord,
    pub blocked_by_hold: bool,
    pub hold_reason: Option<String>,
    pub blocking_count: usize,
    pub shifts: Vec<RehandlingMove>,
    pub billing: DemDetInvoice,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvertedStackInfo {
    pub block_code: String,
    pub bay: i32,
    pub row_num: i32,
    pub stack_code: String,
    pub inversion_pairs: usize,
    pub earliest_buried_no: String,
    pub earliest_pickup_days: i32,
    pub top_container_no: String,
    pub top_pickup_days: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HousekeepingPlan {
    pub inverted_stack_count: usize,
    pub total_inversion_pairs: usize,
    pub rehandles_prevented: usize,
    pub inverted_stacks: Vec<InvertedStackInfo>,
    pub moves: Vec<RehandlingMove>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YardEvent {
    pub event_type: String,
    pub entity_id: Option<String>,
    pub summary: String,
    pub actor: String,
    pub timestamp: DateTime<Utc>,
}
