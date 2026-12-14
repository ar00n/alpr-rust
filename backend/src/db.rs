use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::str::FromStr;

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
        let hash = bcrypt::hash("admin", bcrypt::DEFAULT_COST)?;
        sqlx::query(
            "INSERT INTO users (username, password_hash, is_admin, must_change_password)              VALUES (?, ?, ?, 1)",
        )
            .bind("admin")
            .bind(hash)
            .bind(true)
            .execute(&db)
            .await?;
        tracing::info!("✅ Created default admin user (username: admin, password: admin)");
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
