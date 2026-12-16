use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_root: PathBuf,
    pub recordings_dir: PathBuf,
    pub tracks_dir: PathBuf,
    pub chunks_dir: PathBuf,
    pub models_dir: PathBuf,
    pub diarization_dir: PathBuf,
    pub temp_dir: PathBuf,
    pub db_path: PathBuf,
}

impl AppPaths {
    pub fn new() -> Self {
        let local_app_data = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
        Self::from_root(local_app_data.join("GravadorPP"))
    }

    pub fn from_root(data_root: PathBuf) -> Self {
        Self {
            recordings_dir: data_root.join("recordings"),
            tracks_dir: data_root.join("tracks"),
            chunks_dir: data_root.join("chunks"),
            models_dir: data_root.join("models"),
            diarization_dir: data_root.join("diarization"),
            temp_dir: data_root.join("temp"),
            db_path: data_root.join("gravadorpp.db"),
            data_root,
        }
    }

    pub fn ensure_dirs(&self) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.data_root)?;
        std::fs::create_dir_all(&self.recordings_dir)?;
        std::fs::create_dir_all(&self.tracks_dir)?;
        std::fs::create_dir_all(&self.chunks_dir)?;
        std::fs::create_dir_all(&self.models_dir)?;
        std::fs::create_dir_all(&self.diarization_dir)?;
        std::fs::create_dir_all(&self.temp_dir)?;
        Ok(())
    }

    pub fn to_relative_media_url(&self, full_path: &Path) -> String {
        if let Ok(rel) = full_path.strip_prefix(&self.data_root) {
            let encoded_parts: Vec<String> = rel
                .components()
                .filter_map(|c| match c {
                    std::path::Component::Normal(seg) => {
                        Some(urlencoding::encode(&seg.to_string_lossy()).into_owned())
                    }
                    _ => None,
                })
                .collect();
            if !encoded_parts.is_empty() {
                return format!("/{}", encoded_parts.join("/"));
            }
        }
        let raw = full_path.to_string_lossy();
        let encoded = urlencoding::encode(&raw);
        format!("/local-file?p={encoded}")
    }
}
