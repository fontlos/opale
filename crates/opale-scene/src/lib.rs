//! A display list for Opale.

// 这里定义了 core 与 render 后端之间的显示列表 (display list).
// 引擎在 UI 线程构建 Scene; 后端只读取 ops 并按顺序重放, 不持有 Scene 的可变引用.
// 坐标统一为逻辑像素, y 向下, 原点在左上角, 线宽, 字号, 圆角也是逻辑单位.
// Scene 必须是 Send, 以后可以整体移到渲染线程, 当前仍在 UI 线程构建和消费.
// Op 是 non_exhaustive, 字段可变, 方便追加内容时不会破坏已有后端.

pub use kurbo::{Affine, BezPath, Rect, Stroke};
pub use peniko::{Brush, Color};

// revision 是内容版本号: 每次 op 列表变化 (包括 clear) 都会递增, 不表示帧号.
// 后端消费 ops 时不需要 transform 栈, 每个 op 已经带了当时的 Affine 快照.
// PartialEq 手写并忽略 revision: 内容相同但版本不同仍视为相等; revision 只服务于缓存.
/// A display list of drawing operations for render.
#[derive(Clone, Debug)]
pub struct Scene {
    // 只追加的 op 列表, transform, clip 只是 builder 状态
    ops: Vec<Op>,
    // revision 只在 op 列表变化时递增, 可做缓存键.
    // 每次变更加一, 现实使用不会到达 u64 上限; 它只在同一个 Scene 实例内单调.
    revision: u64,
    // 当前变换, 快照已存入 op
    transform: Affine,
    // 保存 push_transform 之前的变换
    transform_stack: Vec<Affine>,
    // 当前打开的 clip 数
    clip_depth: usize,
}

impl PartialEq for Scene {
    fn eq(&self, other: &Self) -> bool {
        // revision 不参与比较; 其它 builder 状态会影响后续 op, 所以一并比较.
        self.ops == other.ops
            && self.transform == other.transform
            && self.transform_stack == other.transform_stack
            && self.clip_depth == other.clip_depth
    }
}

// 每个 Operation 都是自包含的, 拥有自己的 transform 快照等, 所以后端消费时不需要变换栈,
/// A single drawing operation.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Op {
    // 矩形专用, 无需先转成 path
    /// Fill an axis-aligned rectangle.
    FillRect {
        /// The rectangle in user space.
        rect: Rect,
        /// The brush used to fill.
        brush: Brush,
        /// The transform applied to `rect`.
        transform: Affine,
    },
    /// Fill a path.
    FillPath {
        /// The path to fill.
        path: BezPath,
        /// The brush used to fill.
        brush: Brush,
        /// The transform applied to `path`.
        transform: Affine,
    },
    /// Stroke a path.
    StrokePath {
        /// The path to stroke.
        path: BezPath,
        /// The stroke style.
        stroke: Stroke,
        /// The brush used to stroke.
        brush: Brush,
        /// The transform applied to `path` and `stroke`.
        transform: Affine,
    },
    // 裁切窗口, 必须配对, 未配对的后端按场景结束处理
    // TODO: 需要更多种裁切
    /// Push a rectangular clip.
    PushClip {
        /// The clip rectangle in user space.
        rect: Rect,
        /// The transform applied to `rect`.
        transform: Affine,
    },
    /// Pop the most recent clip.
    PopClip,
    // TODO: 也许需要 PushLayer/PopLayer
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            ops: Vec::new(),
            revision: 0,
            transform: Affine::IDENTITY,
            transform_stack: Vec::new(),
            clip_depth: 0,
        }
    }
}

impl Scene {
    /// Create an empty scene.
    pub fn new() -> Self {
        Self::default()
    }

    // 后端可以用 revision 做缓存键
    /// The revision of the recorded operations.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    // 返回只读切片, 后端按顺序重放, 不要假设 op 之间有隐式状态.
    /// The recorded operations.
    pub fn ops(&self) -> &[Op] {
        &self.ops
    }

