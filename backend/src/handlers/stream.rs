use crate::{
    error::{AppError, AppErrorResponse},
    state::AppState,
};
use axum::{
    body::Body,
    extract::{Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct StreamParams {
    /// Id kamera. Kalau kosong, dipakai kamera aktif dengan id terkecil.
    pub camera_id: Option<i64>,
}

#[utoipa::path(
    get,
    path = "/api/stream",
    params(StreamParams),
    responses(
        (
            status = 200,
            description = "MJPEG Stream initialized successfully",
            content_type = "multipart/x-mixed-replace; boundary=frame",
            body = [u8]
        ),
        (
            status = 401,
            description = "Unauthorized",
            body = AppErrorResponse
        ),
        (
            status = 404,
            description = "Kamera tidak ditemukan / tidak aktif",
            body = AppErrorResponse
        ),
        (
            status = 500,
            description = "Failed to build stream or internal server error",
            body = AppErrorResponse
        )
    ),
    security(
        ("bearer_auth" = [])
    ),
    tag = "Cameras"
)]
pub async fn mjpeg_stream_handler(
    State(state): State<AppState>,
    Query(params): Query<StreamParams>,
) -> Result<impl IntoResponse, AppError> {
    let camera_id = match params.camera_id {
        Some(id) => id,
        None => state
            .cameras
            .first_running()
            .await
            .ok_or_else(|| AppError::not_found("Belum ada kamera aktif"))?,
    };

    let mut rx = state
        .cameras
        .stream(camera_id)
        .await
        .ok_or_else(|| AppError::not_found(format!("Kamera {} tidak aktif", camera_id)))?;

    let stream = async_stream::stream! {
        loop {
            match rx.recv().await {
                Ok(Some(image_bytes)) => {
                    let mut chunk = format!(
                        "--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
                        image_bytes.len()
                    ).into_bytes();

                    chunk.extend_from_slice(&image_bytes);
                    chunk.extend_from_slice(b"\r\n");

                    yield Ok::<_, std::io::Error>(chunk);
                }
                Ok(None) => break,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            }
        }
    };

    let response = Response::builder()
        .status(StatusCode::OK)
        .header(
            header::CONTENT_TYPE,
            "multipart/x-mixed-replace; boundary=frame",
        )
        .body(Body::from_stream(stream))
        .map_err(|e| AppError::internal(format!("Failed to build stream: {}", e)))?;

    Ok(response)
}
