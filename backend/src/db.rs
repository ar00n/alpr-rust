use base64::Engine;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::str::FromStr;

fn generate_initial_password() -> String {
    let mut bytes = [0u8; 24];
    rand::fill(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub async fn init_db() -> Result<sqlx::SqlitePool, Box<dyn std::error::Error>> {
    let db_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://anpr.db?mode=rwc".to_string());

    let options = SqliteConnectOptions::from_str(&db_url)?.create_if_missing(true);
    let db = SqlitePoolOptions::new().connect_with(options).await?;

    sqlx::migrate!().run(&db).await?;

    let admin_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&db)
        .await?;

    if admin_count.0 == 0 {
        let configured_password = std::env::var("INITIAL_ADMIN_PASSWORD")
            .ok()
            .filter(|password| !password.is_empty());
        let generated_password = configured_password.is_none();
        let initial_password = configured_password.unwrap_or_else(generate_initial_password);
        let hash = bcrypt::hash(&initial_password, bcrypt::DEFAULT_COST)?;
        sqlx::query(
            "INSERT INTO users (username, password_hash, is_admin, must_change_password)              VALUES (?, ?, ?, 1)",
        )
            .bind("admin")
            .bind(hash)
            .bind(true)
            .execute(&db)
            .await?;
        if generated_password {
            tracing::warn!(
                "✅ Admin awal dibuat (username: admin, password acak: {}). Catat dari log ini lalu ganti saat login pertama.",
                initial_password
            );
        } else {
            tracing::info!(
                "✅ Admin awal dibuat memakai INITIAL_ADMIN_PASSWORD (wajib ganti saat login pertama)"
            );
        }
    }

    // Deployment lama: tandai akun yang password-nya masih "admin".
    let users: Vec<(i64, String, bool)> = sqlx::query_as(
        "SELECT id, password_hash, must_change_password FROM users WHERE must_change_password = 0",
    )
    .fetch_all(&db)
    .await?;

    for (id, hash, _) in users {
        if bcrypt::verify("admin", &hash).unwrap_or(false) {
            sqlx::query("UPDATE users SET must_change_password = 1 WHERE id = ?")
                .bind(id)
                .execute(&db)
                .await?;
            tracing::warn!(
                "⚠️  User id {} masih memakai password default: hanya GET yang diizinkan sampai diganti",
                id
            );
        }
    }

    Ok(db)
}
