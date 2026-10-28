//! Backup download and restore upload.

use axum::Json;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use crate::auth::{AdminUser, ClientIp};
use crate::backup;
use crate::db::{models, now};
use crate::error::{ApiError, ApiResult};
use crate::state::St;

pub async fn info(State(st): State<St>, _u: AdminUser) -> ApiResult<Json<Value>> {
    Ok(Json(json!({
        "meta_size": st.meta.size().await,
        "mon_kind": crate::api::admin::kind_name(st.mon().kind),
        "mon_size": if st.mon_is_meta() { 0 } else { st.mon().size().await },
        // Whether the monitoring data can go into a backup.
        "metrics_available": backup::mon_file(&st).is_some(),
    })))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct DownloadQuery {
    metrics: bool,
}

pub async fn download(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Query(q): Query<DownloadQuery>,
) -> ApiResult<Response> {
    let path = backup::create(&st, q.metrics).await?;
    let file = tokio::fs::File::open(&path).await.map_err(anyhow::Error::from)?;
    let len = file.metadata().await.map_err(anyhow::Error::from)?.len();
    models::audit(&st.meta.pool, "backup_created", if q.metrics { "with monitoring data" } else { "" }, &ip).await;
    // Stream the file, then remove it and its work directory.
    let dir = path.parent().map(|p| p.to_path_buf());
    let stream = tokio_util::io::ReaderStream::new(file).chain(futures_util::stream::once(async move {
        if let Some(dir) = dir {
            let _ = tokio::fs::remove_dir_all(dir).await;
        }
        Ok(bytes::Bytes::new())
    }));
    let name = format!("vespera-backup-{}.zip", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_LENGTH, len.to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

/// Stage an uploaded backup, then exit so the supervisor restarts the panel,
/// which swaps the backup in before opening any store.
pub async fn restore(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    body: Body,
) -> ApiResult<Json<Value>> {
    let upload = st.data_dir.join(format!(".restore-{}.zip", now()));
    let result = async {
        let mut file = tokio::fs::File::create(&upload).await?;
        let mut stream = body.into_data_stream();
        let mut total = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| anyhow::anyhow!("upload interrupted: {e}"))?;
            total += chunk.len() as u64;
            anyhow::ensure!(total <= backup::MAX_UPLOAD, "backup is too large");
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        backup::stage(&st.data_dir, &upload).await
    }
    .await;
    let _ = tokio::fs::remove_file(&upload).await;
    let manifest = result.map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    models::audit(&st.meta.pool, "backup_restored", &format!("backup from {}", manifest.created_at), &ip).await;
    tracing::warn!("backup staged; restarting to restore it");
    let writer = st.writer.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        writer.barrier().await;
        // Non-zero so `Restart=on-failure` style supervisors restart too.
        std::process::exit(75);
    });
    Ok(Json(json!({"ok": true, "created_at": manifest.created_at, "version": manifest.version})))
}
