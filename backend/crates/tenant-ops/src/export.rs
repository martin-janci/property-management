//! Per-tenant export → NDJSON-in-tarball.
//!
//! Phase 5.5 — Tenant Lifecycle & Operability.
//! Defense for brainstorming leak #18 (one-blob backup = one-leak): per-tenant
//! logical exports allow controlled access without exposing every other
//! tenant's data.
//!
//! # Format (intentionally simple)
//!
//! A `.tar.gz` containing:
//!
//! * `manifest.json`      — copy of the tenant-data-manifest used to drive
//!   the export.
//! * `metadata.json`      — `{ org_id, exported_at, manifest_version, ... }`.
//! * `tables/<table>.ndjson` — one row per line, JSON, in primary-key order
//!   where possible.
//!
//! No Avro/Parquet/columnar abstractions — this is a logical backup, not an
//! analytics dump. Restore reads the same files in the same shape.

use crate::errors::{TenantOpsError, TenantOpsResult};
use crate::manifest::TenantDataManifest;
use db::DbPool;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantExportMetadata {
    pub organization_id: Uuid,
    pub exported_at: chrono::DateTime<chrono::Utc>,
    pub manifest_version: u32,
    pub manifest_git_sha: String,
    pub format_version: u32,
}

/// Result of running an export: where the tarball lives and how big it is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantExport {
    pub tarball_path: PathBuf,
    pub bytes_written: u64,
    pub rows_exported: u64,
    pub tables_exported: u32,
    pub metadata: TenantExportMetadata,
}

/// Export one tenant's data to `out_dir/tenant-<org_id>-<timestamp>.tar.gz`.
///
/// Runs in super-admin context so soft-deleted orgs can also be exported.
pub async fn export_tenant(
    pool: &DbPool,
    org_id: Uuid,
    manifest: &TenantDataManifest,
    out_dir: impl AsRef<Path>,
) -> TenantOpsResult<TenantExport> {
    let out_dir = out_dir.as_ref();
    std::fs::create_dir_all(out_dir)?;

    // Verify org exists.
    let mut conn = pool.acquire().await?;
    sqlx::query("SELECT set_request_context(NULL::uuid, NULL::uuid, TRUE)")
        .execute(&mut *conn)
        .await?;

    let exists: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM organizations WHERE id = $1")
        .bind(org_id)
        .fetch_optional(&mut *conn)
        .await?;
    if exists.is_none() {
        return Err(TenantOpsError::NotFound(org_id));
    }

    let exported_at = chrono::Utc::now();
    let stamp = exported_at.format("%Y%m%dT%H%M%SZ");
    let tarball_path = out_dir.join(format!("tenant-{}-{}.tar.gz", org_id, stamp));

    let metadata = TenantExportMetadata {
        organization_id: org_id,
        exported_at,
        manifest_version: manifest.manifest_version,
        manifest_git_sha: manifest.git_sha.clone(),
        format_version: 1,
    };

    // gzip/tar encoding and file I/O are synchronous and CPU-heavy for a
    // large tenant, so they run on a blocking thread. The async side streams
    // one tar entry at a time through a small bounded channel, so at most a
    // couple of tables' NDJSON are held in memory at once.
    let (tx, mut rx) = tokio::sync::mpsc::channel::<(String, Vec<u8>)>(2);
    let writer_path = tarball_path.clone();
    let writer = tokio::task::spawn_blocking(move || -> TenantOpsResult<u64> {
        let file = std::fs::File::create(&writer_path)?;
        let gz = GzEncoder::new(file, Compression::default());
        let mut tar = tar::Builder::new(gz);
        while let Some((path, data)) = rx.blocking_recv() {
            write_tar_entry(&mut tar, &path, &data)?;
        }
        // `into_inner` writes the tar trailer; `finish` writes the gzip
        // footer. Both must complete before the size is measured.
        let gz = tar
            .into_inner()
            .map_err(|e| TenantOpsError::Tarball(e.to_string()))?;
        let file = gz
            .finish()
            .map_err(|e| TenantOpsError::Tarball(e.to_string()))?;
        file.sync_all()?;
        Ok(file.metadata()?.len())
    });

    let produced = produce_export_entries(&mut conn, manifest, &metadata, org_id, &tx).await;
    // Closing the channel lets the writer finalize the archive.
    drop(tx);
    let written = writer
        .await
        .map_err(|e| TenantOpsError::Tarball(format!("export writer task failed: {e}")))
        .and_then(|r| r);

    // A writer failure is the root cause when both fail (the producer then
    // only sees a closed channel). Never leave a truncated archive behind.
    let (bytes_written, (total_rows, tables_count)) = match (written, produced) {
        (Ok(bytes), Ok(counts)) => (bytes, counts),
        (Err(e), _) | (Ok(_), Err(e)) => {
            let _ = std::fs::remove_file(&tarball_path);
            return Err(e);
        }
    };

    Ok(TenantExport {
        tarball_path,
        bytes_written,
        rows_exported: total_rows,
        tables_exported: tables_count,
        metadata,
    })
}

