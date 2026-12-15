use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use parking_lot::RwLock;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
struct MediaServerState {
    data_root: PathBuf,
    recordings_root: Arc<RwLock<PathBuf>>,
}

async fn serve_local_file(
    State(state): State<MediaServerState>,
    Query(params): Query<HashMap<String, String>>,
    req: Request<Body>,
) -> Response {
    let Some(raw_path) = params.get("p") else {
        return (StatusCode::BAD_REQUEST, "Parâmetro p ausente").into_response();
    };
    let candidate = PathBuf::from(raw_path);
    let Ok(canon_file) = std::fs::canonicalize(&candidate) else {
        return (StatusCode::NOT_FOUND, "Arquivo não encontrado").into_response();
    };

    let allowed_data = std::fs::canonicalize(&state.data_root)
        .map(|root| canon_file.starts_with(&root))
        .unwrap_or(false);
    let rec_root = state.recordings_root.read().clone();
    let allowed_rec = std::fs::canonicalize(&rec_root)
        .map(|root| canon_file.starts_with(&root))
        .unwrap_or(false);

    if !allowed_data && !allowed_rec {
        return (StatusCode::FORBIDDEN, "Acesso negado fora das pastas autorizadas").into_response();
    }

    match ServeFile::new(Path::new(&canon_file)).try_call(req).await {
        Ok(res) => res.into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Erro ao ler arquivo").into_response(),
    }
}

pub async fn start_media_server(
    data_root: PathBuf,
    recordings_root: Arc<RwLock<PathBuf>>,
) -> anyhow::Result<u16> {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let state = MediaServerState {
        data_root: data_root.clone(),
        recordings_root,
    };

    let app = Router::new()
        .route("/local-file", get(serve_local_file))
        .with_state(state)
        .fallback_service(ServeDir::new(data_root))
        .layer(cors);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    Ok(port)
}