    /// The number of recorded operations.
    pub fn len(&self) -> usize {
        self.ops.len()
    }

    /// Whether the scene has no operations.
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// The current transform.
    pub fn transform(&self) -> Affine {
        self.transform
    }

    /// The number of currently open clips.
    pub fn clip_depth(&self) -> usize {
        self.clip_depth
    }

    /// Fill a rectangle.
    pub fn fill_rect(&mut self, rect: Rect, brush: impl Into<Brush>) {
        self.push(Op::FillRect {
            rect,
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Fill a path.
    pub fn fill_path(&mut self, path: BezPath, brush: impl Into<Brush>) {
        self.push(Op::FillPath {
            path,
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Stroke a path.
    pub fn stroke_path(&mut self, path: BezPath, stroke: Stroke, brush: impl Into<Brush>) {
        self.push(Op::StrokePath {
            path,
            stroke,
            brush: brush.into(),
            transform: self.transform,
        });
    }

    /// Push a rectangular clip.
    pub fn push_clip(&mut self, rect: Rect) {
        // 未配对的 clip 由后端按到场景结束处理, 构建端应尽量配对.
        self.push(Op::PushClip {
            rect,
            transform: self.transform,
        });
        self.clip_depth += 1;
    }

    /// Pop the most recent clip.
    ///
    /// Returns `false` if there is no clip to pop.
    pub fn pop_clip(&mut self) -> bool {
        if self.clip_depth == 0 {
            return false;
        }

        self.clip_depth -= 1;
        self.push(Op::PopClip);
        true
    }

    // 压入一个变换, 只影响后续 op, 已记录的 op 不会被改写.
    // 组合顺序是 当 '前变换 * 新变换', 即先应用新变换, 再应用外层变换.
    // 这个操作不产生 op, 也不递增 revision.
    /// Push a transform for subsequent operations.
    pub fn push_transform(&mut self, transform: Affine) {
        // 保存旧值, 供 pop_transform 恢复.
        self.transform_stack.push(self.transform);
        self.transform *= transform;
    }

    /// Pop the most recent transform.
    ///
    /// Returns `false` if there is no transform to pop.
    pub fn pop_transform(&mut self) -> bool {
        let Some(previous) = self.transform_stack.pop() else {
            return false;
        };

        self.transform = previous;
        true
    }

    /// Clear the scene and reset the builder state.
    pub fn clear(&mut self) {
        // revision 继续递增, 不回退; 避免后端把清空误判成同一帧.
        self.ops.clear();
        self.transform = Affine::IDENTITY;
        self.transform_stack.clear();
        self.clip_depth = 0;
        self.revision = self.revision.wrapping_add(1);
    }

    // 所有记录 op 的入口都走这里, 保证 revision 与 op 列表同步.
    fn push(&mut self, op: Op) {
        // revision 只用于缓存/相等比较; 回绕在实际使用中不可达, 显式 wrapping 避免 debug panic.
        self.ops.push(op);
        self.revision = self.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 测试 IR 的不变量: op 自包含, 栈可恢复, revision 与 op 同步.
    fn rect() -> Rect {
        Rect::new(0.0, 0.0, 10.0, 10.0)
    }

    // fill_rect 应记录当前 brush 和 identity 变换.
    #[test]
    fn fill_rect_records_brush_and_transform() {
        let mut scene = Scene::new();
        let color = Color::from_rgb8(0x12, 0x34, 0x56);

        scene.fill_rect(Rect::new(1.0, 2.0, 3.0, 4.0), color);

        assert_eq!(scene.len(), 1);
        match &scene.ops()[0] {
            Op::FillRect {
                rect,
                brush,
                transform,
            } => {
                assert_eq!(*rect, Rect::new(1.0, 2.0, 3.0, 4.0));
                assert_eq!(*brush, Brush::Solid(color));
                assert_eq!(*transform, Affine::IDENTITY);
            }
            other => panic!("unexpected op: {other:?}"),
        }
    }

    // 嵌套变换按外层到内层组合; pop 后恢复.
    #[test]
    fn transforms_compose_and_restore() {
        let mut scene = Scene::new();
        let translate = Affine::translate((10.0, 20.0));
        let scale = Affine::scale(2.0);

        scene.push_transform(translate);
        scene.fill_rect(rect(), Color::BLACK);
        scene.push_transform(scale);
        scene.fill_rect(rect(), Color::BLACK);
        assert!(scene.pop_transform());
        scene.fill_rect(rect(), Color::BLACK);
        assert!(scene.pop_transform());
        assert!(!scene.pop_transform());
        assert_eq!(scene.transform(), Affine::IDENTITY);

        let transforms: Vec<Affine> = scene
            .ops()
            .iter()
            .filter_map(|op| match op {
                Op::FillRect { transform, .. } => Some(*transform),
                _ => None,
            })
            .collect();
        assert_eq!(
            transforms,
            vec![translate, translate * scale, translate],
            "nested transforms should be applied outer-to-inner"
        );
    }

    // clip 必须配对; 多余的 pop 不产生 op.
    #[test]
    fn clips_are_paired() {
        let mut scene = Scene::new();

        scene.push_clip(rect());
        scene.fill_rect(rect(), Color::BLACK);
        assert_eq!(scene.clip_depth(), 1);
        assert!(scene.pop_clip());
        assert!(!scene.pop_clip());
        assert_eq!(scene.clip_depth(), 0);
        assert!(matches!(
            scene.ops(),
            [Op::PushClip { .. }, Op::FillRect { .. }, Op::PopClip]
        ));
    }

    // transform 栈本身不产生 op; clear 也递增 revision.
    #[test]
    fn revision_tracks_operations() {
        let mut scene = Scene::new();

        assert_eq!(scene.revision(), 0);
        scene.fill_rect(rect(), Color::BLACK);
        assert_eq!(scene.revision(), 1);

        // transform 栈本身不产生 op, 不递增 revision.
        scene.push_transform(Affine::scale(2.0));
        assert_eq!(scene.revision(), 1);

        scene.push_clip(rect());
        assert_eq!(scene.revision(), 2);
        assert!(scene.pop_clip());
        assert_eq!(scene.revision(), 3);

        scene.clear();
        assert_eq!(scene.revision(), 4);
        assert!(scene.is_empty());
        assert_eq!(scene.transform(), Affine::IDENTITY);
        assert_eq!(scene.clip_depth(), 0);
        assert!(!scene.pop_transform());
    }

    // 内容相同但 revision 不同时, 相等比较应忽略 revision.
    #[test]
    fn equality_ignores_revision() {
        let mut a = Scene::new();
        a.fill_rect(rect(), Color::BLACK);

        let mut b = Scene::new();
        b.clear();
        b.fill_rect(rect(), Color::BLACK);

        assert_eq!(a, b);
        assert_ne!(a.revision(), b.revision());
    }

    // 路径和描边样式原样记录.
    #[test]
    fn paths_are_recorded() {
        let mut scene = Scene::new();
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((10.0, 0.0));
        path.line_to((10.0, 10.0));
        path.close_path();

        scene.fill_path(path.clone(), Color::BLACK);
        scene.stroke_path(path.clone(), Stroke::new(2.0), Color::BLACK);

        assert_eq!(scene.len(), 2);
        match &scene.ops()[0] {
            Op::FillPath { path: recorded, .. } => assert_eq!(*recorded, path),
            other => panic!("unexpected op: {other:?}"),
        }
        match &scene.ops()[1] {
            Op::StrokePath {
                path: recorded,
                stroke,
                ..
            } => {
                assert_eq!(*recorded, path);
                assert_eq!(*stroke, Stroke::new(2.0));
            }
            other => panic!("unexpected op: {other:?}"),
        }
    }

    // Scene 必须能跨线程移动; 这是以后渲染线程的前提.
    #[test]
    fn scene_is_send() {
        fn assert_send<T: Send>() {}

        assert_send::<Scene>();
    }
}