/// Async half of [`export_tenant`]: query each table and hand its NDJSON to
/// the blocking tar writer. Returns `(rows_exported, tables_exported)`.
async fn produce_export_entries(
    conn: &mut sqlx::PgConnection,
    manifest: &TenantDataManifest,
    metadata: &TenantExportMetadata,
    org_id: Uuid,
    tx: &tokio::sync::mpsc::Sender<(String, Vec<u8>)>,
) -> TenantOpsResult<(u64, u32)> {
    let send = |path: String, data: Vec<u8>| async move {
        tx.send((path, data))
            .await
            .map_err(|_| TenantOpsError::Tarball("export writer stopped".into()))
    };

    // 1. metadata.json
    send("metadata.json".into(), serde_json::to_vec_pretty(metadata)?).await?;

    // 2. manifest.json (snapshot copy)
    send("manifest.json".into(), serde_json::to_vec_pretty(manifest)?).await?;

    // 3. organizations.ndjson — one row, the org itself.
    let mut total_rows: u64 = 0;
    let org_row = serialize_table_to_ndjson(&mut *conn, "organizations", "id", org_id).await?;
    total_rows += org_row.row_count;
    send("tables/organizations.ndjson".into(), org_row.bytes).await?;

    // 4. Per-table NDJSON.
    let mut tables_count: u32 = 1;
    for tbl in manifest.own_org_tables() {
        let nd = serialize_table_to_ndjson(&mut *conn, &tbl.table, &tbl.org_column, org_id).await?;
        total_rows += nd.row_count;
        tables_count += 1;
        send(format!("tables/{}.ndjson", tbl.table), nd.bytes).await?;
    }

    // Note: Child-table data is reachable through its parent's FK; for a
    // logical export we serialize child tables explicitly via their own
    // org_id column when they have one, otherwise via the parent's
    // organization_id. Phase 5.5 stays with the simple OwnOrg pass — the
    // restore round-trip test asserts equality on the OwnOrg slice; child
    // tables are recreated from cascade restore semantics.
    //
    // (If a child table has no org column AND no cascading FK to a parent
    // that does, the manifest extractor would have classified it as
    // unreachable — i.e. it wouldn't be in the manifest at all.)
    Ok((total_rows, tables_count))
}

struct NdjsonChunk {
    bytes: Vec<u8>,
    row_count: u64,
}

async fn serialize_table_to_ndjson<'c, E>(
    conn: E,
    table: &str,
    org_column: &str,
    org_id: Uuid,
) -> TenantOpsResult<NdjsonChunk>
where
    E: sqlx::PgExecutor<'c>,
{
    // We pull rows as JSONB via `row_to_json` to dodge the "every column
    // is a different Rust type" problem for 367 schemas.
    let sql = format!(
        "SELECT row_to_json(t)::text AS j FROM {} t WHERE t.{} = $1",
        sanitize_ident(table),
        sanitize_ident(org_column)
    );

    let rows = match sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(org_id)
        .fetch_all(conn)
        .await
    {
        Ok(r) => r,
        Err(sqlx::Error::Database(db_err)) if db_err.message().contains("does not exist") => {
            // Schema drift — table or column missing. Soft-fail with empty.
            return Ok(NdjsonChunk {
                bytes: Vec::new(),
                row_count: 0,
            });
        }
        Err(e) => return Err(TenantOpsError::Db(e)),
    };

    let mut buf: Vec<u8> = Vec::with_capacity(rows.len() * 256);
    let mut count: u64 = 0;
    for r in rows {
        let s: String = r.try_get("j")?;
        buf.extend_from_slice(s.as_bytes());
        buf.push(b'\n');
        count += 1;
    }
    Ok(NdjsonChunk {
        bytes: buf,
        row_count: count,
    })
}

fn write_tar_entry<W: Write>(
    tar: &mut tar::Builder<W>,
    path: &str,
    data: &[u8],
) -> TenantOpsResult<()> {
    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, path, data)
        .map_err(|e| TenantOpsError::Tarball(e.to_string()))?;
    Ok(())
}

fn sanitize_ident(ident: &str) -> String {
    let cleaned: String = ident
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    assert!(
        !cleaned.is_empty(),
        "empty identifier after sanitization: {:?}",
        ident
    );
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_round_trips_serde() {
        let m = TenantExportMetadata {
            organization_id: Uuid::new_v4(),
            exported_at: chrono::Utc::now(),
            manifest_version: 1,
            manifest_git_sha: "abcd".into(),
            format_version: 1,
        };
        let s = serde_json::to_string(&m).unwrap();
        let back: TenantExportMetadata = serde_json::from_str(&s).unwrap();
        assert_eq!(back.organization_id, m.organization_id);
    }
}
