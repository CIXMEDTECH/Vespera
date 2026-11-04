//! Maintenance windows: planned downtime that silences offline, load and ping
//! alerts for the chosen nodes. Security alerts are never silenced.

use axum::Json;
use axum::extract::{Path, State};
use serde_json::{Value, json};

use crate::auth::{AdminUser, ClientIp};
use crate::db::models::{self, MaintenanceEdit};
use crate::error::{ApiError, ApiResult};
use crate::state::St;

fn validate(e: &mut MaintenanceEdit) -> ApiResult<()> {
    e.name = e.name.trim().to_string();
    if e.name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    if e.ends_at <= e.starts_at {
        return Err(ApiError::bad_request("the window must end after it starts"));
    }
    Ok(())
}

pub async fn list(State(st): State<St>, _u: AdminUser) -> Json<Vec<Value>> {
    let rows = st.maintenance.read().clone();
    Json(
        rows.iter()
            .map(|m| {
                json!({
                    "id": m.id, "name": m.name, "all_nodes": m.all_nodes != 0, "node_ids": m.node_ids(),
                    "starts_at": m.starts_at, "ends_at": m.ends_at,
                })
            })
            .collect(),
    )
}

pub async fn create(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Json(mut e): Json<MaintenanceEdit>,
) -> ApiResult<Json<Value>> {
    validate(&mut e)?;
    let id = models::maintenance_insert(&st.meta.pool, &e).await?;
    st.reload_maintenance().await?;
    models::audit(&st.meta.pool, "maintenance_created", &e.name, &ip).await;
    Ok(Json(json!({"id": id})))
}

pub async fn update(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<i64>,
    Json(mut e): Json<MaintenanceEdit>,
) -> ApiResult<Json<Value>> {
    validate(&mut e)?;
    if !models::maintenance_update(&st.meta.pool, id, &e).await? {
        return Err(ApiError::not_found());
    }
    st.reload_maintenance().await?;
    models::audit(&st.meta.pool, "maintenance_updated", &e.name, &ip).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn delete(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    if !models::maintenance_delete(&st.meta.pool, id).await? {
        return Err(ApiError::not_found());
    }
    st.reload_maintenance().await?;
    models::audit(&st.meta.pool, "maintenance_deleted", &id.to_string(), &ip).await;
    Ok(Json(json!({"ok": true})))
}
