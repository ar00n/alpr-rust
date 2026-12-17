use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl BBox {
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }
}

#[derive(Clone, Debug)]
pub struct BatchEntry<T> {
    pub plate: String,
    pub confidence: f32,
    pub bbox: BBox,
    pub payload: T,
}

impl<T> BatchEntry<T> {
    pub fn new(plate: impl Into<String>, confidence: f32, bbox: BBox, payload: T) -> Self {
        Self {
            plate: plate.into(),
            confidence,
            bbox,
            payload,
        }
    }
}

#[derive(Debug)]
pub struct BatchResult<T> {
    pub selected: BatchEntry<T>,
    pub observation_count: usize,
    pub uncertain: bool,
}

pub struct PlateBatch<T> {
    entries: Vec<BatchEntry<T>>,
    last_seen: Instant,
    idle_timeout: Duration,
}

impl<T> PlateBatch<T> {
    pub fn new(first: BatchEntry<T>, at: Instant, idle_timeout: Duration) -> Self {
        Self {
            entries: vec![first],
            last_seen: at,
            idle_timeout,
        }
    }

    pub fn is_due(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last_seen) >= self.idle_timeout
    }

    /// Add an observation when it still belongs to the same physical vehicle.
    /// Returns false without changing the batch when a new vehicle is detected.
    pub fn try_add(&mut self, entry: BatchEntry<T>, at: Instant) -> bool
    where
        T: Clone,
    {
        let Some(last) = self.entries.last() else {
            return false;
        };
        if at.saturating_duration_since(self.last_seen) > self.idle_timeout
            || !same_track(last.bbox, entry.bbox)
        {
            return false;
        }

        self.entries.push(entry);
        self.last_seen = at;
        true
    }

    pub fn finish(self) -> BatchResult<T> {
        let selected_index = best_candidate_index(&self.entries);
        let observation_count = self.entries.len();
        let supporting_count = support_count(&self.entries, selected_index);
        let uncertain = observation_count < 3
            || supporting_count < 2
            || supporting_count * 2 < observation_count;
        let selected = self
            .entries
            .into_iter()
            .nth(selected_index)
            .expect("plate batch always contains its first observation");

        BatchResult {
            selected,
            observation_count,
            uncertain,
        }
    }
}

fn same_track(a: BBox, b: BBox) -> bool {
    intersection_over_union(a, b) >= 0.15
        || center_distance(a, b) <= 1.5 * a.width().max(a.height()).max(b.width()).max(b.height())
}

fn intersection_over_union(a: BBox, b: BBox) -> f32 {
    let x1 = a.x1.max(b.x1);
    let y1 = a.y1.max(b.y1);
    let x2 = a.x2.min(b.x2);
    let y2 = a.y2.min(b.y2);
    let intersection = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    let union = a.area() + b.area() - intersection;
    if union <= 0.0 {
        0.0
    } else {
        intersection / union
    }
}

fn center_distance(a: BBox, b: BBox) -> f32 {
    let dx = a.center_x() - b.center_x();
    let dy = a.center_y() - b.center_y();
    (dx * dx + dy * dy).sqrt()
}

impl BBox {
    fn width(self) -> f32 {
        (self.x2 - self.x1).max(0.0)
    }

    fn height(self) -> f32 {
        (self.y2 - self.y1).max(0.0)
    }

    fn area(self) -> f32 {
        self.width() * self.height()
    }

    fn center_x(self) -> f32 {
        (self.x1 + self.x2) / 2.0
    }

    fn center_y(self) -> f32 {
        (self.y1 + self.y2) / 2.0
    }
}

fn best_candidate_index<T>(entries: &[BatchEntry<T>]) -> usize {
    (0..entries.len())
        .max_by(|&a, &b| {
            let a_score = support_score(entries, a);
            let b_score = support_score(entries, b);
            a_score
                .partial_cmp(&b_score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    entries[a]
                        .confidence
                        .partial_cmp(&entries[b].confidence)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        })
        .unwrap_or(0)
}

fn support_score<T>(entries: &[BatchEntry<T>], index: usize) -> f32 {
    entries
        .iter()
        .filter(|other| plate_distance(&entries[index].plate, &other.plate) <= 2)
        .map(|other| other.confidence.max(0.0))
        .sum()
}

fn support_count<T>(entries: &[BatchEntry<T>], index: usize) -> usize {
    entries
        .iter()
        .filter(|other| plate_distance(&entries[index].plate, &other.plate) <= 2)
        .count()
}

fn plate_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{BBox, BatchEntry, PlateBatch};

    #[test]
    fn groups_ocr_variants_at_same_position_into_one_final_candidate() {
        let at = Instant::now();
        let mut batch = PlateBatch::new(
            BatchEntry::new("L8250DU", 0.90, BBox::new(956.0, 513.0, 1035.0, 548.0), 1),
            at,
            Duration::from_secs(20),
        );

        assert!(batch.try_add(
            BatchEntry::new("L8250DU", 0.82, BBox::new(957.0, 513.0, 1036.0, 548.0), 2),
            at + Duration::from_secs(3),
        ));
        assert!(batch.try_add(
            BatchEntry::new("L8250DV", 0.85, BBox::new(956.0, 512.0, 1036.0, 548.0), 3),
            at + Duration::from_secs(6),
        ));

        let result = batch.finish();

        assert_eq!(result.observation_count, 3);
        assert_eq!(result.selected.payload, 1);
        assert!(!result.uncertain);
    }

    #[test]
    fn keeps_unstable_ocr_as_uncertain_instead_of_confident_transaction() {
        let at = Instant::now();
        let mut batch = PlateBatch::new(
            BatchEntry::new("L8250DU", 0.95, BBox::new(956.0, 513.0, 1035.0, 548.0), 1),
            at,
            Duration::from_secs(20),
        );

        assert!(batch.try_add(
            BatchEntry::new("L9286UA", 0.90, BBox::new(956.0, 512.0, 1036.0, 548.0), 2),
            at + Duration::from_secs(3),
        ));
        assert!(batch.try_add(
            BatchEntry::new("L1290UL", 0.88, BBox::new(957.0, 513.0, 1036.0, 548.0), 3),
            at + Duration::from_secs(6),
        ));

        let result = batch.finish();

        assert_eq!(result.observation_count, 3);
        assert!(result.uncertain);
    }

    #[test]
    fn starts_a_new_batch_when_position_changes() {
        let at = Instant::now();
        let mut batch = PlateBatch::new(
            BatchEntry::new("L8250DU", 0.90, BBox::new(956.0, 513.0, 1035.0, 548.0), 1),
            at,
            Duration::from_secs(20),
        );

        assert!(!batch.try_add(
            BatchEntry::new("B1234CD", 0.95, BBox::new(1400.0, 700.0, 1490.0, 740.0), 2),
            at + Duration::from_secs(2),
        ));
    }
}
