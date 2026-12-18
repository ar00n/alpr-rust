use std::path::Path;

use sqlx::{Pool, Sqlite};

use super::fastalpr::FastAlprClient;

const MODEL: &str = "fastalpr";

fn comparison_status(rust_plate: &str, other_plate: &str) -> &'static str {
    if rust_plate == other_plate {
        "MATCH"
    } else {
        "DISAGREE"
    }
}

pub async fn compare_and_store(
    db: &Pool<Sqlite>,
    plate_read_id: i64,
    rust_plate: &str,
    crop_path: &str,
    snapshot_dir: &str,
) {
    let result = async {
        let bytes = tokio::fs::read(Path::new(snapshot_dir).join(crop_path))
            .await
            .map_err(|error| error.to_string())?;
        let url = std::env::var("FASTALPR_URL")
            .unwrap_or_else(|_| "http://alpr-ocr:8000".to_string());
        let client = FastAlprClient::new(url);
        let (candidates, _) = client
            .detect(bytes, (0.0, 0.0))
            .await
            .map_err(|error| error.to_string())?;

        let candidate = candidates.into_iter().next();
        let (plate, raw, confidence, status) = match candidate {
            Some(candidate) => {
                let status = comparison_status(rust_plate, &candidate.plate);
                (
                    Some(candidate.plate),
                    Some(candidate.raw),
                    Some(candidate.confidence as f64),
                    status,
                )
            }
            None => (None, None, None, "NO_RESULT"),
        };

        sqlx::query(
            "INSERT INTO plate_model_opinions
                (plate_read_id, model, plate, raw, confidence, comparison_status)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(plate_read_id, model) DO UPDATE SET
                plate = excluded.plate,
                raw = excluded.raw,
                confidence = excluded.confidence,
                comparison_status = excluded.comparison_status,
                error = NULL,
                created_at = CURRENT_TIMESTAMP",
        )
        .bind(plate_read_id)
        .bind(MODEL)
        .bind(plate)
        .bind(raw)
        .bind(confidence)
        .bind(status)
        .execute(db)
        .await
        .map_err(|error| error.to_string())?;

        Ok::<(), String>(())
    }
    .await;

    if let Err(error) = result {
        tracing::warn!(
            plate_read_id,
            model = MODEL,
            error = %error,
            "[OCR] model pembanding gagal"
        );
        let _ = sqlx::query(
            "INSERT INTO plate_model_opinions
                (plate_read_id, model, comparison_status, error)
             VALUES (?, ?, 'ERROR', ?)
             ON CONFLICT(plate_read_id, model) DO UPDATE SET
                comparison_status = 'ERROR',
                error = excluded.error,
                created_at = CURRENT_TIMESTAMP",
        )
        .bind(plate_read_id)
        .bind(MODEL)
        .bind(error)
        .execute(db)
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::comparison_status;

    #[test]
    fn marks_equal_results_as_match() {
        assert_eq!(comparison_status("B1234CD", "B1234CD"), "MATCH");
    }

    #[test]
    fn marks_different_results_as_disagree() {
        assert_eq!(comparison_status("B1234CD", "B1234CG"), "DISAGREE");
    }
}
