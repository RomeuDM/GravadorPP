use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};

use crate::asr_registry;
use crate::audio_editor;
use crate::models::{
    AppSettings, ChunkItem, FolderItem, HardwareProfile, MarkerItem, RecordingItem, SpeakerAlias,
    TranscriptRecord, TranscriptSegment,
};
use crate::paths::AppPaths;

pub struct DatabaseService {
    conn: Mutex<Connection>,
    paths: AppPaths,
}

impl DatabaseService {
    pub fn new(paths: AppPaths) -> anyhow::Result<Self> {
        if let Some(parent) = paths.db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&paths.db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;",
        )?;
        let svc = Self {
            conn: Mutex::new(conn),
            paths,
        };
        svc.init_schema()?;
        Ok(svc)
    }

    fn init_schema(&self) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS folders (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                color TEXT NOT NULL DEFAULT '#6366f1',
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS recordings (
                id TEXT PRIMARY KEY,
                folder_id TEXT NOT NULL,
                title TEXT NOT NULL,
                mode TEXT NOT NULL,
                file_path TEXT NOT NULL,
                audio_path TEXT,
                mic_track_path TEXT,
                sys_track_path TEXT,
                duration_seconds REAL NOT NULL DEFAULT 0,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                notes TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                transcript_status TEXT NOT NULL DEFAULT 'none',
                transcript_model TEXT,
                created_at INTEGER NOT NULL,
                FOREIGN KEY (folder_id) REFERENCES folders(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS markers (
                id TEXT PRIMARY KEY,
                recording_id TEXT NOT NULL,
                time_seconds REAL NOT NULL,
                label TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                FOREIGN KEY (recording_id) REFERENCES recordings(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS chunks (
                id TEXT PRIMARY KEY,
                recording_id TEXT NOT NULL,
                title TEXT NOT NULL,
                start_seconds REAL NOT NULL,
                end_seconds REAL NOT NULL,
                file_path TEXT NOT NULL,
                format TEXT NOT NULL DEFAULT 'wav',
                size_bytes INTEGER NOT NULL DEFAULT 0,
                transcript_status TEXT NOT NULL DEFAULT 'none',
                transcript_text TEXT,
                created_at INTEGER NOT NULL,
                FOREIGN KEY (recording_id) REFERENCES recordings(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS transcripts (
                id TEXT PRIMARY KEY,
                recording_id TEXT NOT NULL,
                chunk_id TEXT,
                model_id TEXT NOT NULL,
                language TEXT NOT NULL DEFAULT 'pt',
                full_text TEXT NOT NULL,
                segments_json TEXT NOT NULL DEFAULT '[]',
                created_at INTEGER NOT NULL,
                FOREIGN KEY (recording_id) REFERENCES recordings(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS speaker_aliases (
                recording_id TEXT NOT NULL,
                raw_speaker TEXT NOT NULL,
                display_name TEXT NOT NULL,
                PRIMARY KEY (recording_id, raw_speaker),
                FOREIGN KEY (recording_id) REFERENCES recordings(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS search_index USING fts5(
                recording_id UNINDEXED,
                title,
                notes,
                tags,
                transcript_text
            );
            "#,
        )?;

        // Garante migração segura caso exista DB v1
        let _ = conn.execute("ALTER TABLE recordings ADD COLUMN mic_track_path TEXT", []);
        let _ = conn.execute("ALTER TABLE recordings ADD COLUMN sys_track_path TEXT", []);

        let count: i64 = conn.query_row("SELECT COUNT(*) FROM folders", [], |r| r.get(0))?;
        if count == 0 {
            let now = chrono::Utc::now().timestamp_millis();
            conn.execute(
                "INSERT INTO folders (id, name, color, created_at) VALUES (?1, ?2, ?3, ?4)",
                params!["folder-geral", "Geral", "#6366f1", now],
            )?;
            conn.execute(
                "INSERT INTO folders (id, name, color, created_at) VALUES (?1, ?2, ?3, ?4)",
                params!["folder-reunioes", "Reuniões", "#10b981", now + 1],
            )?;
            conn.execute(
                "INSERT INTO folders (id, name, color, created_at) VALUES (?1, ?2, ?3, ?4)",
                params!["folder-ideias", "Ideias & Notas", "#f59e0b", now + 2],
            )?;
        }
        Ok(())
    }

    pub fn get_settings(&self) -> AppSettings {
        let conn = self.conn.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'app_settings'",
                [],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);

        let mut s: AppSettings = raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        s.whisper_use_gpu = false;
        let rt_valid = asr_registry::find_spec(&s.realtime_model_id)
            .map(|sp| sp.supports_realtime)
            .unwrap_or(false);
        if !rt_valid {
            s.realtime_model_id = "nemotron-3.5-asr-streaming-0.6b-int8".into();
        }
        if asr_registry::find_spec(&s.robust_model_id).is_none() {
            s.robust_model_id = "parakeet-tdt-0.6b-v3-int8".into();
        }
        s
    }

    pub fn save_settings(&self, settings: &AppSettings) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        let json = serde_json::to_string(settings)?;
        conn.execute(
            "INSERT INTO settings (key, value_json) VALUES ('app_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![json],
        )?;
        Ok(())
    }

    pub fn list_folders(&self) -> anyhow::Result<Vec<FolderItem>> {
        self.list_folders_for_root(None)
    }

    pub fn list_folders_for_root(&self, root_dir: Option<&Path>) -> anyhow::Result<Vec<FolderItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, color, created_at FROM folders ORDER BY created_at ASC",
        )?;
        let raw_folders: Vec<FolderItem> = stmt
            .query_map([], |r| {
                Ok(FolderItem {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    color: r.get(2)?,
                    created_at: r.get(3)?,
                    recording_count: 0,
                })
            })?
            .filter_map(Result::ok)
            .collect();

        let mut counts: HashMap<String, i64> = HashMap::new();
        {
            let mut rstmt = conn.prepare("SELECT folder_id, file_path FROM recordings")?;
            let rows = rstmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for (fid, fp) in rows.flatten() {
                let include = match root_dir {
                    Some(root) => path_is_inside_root(Path::new(&fp), root),
                    None => true,
                };
                if include {
                    *counts.entry(fid).or_insert(0) += 1;
                }
            }
        }

        let disk_subdirs: Option<HashSet<String>> = root_dir.map(read_immediate_subdir_names_lower);

        let out = raw_folders
            .into_iter()
            .filter(|f| {
                if f.id == "folder-geral" {
                    return true;
                }
                match &disk_subdirs {
                    Some(names) => names.contains(&f.name.to_lowercase()),
                    None => true,
                }
            })
            .map(|mut f| {
                f.recording_count = *counts.get(&f.id).unwrap_or(&0);
                f
            })
            .collect();

        Ok(out)
    }

    pub fn get_folder(&self, folder_id: &str) -> anyhow::Result<Option<FolderItem>> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT id, name, color, created_at FROM folders WHERE id = ?1",
            params![folder_id],
            |r| {
                Ok(FolderItem {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    color: r.get(2)?,
                    created_at: r.get(3)?,
                    recording_count: 0,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn update_recording_location(
        &self,
        recording_id: &str,
        new_folder_id: &str,
        new_file_path: &str,
    ) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE recordings SET folder_id = ?1, file_path = ?2 WHERE id = ?3",
            params![new_folder_id, new_file_path, recording_id],
        )?;
        Ok(())
    }

    pub fn sync_storage_folder(
        &self,
        hw: &HardwareProfile,
        root_dir: &Path,
        active_recording_id: Option<&str>,
    ) -> anyhow::Result<()> {
        let _ = std::fs::create_dir_all(root_dir);

        let palette = ["#10b981", "#f59e0b", "#06b6d4", "#ec4899", "#8b5cf6", "#3b82f6"];
        let mut folder_by_lower_name: HashMap<String, String> = HashMap::new();

        // 1. Garante folder-geral + mapeia pastas existentes
        {
            let conn = self.conn.lock();
            let geral_exists: i64 = conn.query_row(
                "SELECT COUNT(*) FROM folders WHERE id = 'folder-geral'",
                [],
                |r| r.get(0),
            )?;
            if geral_exists == 0 {
                conn.execute(
                    "INSERT INTO folders (id, name, color, created_at) VALUES (?1, ?2, ?3, ?4)",
                    params!["folder-geral", "Geral", "#6366f1", chrono::Utc::now().timestamp_millis()],
                )?;
            }

            let mut stmt = conn.prepare("SELECT id, name FROM folders ORDER BY created_at ASC")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for (id, name) in rows.flatten() {
                folder_by_lower_name.entry(name.to_lowercase()).or_insert(id);
            }
        }

        // 2. Descobre subpastas reais imediatas em root_dir
        let mut subdir_entries: Vec<(String, PathBuf, String)> = Vec::new();
        let mut disk_folder_ids: HashSet<String> = HashSet::new();
        disk_folder_ids.insert("folder-geral".into());

        if let Ok(entries) = std::fs::read_dir(root_dir) {
            let mut dirs: Vec<(String, PathBuf)> = entries
                .flatten()
                .filter_map(|e| {
                    let p = e.path();
                    if !p.is_dir() {
                        return None;
                    }
                    let name = e.file_name().to_string_lossy().to_string();
                    if should_ignore_subdir_name(&name) {
                        return None;
                    }
                    Some((name, p))
                })
                .collect();
            dirs.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

            for (idx, (name, path)) in dirs.into_iter().enumerate() {
                let low = name.to_lowercase();
                let fid = if let Some(existing_id) = folder_by_lower_name.get(&low) {
                    existing_id.clone()
                } else {
                    let color = palette[idx % palette.len()];
                    let created = self.create_folder(&name, color)?;
                    folder_by_lower_name.insert(low.clone(), created.id.clone());
                    created.id
                };
                disk_folder_ids.insert(fid.clone());
                subdir_entries.push((name, path, fid));
            }
        }

        // 3. Coleta arquivos candidatos no disco ANTES de podar ausentes (permite re-vincular arquivos movidos)
        struct DiskCandidate {
            path: PathBuf,
            norm_key: String,
            target_folder_id: String,
            file_name_lower: String,
            file_stem_lower: String,
            size_bytes: u64,
            created_at: i64,
        }

        let mut candidates: Vec<DiskCandidate> = Vec::new();
        let mut push_candidate = |path: PathBuf, target_folder_id: &str| {
            if !path.is_file() || !is_supported_media_file(&path) {
                return;
            }
            let file_name_lower = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if is_ignored_media_filename(&file_name_lower) {
                return;
            }
            let Ok(meta) = std::fs::metadata(&path) else {
                return;
            };
            if meta.len() < 128 {
                return;
            }
            let file_stem_lower = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let created_at = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
            let norm_key = normalize_path_key(&path);
            candidates.push(DiskCandidate {
                path,
                norm_key,
                target_folder_id: target_folder_id.to_string(),
                file_name_lower,
                file_stem_lower,
                size_bytes: meta.len(),
                created_at,
            });
        };

        if let Ok(entries) = std::fs::read_dir(root_dir) {
            for entry in entries.flatten() {
                push_candidate(entry.path(), "folder-geral");
            }
        }
        for (_, sub_path, fid) in &subdir_entries {
            let mut nested = Vec::new();
            collect_media_files_recursive(sub_path, &mut nested);
            for p in nested {
                push_candidate(p, fid);
            }
        }

        let mut idx_by_norm_key: HashMap<String, usize> = HashMap::with_capacity(candidates.len());
        for (idx, c) in candidates.iter().enumerate() {
            idx_by_norm_key.entry(c.norm_key.clone()).or_insert(idx);
        }

        // 4. Carrega gravações existentes e faz match exato + re-vínculo de movidos ANTES da poda
        let existing_recs: Vec<(String, String, String, u64)> = {
            let conn = self.conn.lock();
            let mut stmt = conn.prepare("SELECT id, folder_id, file_path, size_bytes FROM recordings")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3).unwrap_or(0).max(0) as u64,
                ))
            })?;
            rows.filter_map(Result::ok).collect()
        };

        let mut claimed = vec![false; candidates.len()];
        let mut missing_recs: Vec<(String, String, u64)> = Vec::new();

        for (rec_id, existing_fid, fp, db_size) in existing_recs {
            let key = normalize_path_key(Path::new(&fp));
            if let Some(&cidx) = idx_by_norm_key.get(&key) {
                claimed[cidx] = true;
                let target_fid = &candidates[cidx].target_folder_id;
                if target_fid != &existing_fid {
                    let conn = self.conn.lock();
                    let _ = conn.execute(
                        "UPDATE recordings SET folder_id = ?1 WHERE id = ?2",
                        params![target_fid, rec_id],
                    );
                }
            } else if active_recording_id != Some(rec_id.as_str()) && !Path::new(&fp).exists() {
                missing_recs.push((rec_id, fp, db_size));
            }
        }

        for (rec_id, old_fp, db_size) in missing_recs {
            let old_name_lower = Path::new(&old_fp)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let rec_id_lower = rec_id.to_ascii_lowercase();

            // Prioridade 1: mesmo nome de arquivo e mesmo tamanho em bytes
            let matched_idx = candidates
                .iter()
                .enumerate()
                .position(|(i, c)| {
                    !claimed[i]
                        && !old_name_lower.is_empty()
                        && c.file_name_lower == old_name_lower
                        && c.size_bytes == db_size
                })
                // Prioridade 2: mesmo ID da gravação no stem do arquivo
                .or_else(|| {
                    candidates
                        .iter()
                        .enumerate()
                        .position(|(i, c)| !claimed[i] && c.file_stem_lower == rec_id_lower)
                })
                // Prioridade 3: correspondência única por nome de arquivo
                .or_else(|| {
                    if old_name_lower.is_empty() {
                        return None;
                    }
                    let hits: Vec<usize> = candidates
                        .iter()
                        .enumerate()
                        .filter(|(i, c)| !claimed[*i] && c.file_name_lower == old_name_lower)
                        .map(|(i, _)| i)
                        .collect();
                    if hits.len() == 1 {
                        Some(hits[0])
                    } else {
                        None
                    }
                });

            if let Some(cidx) = matched_idx {
                claimed[cidx] = true;
                let cand = &candidates[cidx];
                let new_fp = cand.path.to_string_lossy().to_string();
                let conn = self.conn.lock();
                let _ = conn.execute(
                    "UPDATE recordings
                     SET folder_id = ?1,
                         file_path = ?2,
                         size_bytes = ?3,
                         audio_path = CASE WHEN audio_path = ?4 THEN ?2 ELSE audio_path END
                     WHERE id = ?5",
                    params![
                        cand.target_folder_id,
                        new_fp,
                        cand.size_bytes as i64,
                        old_fp,
                        rec_id
                    ],
                );
            }
        }

        // 5. Agora sim poda gravações realmente ausentes e pastas vazias removidas no disco
        let _ = self.prune_missing_files(active_recording_id);
        {
            let conn = self.conn.lock();
            let mut stmt = conn.prepare(
                "SELECT f.id, (SELECT COUNT(*) FROM recordings r WHERE r.folder_id = f.id)
                 FROM folders f WHERE f.id != 'folder-geral'",
            )?;
            let stale_empty: Vec<String> = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                .flatten()
                .filter(|(id, cnt)| *cnt == 0 && !disk_folder_ids.contains(id))
                .map(|(id, _)| id)
                .collect();
            for id in stale_empty {
                let _ = conn.execute("DELETE FROM folders WHERE id = ?1", params![id]);
            }
        }

        // 6. Importa apenas arquivos novos ainda não vinculados a nenhuma gravação
        for (idx, cand) in candidates.into_iter().enumerate() {
            if claimed[idx] {
                continue;
            }
            let ext = cand
                .path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let title = cand
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Áudio")
                .to_string();
            let duration_seconds =
                audio_editor::media_duration_seconds(hw, &cand.path, &self.paths.temp_dir);
            let rec = RecordingItem {
                id: format!("rec-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
                folder_id: cand.target_folder_id,
                title,
                mode: if matches!(ext.as_str(), "mp4" | "webm") {
                    "screen".into()
                } else {
                    "mixed".into()
                },
                file_path: cand.path.to_string_lossy().to_string(),
                audio_path: None,
                mic_track_path: None,
                sys_track_path: None,
                relative_media_url: self.paths.to_relative_media_url(&cand.path),
                relative_audio_url: None,
                duration_seconds,
                size_bytes: cand.size_bytes,
                notes: String::new(),
                tags: Vec::new(),
                transcript_status: "none".into(),
                transcript_model: None,
                created_at: cand.created_at,
                chunk_count: 0,
                marker_count: 0,
                chunks: Vec::new(),
            };
            let _ = self.upsert_recording(&rec);
        }

        Ok(())
    }

    pub fn create_folder(&self, name: &str, color: &str) -> anyhow::Result<FolderItem> {
        let folder = FolderItem {
            id: format!("folder-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]),
            name: name.trim().to_string(),
            color: color.to_string(),
            created_at: chrono::Utc::now().timestamp_millis(),
            recording_count: 0,
        };
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO folders (id, name, color, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![folder.id, folder.name, folder.color, folder.created_at],
        )?;
        Ok(folder)
    }

    pub fn delete_folder(&self, folder_id: &str) -> anyhow::Result<()> {
        if folder_id == "folder-geral" {
            return Ok(());
        }
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE recordings SET folder_id = 'folder-geral' WHERE folder_id = ?1",
            params![folder_id],
        )?;
        conn.execute("DELETE FROM folders WHERE id = ?1", params![folder_id])?;
        Ok(())
    }

    pub fn upsert_recording(&self, rec: &RecordingItem) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        let tags_json = serde_json::to_string(&rec.tags)?;
        conn.execute(
            "INSERT INTO recordings (id, folder_id, title, mode, file_path, audio_path, mic_track_path, sys_track_path, duration_seconds, size_bytes, notes, tags_json, transcript_status, transcript_model, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(id) DO UPDATE SET
               folder_id = excluded.folder_id,
               title = excluded.title,
               duration_seconds = excluded.duration_seconds,
               size_bytes = excluded.size_bytes,
               notes = excluded.notes,
               tags_json = excluded.tags_json,
               transcript_status = excluded.transcript_status,
               transcript_model = excluded.transcript_model",
            params![
                rec.id,
                rec.folder_id,
                rec.title,
                rec.mode,
                rec.file_path,
                rec.audio_path,
                rec.mic_track_path,
                rec.sys_track_path,
                rec.duration_seconds,
                rec.size_bytes as i64,
                rec.notes,
                tags_json,
                rec.transcript_status,
                rec.transcript_model,
                rec.created_at
            ],
        )?;
        Self::rebuild_search_index_internal(&conn, &rec.id)?;
        Ok(())
    }

    pub fn get_recording(&self, id: &str) -> anyhow::Result<Option<RecordingItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT r.id, r.folder_id, r.title, r.mode, r.file_path, r.audio_path, r.mic_track_path, r.sys_track_path,
                    r.duration_seconds, r.size_bytes, r.notes, r.tags_json, r.transcript_status, r.transcript_model, r.created_at,
                    (SELECT COUNT(*) FROM chunks c WHERE c.recording_id = r.id),
                    (SELECT COUNT(*) FROM markers m WHERE m.recording_id = r.id)
             FROM recordings r WHERE r.id = ?1",
        )?;
        let mut item = stmt
            .query_row(params![id], |r| self.map_recording(r))
            .optional()?;
        if let Some(ref mut rec) = item {
            rec.chunks = self.list_chunks_internal(&conn, &rec.id).unwrap_or_default();
        }
        Ok(item)
    }

    pub fn search_recordings(
        &self,
        query: Option<&str>,
        folder_id: Option<&str>,
    ) -> anyhow::Result<Vec<RecordingItem>> {
        self.search_recordings_for_root(query, folder_id, None)
    }

    pub fn search_recordings_for_root(
        &self,
        query: Option<&str>,
        folder_id: Option<&str>,
        root_dir: Option<&Path>,
    ) -> anyhow::Result<Vec<RecordingItem>> {
        let conn = self.conn.lock();
        let clean_query = query.unwrap_or("").trim();
        let has_query = !clean_query.is_empty();
        let has_folder = folder_id.map(|f| !f.is_empty() && f != "all").unwrap_or(false);

        let mut list = Vec::new();
        if has_query {
            let fts = build_fts_query(clean_query);
            let sql = format!(
                "SELECT r.id, r.folder_id, r.title, r.mode, r.file_path, r.audio_path, r.mic_track_path, r.sys_track_path,
                        r.duration_seconds, r.size_bytes, r.notes, r.tags_json, r.transcript_status, r.transcript_model, r.created_at,
                        (SELECT COUNT(*) FROM chunks c WHERE c.recording_id = r.id),
                        (SELECT COUNT(*) FROM markers m WHERE m.recording_id = r.id)
                 FROM recordings r
                 INNER JOIN search_index s ON s.recording_id = r.id
                 WHERE search_index MATCH ?1 {}
                 ORDER BY r.created_at DESC",
                if has_folder { "AND r.folder_id = ?2" } else { "" }
            );
            let mut stmt = conn.prepare(&sql)?;
            if has_folder {
                let rows = stmt.query_map(params![fts, folder_id.unwrap()], |r| self.map_recording(r))?;
                for r in rows.flatten() {
                    list.push(r);
                }
            } else {
                let rows = stmt.query_map(params![fts], |r| self.map_recording(r))?;
                for r in rows.flatten() {
                    list.push(r);
                }
            }
        } else {
            let sql = format!(
                "SELECT r.id, r.folder_id, r.title, r.mode, r.file_path, r.audio_path, r.mic_track_path, r.sys_track_path,
                        r.duration_seconds, r.size_bytes, r.notes, r.tags_json, r.transcript_status, r.transcript_model, r.created_at,
                        (SELECT COUNT(*) FROM chunks c WHERE c.recording_id = r.id),
                        (SELECT COUNT(*) FROM markers m WHERE m.recording_id = r.id)
                 FROM recordings r {}
                 ORDER BY r.created_at DESC",
                if has_folder { "WHERE r.folder_id = ?1" } else { "" }
            );
            let mut stmt = conn.prepare(&sql)?;
            if has_folder {
                let rows = stmt.query_map(params![folder_id.unwrap()], |r| self.map_recording(r))?;
                for r in rows.flatten() {
                    list.push(r);
                }
            } else {
                let rows = stmt.query_map([], |r| self.map_recording(r))?;
                for r in rows.flatten() {
                    list.push(r);
                }
            }
        }
        if let Some(root) = root_dir {
            list.retain(|r| path_is_inside_root(Path::new(&r.file_path), root));
        }
        for rec in &mut list {
            rec.chunks = self.list_chunks_internal(&conn, &rec.id).unwrap_or_default();
        }
        Ok(list)
    }

    pub fn update_recording_transcript_status(
        &self,
        recording_id: &str,
        status: &str,
        model_id: Option<&str>,
    ) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE recordings SET transcript_status = ?1, transcript_model = COALESCE(?2, transcript_model) WHERE id = ?3",
            params![status, model_id, recording_id],
        )?;
        Ok(())
    }

    pub fn delete_recording(&self, recording_id: &str) -> anyhow::Result<()> {
        let rec = self.get_recording(recording_id)?;
        let chunks = self.list_chunks(recording_id)?;

        {
            let conn = self.conn.lock();
            conn.execute("DELETE FROM search_index WHERE recording_id = ?1", params![recording_id])?;
            conn.execute("DELETE FROM recordings WHERE id = ?1", params![recording_id])?;
        }

        if let Some(r) = rec {
            remove_file_retry(&r.file_path);
            let main_srt = Path::new(&r.file_path).with_extension("srt");
            remove_file_retry(&main_srt.to_string_lossy());
            if let Some(ap) = r.audio_path {
                remove_file_retry(&ap);
            }
            if let Some(mp) = r.mic_track_path {
                remove_file_retry(&mp);
            }
            if let Some(sp) = r.sys_track_path {
                remove_file_retry(&sp);
            }
        }
        for c in chunks {
            remove_file_retry(&c.file_path);
            let chunk_srt = Path::new(&c.file_path).with_extension("srt");
            remove_file_retry(&chunk_srt.to_string_lossy());
        }
        let undo_bak = self.paths.temp_dir.join(format!("{recording_id}.undo.bak"));
        if undo_bak.exists() {
            remove_file_retry(&undo_bak.to_string_lossy());
        }
        let wave_cache = self
            .paths
            .data_root
            .join("cache")
            .join("waveforms")
            .join(format!("{recording_id}.json"));
        if wave_cache.exists() {
            remove_file_retry(&wave_cache.to_string_lossy());
        }
        Ok(())
    }

    pub fn prune_missing_files(&self, active_recording_id: Option<&str>) -> anyhow::Result<usize> {
        let mut pruned = 0usize;
        let mut leftover_files: Vec<String> = Vec::new();

        {
            let conn = self.conn.lock();

            let missing_chunks: Vec<String> = {
                let mut stmt = conn.prepare("SELECT id, file_path FROM chunks")?;
                let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
                rows.filter_map(Result::ok)
                    .filter(|(_, fp)| !Path::new(fp).exists())
                    .map(|(id, _)| id)
                    .collect()
            };
            for cid in missing_chunks {
                if conn.execute("DELETE FROM chunks WHERE id = ?1", params![cid]).unwrap_or(0) > 0 {
                    pruned += 1;
                }
            }

            let missing_recs: Vec<(String, Option<String>, Option<String>, Option<String>)> = {
                let mut stmt = conn.prepare(
                    "SELECT id, file_path, audio_path, mic_track_path, sys_track_path FROM recordings",
                )?;
                let rows = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                })?;
                rows.filter_map(Result::ok)
                    .filter(|(id, fp, _, _, _)| {
                        active_recording_id != Some(id.as_str()) && !Path::new(fp).exists()
                    })
                    .map(|(id, _, ap, mp, sp)| (id, ap, mp, sp))
                    .collect()
            };

            for (rid, ap, mp, sp) in missing_recs {
                let _ = conn.execute("DELETE FROM search_index WHERE recording_id = ?1", params![rid]);
                if conn.execute("DELETE FROM recordings WHERE id = ?1", params![rid]).unwrap_or(0) > 0 {
                    pruned += 1;
                }
                if let Some(p) = ap {
                    leftover_files.push(p);
                }
                if let Some(p) = mp {
                    leftover_files.push(p);
                }
                if let Some(p) = sp {
                    leftover_files.push(p);
                }
                let undo_bak = self.paths.temp_dir.join(format!("{rid}.undo.bak"));
                leftover_files.push(undo_bak.to_string_lossy().to_string());
            }
        }

        for fp in leftover_files {
            if Path::new(&fp).exists() {
                remove_file_retry(&fp);
            }
        }

        Ok(pruned)
    }

    pub fn add_marker(&self, recording_id: &str, time_seconds: f64, label: &str) -> anyhow::Result<MarkerItem> {
        let marker = MarkerItem {
            id: format!("mrk-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]),
            recording_id: recording_id.to_string(),
            time_seconds: time_seconds.max(0.0),
            label: if label.trim().is_empty() {
                "Marcador".to_string()
            } else {
                label.trim().to_string()
            },
            created_at: chrono::Utc::now().timestamp_millis(),
        };
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO markers (id, recording_id, time_seconds, label, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![marker.id, marker.recording_id, marker.time_seconds, marker.label, marker.created_at],
        )?;
        Ok(marker)
    }

    pub fn list_markers(&self, recording_id: &str) -> anyhow::Result<Vec<MarkerItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, recording_id, time_seconds, label, created_at FROM markers WHERE recording_id = ?1 ORDER BY time_seconds ASC",
        )?;
        let rows = stmt.query_map(params![recording_id], |r| {
            Ok(MarkerItem {
                id: r.get(0)?,
                recording_id: r.get(1)?,
                time_seconds: r.get(2)?,
                label: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn delete_marker(&self, marker_id: &str) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM markers WHERE id = ?1", params![marker_id])?;
        Ok(())
    }

    pub fn rename_marker(&self, marker_id: &str, label: &str) -> anyhow::Result<()> {
        let clean = label.trim();
        if clean.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE markers SET label = ?1 WHERE id = ?2",
            params![clean, marker_id],
        )?;
        Ok(())
    }

    pub fn add_chunk(&self, chunk: &ChunkItem) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO chunks (id, recording_id, title, start_seconds, end_seconds, file_path, format, size_bytes, transcript_status, transcript_text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                chunk.id,
                chunk.recording_id,
                chunk.title,
                chunk.start_seconds,
                chunk.end_seconds,
                chunk.file_path,
                chunk.format,
                chunk.size_bytes as i64,
                chunk.transcript_status,
                chunk.transcript_text,
                chunk.created_at
            ],
        )?;
        Ok(())
    }

    pub fn list_chunks(&self, recording_id: &str) -> anyhow::Result<Vec<ChunkItem>> {
        let conn = self.conn.lock();
        self.list_chunks_internal(&conn, recording_id)
    }

    fn list_chunks_internal(
        &self,
        conn: &Connection,
        recording_id: &str,
    ) -> anyhow::Result<Vec<ChunkItem>> {
        let mut stmt = conn.prepare(
            "SELECT id, recording_id, title, start_seconds, end_seconds, file_path, format, size_bytes, transcript_status, transcript_text, created_at
             FROM chunks WHERE recording_id = ?1 ORDER BY start_seconds ASC, created_at ASC",
        )?;
        let rows = stmt.query_map(params![recording_id], |r| {
            let fp: String = r.get(5)?;
            let rel = self.paths.to_relative_media_url(Path::new(&fp));
            Ok(ChunkItem {
                id: r.get(0)?,
                recording_id: r.get(1)?,
                title: r.get(2)?,
                start_seconds: r.get(3)?,
                end_seconds: r.get(4)?,
                file_path: fp,
                relative_media_url: rel,
                format: r.get(6)?,
                size_bytes: r.get::<_, i64>(7)? as u64,
                transcript_status: r.get(8)?,
                transcript_text: r.get(9)?,
                created_at: r.get(10)?,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn update_chunk_transcript(
        &self,
        chunk_id: &str,
        status: &str,
        text: Option<&str>,
    ) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE chunks SET transcript_status = ?1, transcript_text = ?2 WHERE id = ?3",
            params![status, text, chunk_id],
        )?;
        Ok(())
    }

    pub fn rename_chunk(&self, chunk_id: &str, title: &str) -> anyhow::Result<()> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            anyhow::bail!("Título do chunk não pode ser vazio.");
        }
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE chunks SET title = ?1 WHERE id = ?2",
            params![trimmed, chunk_id],
        )?;
        Ok(())
    }

    pub fn delete_chunk(&self, chunk_id: &str) -> anyhow::Result<()> {
        let file_path: Option<String> = {
            let conn = self.conn.lock();
            let fp = conn
                .query_row("SELECT file_path FROM chunks WHERE id = ?1", params![chunk_id], |r| r.get(0))
                .optional()?;
            conn.execute("DELETE FROM chunks WHERE id = ?1", params![chunk_id])?;
            fp
        };
        if let Some(fp) = file_path {
            remove_file_retry(&fp);
        }
        Ok(())
    }

    pub fn save_transcript(&self, record: &TranscriptRecord) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        if let Some(cid) = &record.chunk_id {
            conn.execute(
                "DELETE FROM transcripts WHERE recording_id = ?1 AND chunk_id = ?2",
                params![record.recording_id, cid],
            )?;
        } else {
            conn.execute(
                "DELETE FROM transcripts WHERE recording_id = ?1 AND chunk_id IS NULL",
                params![record.recording_id],
            )?;
        }

        let seg_json = serde_json::to_string(&record.segments)?;
        conn.execute(
            "INSERT INTO transcripts (id, recording_id, chunk_id, model_id, language, full_text, segments_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                record.id,
                record.recording_id,
                record.chunk_id,
                record.model_id,
                record.language,
                record.full_text,
                seg_json,
                record.created_at
            ],
        )?;

        if let Some(cid) = &record.chunk_id {
            conn.execute(
                "UPDATE chunks SET transcript_status = 'done', transcript_text = ?1 WHERE id = ?2",
                params![record.full_text, cid],
            )?;
        } else {
            conn.execute(
                "UPDATE recordings SET transcript_status = 'done', transcript_model = ?1 WHERE id = ?2",
                params![record.model_id, record.recording_id],
            )?;
        }

        Self::rebuild_search_index_internal(&conn, &record.recording_id)?;
        Ok(())
    }

    pub fn get_transcript(
        &self,
        recording_id: &str,
        chunk_id: Option<&str>,
    ) -> anyhow::Result<Option<TranscriptRecord>> {
        let conn = self.conn.lock();
        let sql = if chunk_id.is_some() {
            "SELECT id, recording_id, chunk_id, model_id, language, full_text, segments_json, created_at
             FROM transcripts WHERE recording_id = ?1 AND chunk_id = ?2 LIMIT 1"
        } else {
            "SELECT id, recording_id, chunk_id, model_id, language, full_text, segments_json, created_at
             FROM transcripts WHERE recording_id = ?1 AND chunk_id IS NULL LIMIT 1"
        };
        let mut stmt = conn.prepare(sql)?;
        let mapper = |r: &rusqlite::Row| {
            let seg_json: String = r.get(6)?;
            let segments: Vec<TranscriptSegment> = serde_json::from_str(&seg_json).unwrap_or_default();
            Ok(TranscriptRecord {
                id: r.get(0)?,
                recording_id: r.get(1)?,
                chunk_id: r.get(2)?,
                model_id: r.get(3)?,
                language: r.get(4)?,
                full_text: r.get(5)?,
                segments,
                created_at: r.get(7)?,
            })
        };

        let res = if let Some(cid) = chunk_id {
            stmt.query_row(params![recording_id, cid], mapper).optional()?
        } else {
            stmt.query_row(params![recording_id], mapper).optional()?
        };
        Ok(res)
    }

    pub fn rename_speaker(
        &self,
        recording_id: &str,
        old_name: &str,
        new_name: &str,
    ) -> anyhow::Result<Option<TranscriptRecord>> {
        let new_trimmed = new_name.trim();
        if new_trimmed.is_empty() {
            anyhow::bail!("Nome do falante não pode ser vazio.");
        }

        let mut tr = match self.get_transcript(recording_id, None)? {
            Some(t) => t,
            None => return Ok(None),
        };

        for seg in &mut tr.segments {
            if seg.speaker.as_deref() == Some(old_name) {
                seg.speaker = Some(new_trimmed.to_string());
            }
        }
        tr.full_text = build_full_text_from_segments(&tr.segments);

        {
            let conn = self.conn.lock();
            conn.execute(
                "INSERT INTO speaker_aliases (recording_id, raw_speaker, display_name) VALUES (?1, ?2, ?3)
                 ON CONFLICT(recording_id, raw_speaker) DO UPDATE SET display_name = excluded.display_name",
                params![recording_id, old_name, new_trimmed],
            )?;
        }
        self.save_transcript(&tr)?;
        Ok(Some(tr))
    }

    pub fn list_speaker_aliases(&self, recording_id: &str) -> anyhow::Result<Vec<SpeakerAlias>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT recording_id, raw_speaker, display_name FROM speaker_aliases WHERE recording_id = ?1",
        )?;
        let rows = stmt.query_map(params![recording_id], |r| {
            Ok(SpeakerAlias {
                recording_id: r.get(0)?,
                raw_speaker: r.get(1)?,
                display_name: r.get(2)?,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    fn rebuild_search_index_internal(conn: &Connection, recording_id: &str) -> anyhow::Result<()> {
        conn.execute(
            "DELETE FROM search_index WHERE recording_id = ?1",
            params![recording_id],
        )?;
        let row: Option<(String, String, String, String)> = conn
            .query_row(
                "SELECT r.title, r.notes, r.tags_json,
                        COALESCE((SELECT full_text FROM transcripts t WHERE t.recording_id = r.id AND t.chunk_id IS NULL LIMIT 1), '')
                 FROM recordings r WHERE r.id = ?1",
                params![recording_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;

        if let Some((title, notes, tags_json, transcript_text)) = row {
            let tags_vec: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
            let tags = tags_vec.join(" ");
            conn.execute(
                "INSERT INTO search_index (recording_id, title, notes, tags, transcript_text) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![recording_id, title, notes, tags, transcript_text],
            )?;
        }
        Ok(())
    }

    fn map_recording(&self, r: &rusqlite::Row) -> rusqlite::Result<RecordingItem> {
        let fp: String = r.get(4)?;
        let ap: Option<String> = r.get(5)?;
        let tags_json: String = r.get(11)?;
        let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
        let rel_media = self.paths.to_relative_media_url(Path::new(&fp));
        let rel_audio = ap
            .as_ref()
            .map(|p| self.paths.to_relative_media_url(Path::new(p)));

        Ok(RecordingItem {
            id: r.get(0)?,
            folder_id: r.get(1)?,
            title: r.get(2)?,
            mode: r.get(3)?,
            file_path: fp,
            audio_path: ap,
            mic_track_path: r.get(6)?,
            sys_track_path: r.get(7)?,
            relative_media_url: rel_media,
            relative_audio_url: rel_audio,
            duration_seconds: r.get(8)?,
            size_bytes: r.get::<_, i64>(9)? as u64,
            notes: r.get(10)?,
            tags,
            transcript_status: r.get(12)?,
            transcript_model: r.get(13)?,
            created_at: r.get(14)?,
            chunk_count: r.get(15)?,
            marker_count: r.get(16)?,
            chunks: Vec::new(),
        })
    }
}

fn normalize_path_key(p: &Path) -> String {
    let base = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    base.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/")
        .to_ascii_lowercase()
}

fn path_is_inside_root(file_path: &Path, root_dir: &Path) -> bool {
    let f = normalize_path_key(file_path);
    let r = normalize_path_key(root_dir);
    let prefix = if r.ends_with('/') { r } else { format!("{r}/") };
    f.starts_with(&prefix)
}

fn should_ignore_subdir_name(name: &str) -> bool {
    let low = name.to_lowercase();
    name.starts_with('.')
        || name.starts_with('_')
        || matches!(low.as_str(), "chunks" | "temp" | "models" | "diarization" | "tracks")
}

fn is_ignored_media_filename(low_name: &str) -> bool {
    low_name.ends_with(".undo.bak")
        || low_name.ends_with("_mic.wav")
        || low_name.ends_with("_sys.wav")
        || low_name.ends_with("_audio.wav")
}

fn collect_media_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !should_ignore_subdir_name(&name) {
                collect_media_files_recursive(&p, out);
            }
        } else if p.is_file() {
            out.push(p);
        }
    }
}

fn read_immediate_subdir_names_lower(root_dir: &Path) -> HashSet<String> {
    let mut set = HashSet::new();
    if let Ok(entries) = std::fs::read_dir(root_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !should_ignore_subdir_name(&name) {
                    set.insert(name.to_lowercase());
                }
            }
        }
    }
    set
}

fn is_supported_media_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "wav" | "mp3" | "m4a" | "aac" | "ogg" | "opus" | "flac" | "mp4" | "webm"
    )
}

fn remove_file_retry(path: &str) {
    let p = Path::new(path);
    for attempt in 0..3 {
        if !p.exists() || std::fs::remove_file(p).is_ok() {
            return;
        }
        if attempt < 2 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

pub fn build_full_text_from_segments(segments: &[TranscriptSegment]) -> String {
    segments
        .iter()
        .filter_map(|s| {
            let txt = s.text.trim();
            if txt.is_empty() {
                None
            } else if let Some(sp) = &s.speaker {
                Some(format!("[{}] {}", sp, txt))
            } else {
                Some(txt.to_string())
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn build_fts_query(input: &str) -> String {
    let tokens: Vec<String> = input
        .split_whitespace()
        .map(|t| {
            t.chars()
                .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect::<String>()
        })
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"*", t))
        .collect();
    if tokens.is_empty() {
        "\"\"".to_string()
    } else {
        tokens.join(" AND ")
    }
}
