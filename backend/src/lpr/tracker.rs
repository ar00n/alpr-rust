use super::detection::BoundingBox;

const IOU_THRESHOLD: f32 = 0.2;
const MAX_MISSED_FRAMES: u8 = 3;

#[derive(Debug, Clone)]
pub struct TrackedBox {
    pub track_id: u64,
    pub bbox: BoundingBox,
}

#[derive(Debug, Clone)]
struct Track {
    id: u64,
    bbox: BoundingBox,
    missed: u8,
}

#[derive(Debug, Default)]
pub struct Tracker {
    tracks: Vec<Track>,
    next_id: u64,
}

impl Tracker {
    pub fn update(&mut self, detections: &[BoundingBox]) -> Vec<TrackedBox> {
        let mut used_tracks = vec![false; self.tracks.len()];
        let mut output = Vec::with_capacity(detections.len());

        for detection in detections {
            let best = self
                .tracks
                .iter()
                .enumerate()
                .filter(|(index, _)| !used_tracks[*index])
                .map(|(index, track)| (index, intersection_over_union(&track.bbox, detection)))
                .filter(|(_, iou)| *iou >= IOU_THRESHOLD)
                .max_by(|a, b| a.1.total_cmp(&b.1));

            if let Some((index, _)) = best {
                used_tracks[index] = true;
                let track = &mut self.tracks[index];
                track.bbox = detection.clone();
                track.missed = 0;
                output.push(TrackedBox { track_id: track.id, bbox: track.bbox.clone() });
            } else {
                let id = self.next_id;
                self.next_id = self.next_id.wrapping_add(1).max(1);
                self.tracks.push(Track { id, bbox: detection.clone(), missed: 0 });
                used_tracks.push(true);
                output.push(TrackedBox { track_id: id, bbox: detection.clone() });
            }
        }

        for (index, track) in self.tracks.iter_mut().enumerate() {
            if !used_tracks.get(index).copied().unwrap_or(false) {
                track.missed = track.missed.saturating_add(1);
            }
        }
        self.tracks.retain(|track| track.missed <= MAX_MISSED_FRAMES);
        output
    }
}

fn intersection_over_union(a: &BoundingBox, b: &BoundingBox) -> f32 {
    let left = a.x1.max(b.x1);
    let top = a.y1.max(b.y1);
    let right = a.x2.min(b.x2);
    let bottom = a.y2.min(b.y2);
    let intersection = (right - left).max(0.0) * (bottom - top).max(0.0);
    let area_a = (a.x2 - a.x1).max(0.0) * (a.y2 - a.y1).max(0.0);
    let area_b = (b.x2 - b.x1).max(0.0) * (b.y2 - b.y1).max(0.0);
    let union = area_a + area_b - intersection;
    if union <= 0.0 { 0.0 } else { intersection / union }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bbox(x1: f32, y1: f32, x2: f32, y2: f32) -> BoundingBox {
        BoundingBox { x1, y1, x2, y2, score: 0.9, class_id: 0 }
    }

    #[test]
    fn matches_overlapping_detection_to_same_track() {
        let mut tracker = Tracker::default();
        let first = tracker.update(&[bbox(10.0, 10.0, 30.0, 20.0)]);
        let second = tracker.update(&[bbox(11.0, 10.0, 31.0, 20.0)]);
        assert_eq!(first[0].track_id, second[0].track_id);
    }

    #[test]
    fn assigns_new_id_to_non_overlapping_detection() {
        let mut tracker = Tracker::default();
        let first = tracker.update(&[bbox(10.0, 10.0, 30.0, 20.0)]);
        let second = tracker.update(&[bbox(70.0, 10.0, 90.0, 20.0)]);
        assert_ne!(first[0].track_id, second[0].track_id);
    }

    #[test]
    fn expires_track_after_missed_frames() {
        let mut tracker = Tracker::default();
        let first = tracker.update(&[bbox(10.0, 10.0, 30.0, 20.0)]);
        for _ in 0..4 { tracker.update(&[]); }
        let next = tracker.update(&[bbox(10.0, 10.0, 30.0, 20.0)]);
        assert_ne!(first[0].track_id, next[0].track_id);
    }
}
