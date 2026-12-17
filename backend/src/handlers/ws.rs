use axum::extract::{
    ws::{Message, WebSocket, WebSocketUpgrade},
    Query, State,
};
use axum::response::IntoResponse;
use jsonwebtoken::{decode, Algorithm, Validation};
use serde::Deserialize;

use crate::{
    error::{AppError, AppErrorResponse},
    models::{Claims, User},
    state::AppState,
};

#[derive(Deserialize)]
pub struct WsAuthQuery {
    token: Option<String>,
    key: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/ws",
    params(
        ("token" = String, Query, description = "JWT Bearer Token for WebSocket Auth")
    ),
    responses(
        (status = 101, description = "Switching protocols to WebSocket connection"),
        (status = 401, description = "Unauthorized", body = AppErrorResponse)
    ),
    tag = "WebSocket"
)]
pub async fn websocket_handler(
    ws: WebSocketUpgrade,
    Query(query): Query<WsAuthQuery>,
    State(state): State<AppState>,
) -> Result<axum::response::Response, AppError> {
    if let Some(token) = query.token.as_deref() {
        let mut validation = Validation::default();
        validation.algorithms = vec![Algorithm::EdDSA];

        let token_data = decode::<Claims>(token, &state.jwt.decoding_key, &validation)
            .map_err(|e| AppError::unauthorized(e.to_string()))?;
        let claims = token_data.claims;

        let _user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE username = ?")
            .bind(&claims.sub)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| AppError::internal(e.to_string()))?
            .ok_or(AppError::unauthorized("User not found"))?;
    } else if let Some(key) = query.key.as_deref() {
        if !crate::auth::display::authorize(&state.db, key, "/api/ws", true).await {
            return Err(AppError::unauthorized("Invalid display key"));
        }
    } else {
        return Err(AppError::unauthorized("Token atau display key diperlukan"));
    }

    Ok(ws
        .on_upgrade(move |socket| handle_websocket(socket, state))
        .into_response())
}

async fn handle_websocket(mut socket: WebSocket, state: AppState) {
    let mut plate_rx = state.plate_tx.subscribe();
    let mut detection_rx = state.detection_tx.subscribe();

    loop {
        tokio::select! {
            result = plate_rx.recv() => match result {
                Ok(read) => {
                    let Ok(text) = serde_json::to_string(&read) else { continue };
                    if socket.send(Message::Text(text.into())).await.is_err() { break; }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            },
            result = detection_rx.recv() => match result {
                Ok(update) => {
                    let Ok(text) = serde_json::to_string(&serde_json::json!({
                        "type": "detection",
                        "data": update,
                    })) else { continue };
                    if socket.send(Message::Text(text.into())).await.is_err() { break; }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            },
        }
    }
}
