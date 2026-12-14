use axum::{
    extract::{FromRequestParts, Request, State},
    http::Method,
    middleware::Next,
    response::Response,
    Extension,
};
use axum_extra::{
    headers::{authorization::Bearer, Authorization},
    TypedHeader,
};
use jsonwebtoken::{decode, Algorithm, Validation};

use crate::{
    auth::display,
    error::AppError,
    models::{Claims, User},
    state::AppState,
};

pub async fn auth_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let (mut parts, body) = req.into_parts();

    // Display key read-only: hanya GET pada endpoint baca (dipakai halaman kios /display).
    if let Some(provided) = parts
        .headers
        .get(display::HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        let path = parts.uri.path().to_string();
        let is_get = parts.method == Method::GET;

        if !display::authorize(&state.db, provided, &path, is_get).await {
            return Err(AppError::unauthorized(
                "Display key tidak berlaku untuk permintaan ini",
            ));
        }

        parts.extensions.insert(User {
            id: None,
            username: "display".to_string(),
            password_hash: String::new(),
            is_admin: false,
            must_change_password: false,
        });

        let req = Request::from_parts(parts, body);
        return Ok(next.run(req).await);
    }

    let auth_header = TypedHeader::<Authorization<Bearer>>::from_request_parts(&mut parts, &state)
        .await
        .map_err(|_| AppError::unauthorized("Missing or invalid Bearer token"))?;

    let token = auth_header.token();

    let mut validation = Validation::default();
    validation.algorithms = vec![Algorithm::EdDSA];

    let token_data = decode::<Claims>(token, &state.jwt.decoding_key, &validation)
        .map_err(|e| AppError::unauthorized(e.to_string()))?;

    let claims = token_data.claims;

    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE username = ?")
        .bind(&claims.sub)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?
        .ok_or(AppError::unauthorized("User not found"))?;

    // Password default belum diganti: izinkan membaca (GET) + ganti password saja.
    if user.must_change_password {
        let path = parts.uri.path().to_string();
        let may_write = parts.method == Method::GET
            || path.ends_with("/password")
            || path == "/api/auth/login";

        if !may_write {
            return Err(AppError::forbidden(
                "Ganti password default dulu (Settings → User Access → Change Pwd).",
            ));
        }
    }

    parts.extensions.insert(user);

    let req = Request::from_parts(parts, body);
    Ok(next.run(req).await)
}

pub async fn admin_middleware(
    Extension(user): Extension<User>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    if !user.is_admin {
        return Err(AppError::forbidden("Admin privileges required"));
    }

    Ok(next.run(req).await)
}
