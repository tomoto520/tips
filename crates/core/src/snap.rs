//! Screen / window edge snapping geometry.
//!
//! Pure logic (no GPUI types) so it can be verified headlessly and reused by
//! every platform shell. Coordinates are logical pixels; callers convert to
//! device pixels when talking to the OS.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn left(&self) -> f64 {
        self.x
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn top(&self) -> f64 {
        self.y
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapHit {
    /// Which edge of the moving window was pulled onto a target.
    pub moving_edge: Edge,
    /// Which edge of the target it was snapped to.
    pub target_edge: Edge,
    /// `None` for the screen, otherwise the index into `others`.
    pub target_window: Option<usize>,
    /// Signed offset applied on this edge's axis (0 means already aligned).
    pub delta: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapResult {
    pub rect: Rect,
    pub hits: Vec<SnapHit>,
}

impl SnapResult {
    pub fn snapped(&self, original: Rect) -> bool {
        (self.rect.x - original.x).abs() > f64::EPSILON
            || (self.rect.y - original.y).abs() > f64::EPSILON
    }
}

#[derive(Debug, Clone, Copy)]
struct Candidate {
    moving_edge: Edge,
    target_edge: Edge,
    target_window: Option<usize>,
    delta: f64,
}

/// Snap `moving` to the screen edges and the edges of `others` when within
/// `threshold` pixels. Each axis chooses the nearest candidate independently,
/// so corners snap by combining an X and a Y hit.
pub fn snap_rect(moving: Rect, screen: Rect, others: &[Rect], threshold: f64) -> SnapResult {
    if threshold < 0.0 {
        return SnapResult {
            rect: moving,
            hits: Vec::new(),
        };
    }

    let x_candidates = x_candidates(moving, screen, others);
    let y_candidates = y_candidates(moving, screen, others);

    let best_x = pick_best(x_candidates, threshold);
    let best_y = pick_best(y_candidates, threshold);

    let mut rect = moving;
    let mut hits = Vec::new();
    if let Some(c) = best_x {
        rect.x += c.delta;
        hits.push(SnapHit {
            moving_edge: c.moving_edge,
            target_edge: c.target_edge,
            target_window: c.target_window,
            delta: c.delta,
        });
    }
    if let Some(c) = best_y {
        rect.y += c.delta;
        hits.push(SnapHit {
            moving_edge: c.moving_edge,
            target_edge: c.target_edge,
            target_window: c.target_window,
            delta: c.delta,
        });
    }

    SnapResult { rect, hits }
}

fn pick_best(candidates: Vec<Candidate>, threshold: f64) -> Option<Candidate> {
    let mut best: Option<Candidate> = None;
    for c in candidates {
        if c.delta.abs() > threshold + f64::EPSILON {
            continue;
        }
        let replace = match best {
            None => true,
            Some(current) => {
                let d = c.delta.abs();
                let cur_d = current.delta.abs();
                // Prefer strictly closer; on ties prefer screen over another
                // window, then the lower window index (deterministic order).
                d < cur_d - f64::EPSILON
                    || ((d - cur_d).abs() <= f64::EPSILON
                        && match (c.target_window, current.target_window) {
                            (None, Some(_)) => true,
                            (Some(a), Some(b)) => a < b,
                            _ => false,
                        })
            }
        };
        if replace {
            best = Some(c);
        }
    }
    best
}

fn x_candidates(moving: Rect, screen: Rect, others: &[Rect]) -> Vec<Candidate> {
    let mut out = Vec::new();
    // Screen edges: keep the window fully on screen at the left/right edge.
    out.push(Candidate {
        moving_edge: Edge::Left,
        target_edge: Edge::Left,
        target_window: None,
        delta: screen.left() - moving.left(),
    });
    out.push(Candidate {
        moving_edge: Edge::Right,
        target_edge: Edge::Right,
        target_window: None,
        delta: screen.right() - moving.right(),
    });
    for (index, other) in others.iter().enumerate() {
        // Align left edges, align right edges, and tile adjacent on either side.
        out.push(Candidate {
            moving_edge: Edge::Left,
            target_edge: Edge::Left,
            target_window: Some(index),
            delta: other.left() - moving.left(),
        });
        out.push(Candidate {
            moving_edge: Edge::Right,
            target_edge: Edge::Right,
            target_window: Some(index),
            delta: other.right() - moving.right(),
        });
        out.push(Candidate {
            moving_edge: Edge::Left,
            target_edge: Edge::Right,
            target_window: Some(index),
            delta: other.right() - moving.left(),
        });
        out.push(Candidate {
            moving_edge: Edge::Right,
            target_edge: Edge::Left,
            target_window: Some(index),
            delta: other.left() - moving.right(),
        });
    }
    out
}

fn y_candidates(moving: Rect, screen: Rect, others: &[Rect]) -> Vec<Candidate> {
    let mut out = Vec::new();
    out.push(Candidate {
        moving_edge: Edge::Top,
        target_edge: Edge::Top,
        target_window: None,
        delta: screen.top() - moving.top(),
    });
    out.push(Candidate {
        moving_edge: Edge::Bottom,
        target_edge: Edge::Bottom,
        target_window: None,
        delta: screen.bottom() - moving.bottom(),
    });
    for (index, other) in others.iter().enumerate() {
        out.push(Candidate {
            moving_edge: Edge::Top,
            target_edge: Edge::Top,
            target_window: Some(index),
            delta: other.top() - moving.top(),
        });
        out.push(Candidate {
            moving_edge: Edge::Bottom,
            target_edge: Edge::Bottom,
            target_window: Some(index),
            delta: other.bottom() - moving.bottom(),
        });
        out.push(Candidate {
            moving_edge: Edge::Top,
            target_edge: Edge::Bottom,
            target_window: Some(index),
            delta: other.bottom() - moving.top(),
        });
        out.push(Candidate {
            moving_edge: Edge::Bottom,
            target_edge: Edge::Top,
            target_window: Some(index),
            delta: other.top() - moving.bottom(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1364.0,
        h: 1024.0,
    };

    #[test]
    fn snaps_to_screen_left_and_top_within_threshold() {
        let moving = Rect::new(5.0, 7.0, 400.0, 300.0);
        let result = snap_rect(moving, SCREEN, &[], 12.0);
        assert_eq!(result.rect, Rect::new(0.0, 0.0, 400.0, 300.0));
        assert_eq!(result.hits.len(), 2);
        assert!(result.hits.iter().any(|h| h.moving_edge == Edge::Left
            && h.target_edge == Edge::Left
            && h.target_window.is_none()));
        assert!(result.hits.iter().any(|h| h.moving_edge == Edge::Top
            && h.target_edge == Edge::Top
            && h.target_window.is_none()));
        assert!(result.snapped(moving));
    }

    #[test]
    fn snaps_to_screen_right_and_bottom() {
        let moving = Rect::new(1364.0 - 400.0 - 8.0, 1024.0 - 300.0 - 3.0, 400.0, 300.0);
        let result = snap_rect(moving, SCREEN, &[], 12.0);
        assert_eq!(result.rect, Rect::new(964.0, 724.0, 400.0, 300.0));
    }

    #[test]
    fn leaves_window_untouched_outside_threshold() {
        let moving = Rect::new(30.0, 40.0, 400.0, 300.0);
        let result = snap_rect(moving, SCREEN, &[], 12.0);
        assert_eq!(result.rect, moving);
        assert!(result.hits.is_empty());
        assert!(!result.snapped(moving));
    }

    #[test]
    fn threshold_boundary_is_inclusive() {
        let moving = Rect::new(12.0, 500.0, 400.0, 300.0);
        let result = snap_rect(moving, SCREEN, &[], 12.0);
        assert_eq!(result.rect.x, 0.0);

        let moving = Rect::new(12.01, 500.0, 400.0, 300.0);
        let result = snap_rect(moving, SCREEN, &[], 12.0);
        assert_eq!(result.rect.x, 12.01);
    }

    #[test]
    fn snaps_adjacent_to_other_window_edges() {
        let peer = Rect::new(700.0, 200.0, 300.0, 200.0);
        // Main window sits 6px to the right of the peer's right edge and 5px
        // below its top edge.
        let moving = Rect::new(700.0 + 300.0 + 6.0, 200.0 + 5.0, 400.0, 300.0);
        let result = snap_rect(moving, SCREEN, &[peer], 12.0);
        assert_eq!(result.rect.x, 1000.0);
        assert_eq!(result.rect.y, 200.0);
        assert!(result.hits.iter().any(|h| h.moving_edge == Edge::Left
            && h.target_edge == Edge::Right
            && h.target_window == Some(0)));
        assert!(result.hits.iter().any(|h| h.moving_edge == Edge::Top
            && h.target_edge == Edge::Top
            && h.target_window == Some(0)));
    }

    #[test]
    fn aligns_edges_with_other_window() {
        let peer = Rect::new(300.0, 300.0, 200.0, 200.0);
        let moving = Rect::new(308.0, 350.0, 400.0, 300.0);
        let result = snap_rect(moving, SCREEN, &[peer], 12.0);
        assert_eq!(result.rect.x, 300.0, "left edges align");
        assert_eq!(result.rect.y, 350.0, "no vertical candidate near enough");
    }

    #[test]
    fn combines_screen_and_window_snap_on_different_axes() {
        let peer = Rect::new(200.0, 300.0, 300.0, 200.0);
        let moving = Rect::new(4.0, 300.0 + 200.0 + 9.0, 400.0, 300.0);
        let result = snap_rect(moving, SCREEN, &[peer], 12.0);
        assert_eq!(result.rect.x, 0.0);
        assert_eq!(result.rect.y, 500.0);
        assert_eq!(result.hits.len(), 2);
    }

    #[test]
    fn picks_nearest_target_when_multiple_are_in_range() {
        let near = Rect::new(100.0, 100.0, 200.0, 200.0);
        let far = Rect::new(106.0, 100.0, 200.0, 200.0);
        let moving = Rect::new(103.0, 400.0, 200.0, 100.0);
        let result = snap_rect(moving, SCREEN, &[near, far], 12.0);
        assert_eq!(result.rect.x, 100.0, "snaps to the closer window (index 0)");
    }

    #[test]
    fn negative_threshold_disables_snapping() {
        let moving = Rect::new(2.0, 2.0, 400.0, 300.0);
        let result = snap_rect(moving, SCREEN, &[], -1.0);
        assert_eq!(result.rect, moving);
        assert!(result.hits.is_empty());
    }
}
