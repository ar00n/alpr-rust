use axum::{extract::DefaultBodyLimit, http::HeaderValue, middleware, Router};
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use utoipa::OpenApi;
use utoipa_axum::{router::OpenApiRouter, routes};
use utoipa_swagger_ui::SwaggerUi;

use crate::{auth, handlers, openapi, state::AppState};

pub fn build_router(state: AppState) -> Router {
    // Dashboard dilayani nginx di origin yang sama, jadi CORS tidak dibutuhkan.
    // Kalau ada klien lain (mis. dev vite), set CORS_ALLOWED_ORIGINS="http://host:5173,https://..."
    let cors = match std::env::var("CORS_ALLOWED_ORIGINS") {
        Ok(list) if !list.trim().is_empty() => {
            let origins: Vec<HeaderValue> = list
                .split(',')
                .filter_map(|o| o.trim().parse::<HeaderValue>().ok())
                .collect();
            tracing::info!("CORS: {} origin diizinkan", origins.len());
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(origins))
                .allow_headers(Any)
                .allow_methods(Any)
        }
        // Tanpa CORS_ALLOWED_ORIGINS: tidak ada origin lintas-domain yang diizinkan.
        _ => CorsLayer::new()
            .allow_origin(AllowOrigin::list(Vec::<HeaderValue>::new()))
            .allow_headers(Any)
            .allow_methods(Any),
    };

    let public_routes = OpenApiRouter::new()
        .routes(routes!(handlers::websocket_handler))
        .routes(routes!(handlers::login_user))
        .routes(routes!(handlers::health::health))
        .routes(routes!(handlers::health::ready))
        .routes(routes!(handlers::get_branding))
        .routes(routes!(handlers::get_logo));

    let auth_routes = OpenApiRouter::new()
        .routes(routes!(handlers::get_history_handler))
        .routes(routes!(handlers::verify_plate))
        .routes(routes!(handlers::second_opinion))
        .routes(routes!(handlers::enhance_history_image))
        .routes(routes!(handlers::export_dataset))
        .routes(routes!(handlers::export_dataset_zip))
        .routes(routes!(handlers::get_snapshot))
        .routes(routes!(handlers::get_allow_list, handlers::add_allow_list))
        .routes(routes!(handlers::delete_allow_list))
        .routes(routes!(
            handlers::export_allow_list_csv,
            handlers::import_allow_list_csv
        ))
        .routes(routes!(handlers::mjpeg_stream_handler))
        .routes(routes!(handlers::list_cameras))
        .routes(routes!(handlers::get_camera_frame))
        .routes(routes!(handlers::get_display_config))
        .routes(routes!(handlers::change_password))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::auth_middleware,
        ));

    let admin_routes = OpenApiRouter::new()
        .routes(routes!(
            handlers::create_user,
            handlers::delete_user,
            handlers::get_users
        ))
        .routes(routes!(
            handlers::create_camera,
            handlers::update_camera,
            handlers::delete_camera
        ))
        .routes(routes!(
            handlers::get_trim_snapshots,
            handlers::update_trim_snapshots
        ))
        .routes(routes!(
            handlers::get_trim_history,
            handlers::update_trim_history
        ))
        .routes(routes!(
            handlers::get_min_confidence,
            handlers::update_min_confidence
        ))
        .routes(routes!(
            handlers::get_gate_enabled,
            handlers::update_gate_enabled
        ))
        .routes(routes!(
            handlers::get_webhook_enabled,
            handlers::update_webhook_enabled
        ))
        .routes(routes!(
            handlers::get_upscale_enabled,
            handlers::update_upscale_enabled
        ))
        .routes(routes!(
            handlers::add_custom_action,
            handlers::get_custom_actions,
            handlers::update_custom_action,
            handlers::delete_custom_action
        ))
        .routes(routes!(handlers::test_custom_action))
        .routes(routes!(handlers::test_saved_action))
        .routes(routes!(handlers::test_saved_action_history))
        .routes(routes!(handlers::set_custom_action_enabled))
        .routes(routes!(handlers::list_corrections))
        .routes(routes!(handlers::delete_correction))
        .routes(routes!(handlers::clear_corrections))
        .routes(routes!(handlers::health::stats))
        .routes(routes!(handlers::diagnostics))
        .routes(routes!(
            handlers::create_display_key,
            handlers::get_display_key,
            handlers::delete_display_key
        ))
        .routes(routes!(handlers::update_display_config))
        .routes(routes!(handlers::update_branding))
        .routes(routes!(handlers::upload_logo))
        .routes(routes!(handlers::delete_logo))
        .routes(routes!(handlers::get_tuning, handlers::update_tuning))
        .routes(routes!(handlers::get_lpr_engine, handlers::update_lpr_engine))
        .routes(routes!(handlers::ocr_train_status))
        .routes(routes!(handlers::ocr_train_start))
        .routes(routes!(handlers::ocr_train_stop))
        .routes(routes!(handlers::ocr_train_export))
        .routes(routes!(handlers::ocr_train_install))
        .routes(routes!(handlers::ocr_train_upload_model))
        .routes(routes!(handlers::ocr_train_models))
        .routes(routes!(handlers::ocr_train_model_download))
        .routes(routes!(handlers::ocr_train_model_select))
        .routes(routes!(handlers::ocr_train_pack))
        .routes(routes!(handlers::ocr_train_uninstall))
        .layer(DefaultBodyLimit::max(26 * 1024 * 1024))
        .route_layer(middleware::from_fn(auth::admin_middleware))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::auth_middleware,
        ));

    let (axum_router, api) = OpenApiRouter::with_openapi(openapi::ApiDoc::openapi())
        .merge(public_routes)
        .merge(auth_routes)
        .merge(admin_routes)
        .with_state(state)
        .split_for_parts();

    axum_router
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", api))
        .layer(cors)
}
