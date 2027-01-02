//! Flow-wrapping container widget that lays out children horizontally and wraps
//! overflowing items onto subsequent runs.

use kurbo::{Point, Rect, Size};

use crate::Widget;
use crate::layout::{AlignItems, BoxConstraints};
use crate::widget::LayoutCx;

/// A pure layout container that arranges children left-to-right and wraps onto
/// new horizontal runs whenever the next child would exceed `bc.max().width`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wrap {
    gap: f64,
    run_gap: f64,
    align: AlignItems,
}

impl Wrap {
    /// Create a [`Wrap`] layout with zero spacing and [`AlignItems::Start`] cross alignment.
    pub const fn new() -> Self {
        Self {
            gap: 0.0,
            run_gap: 0.0,
            align: AlignItems::Start,
        }
    }

    /// Set horizontal spacing between adjacent items within the same run.
    pub fn gap(mut self, gap: f64) -> Self {
        self.gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
        self
    }

    /// Set vertical spacing between consecutive wrapped runs.
    pub fn run_gap(mut self, run_gap: f64) -> Self {
        self.run_gap = if run_gap.is_finite() {
            run_gap.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// Set vertical alignment of items within each horizontal run.
    pub const fn align(mut self, align: AlignItems) -> Self {
        self.align = align;
        self
    }
}

impl Widget for Wrap {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let count = cx.child_count();
        if count == 0 {
            return bc.constrain(Size::ZERO);
        }

        let max_width = bc.max().width;
        let child_bc = BoxConstraints::new(Size::ZERO, Size::new(max_width, bc.max().height));

        let mut sizes = Vec::with_capacity(count);
        for idx in 0..count {
            if let Some(child) = cx.child_at(idx) {
                sizes.push((child, cx.layout_child(child, child_bc)));
            }
        }

        // 将子节点按 max_width 流式分行为若干 run, 每行至少容纳 1 个子节点避免死循环.
        let mut runs: Vec<(usize, usize, f64, f64)> = Vec::new();
        let mut run_start = 0usize;
        let mut run_w = 0.0_f64;
        let mut run_h = 0.0_f64;

        for (i, &(_, sz)) in sizes.iter().enumerate() {
            let candidate_w = if i == run_start {
                sz.width
            } else {
                run_w + self.gap + sz.width
            };

            if i > run_start && max_width.is_finite() && candidate_w > max_width {
                runs.push((run_start, i, run_w, run_h));
                run_start = i;
                run_w = sz.width;
                run_h = sz.height;
            } else {
                run_w = candidate_w;
                run_h = run_h.max(sz.height);
            }
        }
        runs.push((run_start, sizes.len(), run_w, run_h));

        let mut max_run_w = 0.0_f64;
        let mut y = 0.0_f64;
        for (run_idx, &(start, end, rw, rh)) in runs.iter().enumerate() {
            if run_idx > 0 {
                y += self.run_gap;
            }
            max_run_w = max_run_w.max(rw);

            let mut x = 0.0_f64;
            for &(child, sz) in &sizes[start..end] {
                let offset_y = match self.align {
                    AlignItems::Start | AlignItems::Stretch => 0.0,
                    AlignItems::Center => (rh - sz.height) * 0.5,
                    AlignItems::End => rh - sz.height,
                };
                cx.place_child(child, Point::new(x, y + offset_y));
                x += sz.width + self.gap;
            }
            y += rh;
        }

        bc.constrain(Size::new(max_run_w, y))
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }
}
