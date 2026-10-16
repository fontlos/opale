//! Layout constraints.

// TODO(T8, 文本阶段): 目前只是词汇, `Widget::measure` 还没有消费它;
// 文本测量接入时才真正使用, 同时需要缓存.

use kurbo::Size;

/// Minimum and maximum sizes used during layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constraints {
    min: Size,
    max: Size,
}

impl Constraints {
    /// Create constraints from explicit bounds.
    pub fn new(min: Size, max: Size) -> Self {
        Self { min, max }
    }

    /// Allow any size up to `max`.
    pub fn loose(max: Size) -> Self {
        Self::new(Size::ZERO, max)
    }

    /// Require exactly `size`.
    pub fn tight(size: Size) -> Self {
        Self::new(size, size)
    }

    /// The minimum size.
    pub fn min(self) -> Size {
        self.min
    }

    /// The maximum size.
    pub fn max(self) -> Size {
        self.max
    }

    /// Clamp `size` into these constraints.
    pub fn constrain(self, size: Size) -> Size {
        Size::new(
            size.width.clamp(self.min.width, self.max.width),
            size.height.clamp(self.min.height, self.max.height),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_into_range() {
        let constraints = Constraints::new(Size::new(10.0, 20.0), Size::new(100.0, 200.0));
        assert_eq!(
            constraints.constrain(Size::new(5.0, 300.0)),
            Size::new(10.0, 200.0)
        );
    }

    #[test]
    fn tight_constraints_return_the_size() {
        let constraints = Constraints::tight(Size::new(42.0, 24.0));
        assert_eq!(
            constraints.constrain(Size::new(100.0, 100.0)),
            Size::new(42.0, 24.0)
        );
    }
}
