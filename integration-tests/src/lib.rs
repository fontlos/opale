//! Shared headless fixtures, deterministic test fonts, and mock widgets for Opale's
//! workspace integration and offscreen pixel regression test suite.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use kurbo::{Point, Rect, RoundedRect, Size};
use opale::engine::{Engine, sync_pending_fonts};
use opale_core::event::{EventPhase, UiEvent};
use opale_core::layout::BoxConstraints;
use opale_core::tree::DirtyFlags;
use opale_core::widget::{EventCx, LayoutCx, PaintCx, Widget};
use opale_platform::command::CursorIcon;
use opale_platform::event::{
    ElementState, ImeEvent, KeyEvent, LogicalKey, Modifiers, PhysicalKey, PointerButton, PointerId,
    PointerType,
};
use opale_platform::window::PhysicalSize;
use opale_platform::{PlatformEvent, Viewport, WindowId};
use opale_render::{Frame, OffscreenId, RenderTarget, Renderer, RgbaImage};
use opale_render_vello_cpu::CpuRenderer;
use opale_scene::resource::{FontData, FontId};
use opale_scene::{Color, DrawOp};
use opale_text::{TextLayout, TextStyle, TextSystem};
use opale_text_parley::ParleyTextSystem;
use opale_view::mount::{SharedTextSystem, shared_text_system};

/// Create a `1.0` scale viewport with the given physical dimensions.
pub fn viewport(w: u32, h: u32) -> Viewport {
    Viewport::new(PhysicalSize::new(w, h), 1.0)
}

/// Default `200x100` logical viewport used by view tests.
pub fn vp() -> Viewport {
    viewport(200, 100)
}

/// Default window identifier used by headless tree tests.
pub fn win() -> WindowId {
    WindowId::new(1)
}

/// Construct a synthetic primary-button key-press event.
pub fn press_key(window: WindowId, logical_key: LogicalKey, text: Option<&str>) -> PlatformEvent {
    PlatformEvent::KeyInput {
        window,
        event: KeyEvent {
            logical_key,
            physical_key: PhysicalKey::Unidentified(0),
            state: ElementState::Pressed,
            modifiers: Modifiers::default(),
            text: text.map(str::to_owned),
            repeat: false,
        },
    }
}

/// Construct a synthetic left-button pointer down + up click pair at `(x, y)`.
pub fn pointer_click(window: WindowId, x: f64, y: f64) -> [PlatformEvent; 2] {
    [
        PlatformEvent::PointerDown {
            window,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(x, y),
            modifiers: Modifiers::default(),
        },
        PlatformEvent::PointerUp {
            window,
            pointer: PointerId::PRIMARY,
            pointer_type: PointerType::Mouse,
            button: PointerButton::Left,
            position: Point::new(x, y),
            modifiers: Modifiers::default(),
        },
    ]
}

/// Flatten all leaf [`DrawOp`]s recursively through nested `IncludeFragment` ops.
pub fn collect_leaf_draw_ops(ops: &[DrawOp], out: &mut Vec<DrawOp>) {
    for op in ops {
        match op {
            DrawOp::IncludeFragment { fragment, .. } => collect_leaf_draw_ops(fragment.ops(), out),
            other => out.push(other.clone()),
        }
    }
}

/// Prepare a window frame, upload any newly used fonts, render offscreen, and read back RGBA8 pixels.
#[allow(clippy::expect_used)]
pub fn render_frame(
    engine: &mut Engine,
    window: WindowId,
    renderer: &mut CpuRenderer,
    target: OffscreenId,
    clear: Color,
    text: Option<&SharedTextSystem>,
) -> RgbaImage {
    let (scene, frame_vp) = engine.prepare_frame(window).expect("window exists");
    if let Some(text_sys) = text {
        sync_pending_fonts(text_sys, renderer).expect("font upload succeeds");
    }
    let frame = Frame::new(scene, None, frame_vp.scale_factor(), Some(clear));
    renderer
        .render(RenderTarget::Offscreen(target), &frame)
        .expect("offscreen render succeeds");
    renderer
        .readback_rgba(target)
        .expect("offscreen readback succeeds")
}

/// Build an in-memory deterministic ASCII TrueType font (`"OpaleTest"`, 1000 UPEM, 600 advance)
/// with zero OS font discovery dependencies.
pub fn deterministic_test_font_bytes() -> Vec<u8> {
    const NUM_GLYPHS: u16 = 96;

    let mut head = Vec::with_capacity(54);
    head.extend_from_slice(&1u16.to_be_bytes());
    head.extend_from_slice(&0u16.to_be_bytes());
    head.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    head.extend_from_slice(&0u32.to_be_bytes());
    head.extend_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    head.extend_from_slice(&0u16.to_be_bytes());
    head.extend_from_slice(&1000u16.to_be_bytes());
    head.extend_from_slice(&0i64.to_be_bytes());
    head.extend_from_slice(&0i64.to_be_bytes());
    head.extend_from_slice(&0i16.to_be_bytes());
    head.extend_from_slice(&(-200i16).to_be_bytes());
    head.extend_from_slice(&600i16.to_be_bytes());
    head.extend_from_slice(&800i16.to_be_bytes());
    head.extend_from_slice(&0u16.to_be_bytes());
    head.extend_from_slice(&8u16.to_be_bytes());
    head.extend_from_slice(&2i16.to_be_bytes());
    head.extend_from_slice(&1i16.to_be_bytes());
    head.extend_from_slice(&0i16.to_be_bytes());

    let mut hhea = Vec::with_capacity(36);
    hhea.extend_from_slice(&1u16.to_be_bytes());
    hhea.extend_from_slice(&0u16.to_be_bytes());
    hhea.extend_from_slice(&800i16.to_be_bytes());
    hhea.extend_from_slice(&(-200i16).to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&600u16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&550i16.to_be_bytes());
    hhea.extend_from_slice(&1i16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&[0u8; 8]);
    hhea.extend_from_slice(&0i16.to_be_bytes());
    hhea.extend_from_slice(&NUM_GLYPHS.to_be_bytes());

    let mut maxp = Vec::with_capacity(32);
    maxp.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    maxp.extend_from_slice(&NUM_GLYPHS.to_be_bytes());
    maxp.extend_from_slice(&4u16.to_be_bytes());
    maxp.extend_from_slice(&1u16.to_be_bytes());
    maxp.extend_from_slice(&[0u8; 22]);

    let mut hmtx = Vec::with_capacity(usize::from(NUM_GLYPHS) * 4);
    for g in 0..NUM_GLYPHS {
        let advance: u16 = if g == 1 { 300 } else { 600 };
        hmtx.extend_from_slice(&advance.to_be_bytes());
        hmtx.extend_from_slice(&0i16.to_be_bytes());
    }

    let mut os2 = vec![0u8; 78];
    os2[0..2].copy_from_slice(&1u16.to_be_bytes());
    os2[2..4].copy_from_slice(&600i16.to_be_bytes());
    os2[4..6].copy_from_slice(&400u16.to_be_bytes());
    os2[6..8].copy_from_slice(&5u16.to_be_bytes());
    os2[62..64].copy_from_slice(&0x0040u16.to_be_bytes());
    os2[64..66].copy_from_slice(&0x0020u16.to_be_bytes());
    os2[66..68].copy_from_slice(&0x007Eu16.to_be_bytes());
    os2[68..70].copy_from_slice(&800i16.to_be_bytes());
    os2[70..72].copy_from_slice(&(-200i16).to_be_bytes());
    os2[74..76].copy_from_slice(&800u16.to_be_bytes());
    os2[76..78].copy_from_slice(&200u16.to_be_bytes());

    let mut post = Vec::with_capacity(32);
    post.extend_from_slice(&0x0003_0000u32.to_be_bytes());
    post.extend_from_slice(&[0u8; 28]);

    let family = "OpaleTest";
    let sub = "Regular";
    let records = [(1u16, family), (2u16, sub), (4u16, family)];
    let mut strings = Vec::new();
    let mut entries = Vec::new();
    for (name_id, text) in records {
        let offset = strings.len() as u16;
        for unit in text.encode_utf16() {
            strings.extend_from_slice(&unit.to_be_bytes());
        }
        let len = (strings.len() as u16) - offset;
        entries.push((name_id, len, offset));
    }
    let string_offset = (6 + entries.len() * 12) as u16;
    let mut name = Vec::new();
    name.extend_from_slice(&0u16.to_be_bytes());
    name.extend_from_slice(&(entries.len() as u16).to_be_bytes());
    name.extend_from_slice(&string_offset.to_be_bytes());
    for (name_id, len, offset) in entries {
        name.extend_from_slice(&3u16.to_be_bytes());
        name.extend_from_slice(&1u16.to_be_bytes());
        name.extend_from_slice(&0x0409u16.to_be_bytes());
        name.extend_from_slice(&name_id.to_be_bytes());
        name.extend_from_slice(&len.to_be_bytes());
        name.extend_from_slice(&offset.to_be_bytes());
    }
    name.extend_from_slice(&strings);

    let mut subtable = Vec::new();
    subtable.extend_from_slice(&4u16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&4u16.to_be_bytes());
    subtable.extend_from_slice(&4u16.to_be_bytes());
    subtable.extend_from_slice(&1u16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&0x007Eu16.to_be_bytes());
    subtable.extend_from_slice(&0xFFFFu16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&0x0020u16.to_be_bytes());
    subtable.extend_from_slice(&0xFFFFu16.to_be_bytes());
    subtable.extend_from_slice(&(-31i16).to_be_bytes());
    subtable.extend_from_slice(&1i16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    subtable.extend_from_slice(&0u16.to_be_bytes());
    let sub_len = subtable.len() as u16;
    subtable[2..4].copy_from_slice(&sub_len.to_be_bytes());

    let mut cmap = Vec::new();
    cmap.extend_from_slice(&0u16.to_be_bytes());
    cmap.extend_from_slice(&1u16.to_be_bytes());
    cmap.extend_from_slice(&3u16.to_be_bytes());
    cmap.extend_from_slice(&1u16.to_be_bytes());
    cmap.extend_from_slice(&12u32.to_be_bytes());
    cmap.extend_from_slice(&subtable);

    let mut rect_glyph = Vec::new();
    rect_glyph.extend_from_slice(&1i16.to_be_bytes());
    rect_glyph.extend_from_slice(&50i16.to_be_bytes());
    rect_glyph.extend_from_slice(&0i16.to_be_bytes());
    rect_glyph.extend_from_slice(&550i16.to_be_bytes());
    rect_glyph.extend_from_slice(&700i16.to_be_bytes());
    rect_glyph.extend_from_slice(&3u16.to_be_bytes());
    rect_glyph.extend_from_slice(&0u16.to_be_bytes());
    rect_glyph.extend_from_slice(&[0x01, 0x01, 0x01, 0x01]);
    for dx in [50i16, 500, 0, -500] {
        rect_glyph.extend_from_slice(&dx.to_be_bytes());
    }
    for dy in [0i16, 0, 700, 0] {
        rect_glyph.extend_from_slice(&dy.to_be_bytes());
    }
    while !rect_glyph.len().is_multiple_of(4) {
        rect_glyph.push(0);
    }

    let mut glyf = Vec::new();
    let mut loca = Vec::with_capacity((usize::from(NUM_GLYPHS) + 1) * 4);
    for g in 0..NUM_GLYPHS {
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        if g != 1 {
            glyf.extend_from_slice(&rect_glyph);
        }
    }
    loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());

    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"OS/2", os2),
        (*b"cmap", cmap),
        (*b"glyf", glyf),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"loca", loca),
        (*b"maxp", maxp),
        (*b"name", name),
        (*b"post", post),
    ];
    tables.sort_by_key(|(tag, _)| *tag);

    let num_tables = tables.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&128u16.to_be_bytes());
    out.extend_from_slice(&3u16.to_be_bytes());
    out.extend_from_slice(&((num_tables * 16).saturating_sub(128)).to_be_bytes());

    let mut offset = 12u32 + u32::from(num_tables) * 16;
    for (tag, data) in &tables {
        let len = data.len() as u32;
        out.extend_from_slice(tag);
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&offset.to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
        offset += (len + 3) & !3;
    }
    for (_, data) in tables {
        out.extend_from_slice(&data);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }
    out
}

/// Build an isolated [`SharedTextSystem`] loaded with the deterministic `"OpaleTest"` font.
pub fn build_deterministic_text_system() -> SharedTextSystem {
    let mut text = ParleyTextSystem::empty();
    let families = text.register_font_bytes(deterministic_test_font_bytes());
    assert!(
        families >= 1,
        "minimal deterministic TTF must register OpaleTest family"
    );
    shared_text_system(text)
}

/// Build a deterministic [`SharedTextSystem`] that counts every [`TextSystem::layout`] call.
pub fn build_counting_text_system(layouts: Rc<Cell<usize>>) -> SharedTextSystem {
    struct SharedWrapper(SharedTextSystem, Rc<Cell<usize>>);
    impl std::fmt::Debug for SharedWrapper {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("SharedWrapper").finish()
        }
    }
    impl TextSystem for SharedWrapper {
        fn register_font_bytes(&mut self, bytes: Arc<[u8]>) -> usize {
            self.0.borrow_mut().register_font_bytes(bytes)
        }
        fn layout(&mut self, text: &str, style: &TextStyle, max_width: Option<f32>) -> TextLayout {
            self.1.set(self.1.get() + 1);
            self.0.borrow_mut().layout(text, style, max_width)
        }
        fn layout_display(
            &mut self,
            text: &str,
            style: &TextStyle,
            max_width: Option<f32>,
        ) -> TextLayout {
            self.1.set(self.1.get() + 1);
            self.0.borrow_mut().layout_display(text, style, max_width)
        }
        fn drain_pending_fonts(&mut self) -> Vec<(FontId, FontData)> {
            self.0.borrow_mut().drain_pending_fonts()
        }
        fn registered_fonts(&self) -> &[(FontId, FontData)] {
            &[]
        }
        fn has_pending_fonts(&self) -> bool {
            self.0.borrow().has_pending_fonts()
        }
        fn font_count(&self) -> usize {
            self.0.borrow().font_count()
        }
    }
    shared_text_system(SharedWrapper(build_deterministic_text_system(), layouts))
}

/// Simple colored rectangle widget for headless retained-tree tests.
#[derive(Clone, Copy, Debug)]
pub struct Rectangle {
    color: Color,
    corner_radius: f64,
    preferred_size: Option<Size>,
}

impl Rectangle {
    /// Create a rectangle painted with `color`.
    pub const fn new(color: Color) -> Self {
        Self {
            color,
            corner_radius: 0.0,
            preferred_size: None,
        }
    }

    /// Set a uniform corner radius.
    pub fn rounded(mut self, radius: f64) -> Self {
        self.corner_radius = radius.max(0.0);
        self
    }

    /// Set a preferred logical size.
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.preferred_size = Some(Size::new(width.max(0.0), height.max(0.0)));
        self
    }
}

impl Widget for Rectangle {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let size = match self.preferred_size {
            Some(preferred) => bc.constrain(preferred),
            None => bc.fill_or(Size::ZERO),
        };
        let child_bc = BoxConstraints::loose(size);
        for idx in 0..cx.child_count() {
            if let Some(child) = cx.child_at(idx) {
                cx.layout_child(child, child_bc);
                cx.place_child(child, Point::ZERO);
            }
        }
        size
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bounds = cx.bounds();
        if self.corner_radius > 0.0 {
            cx.scene().fill_rounded_rect(
                RoundedRect::from_rect(bounds, self.corner_radius),
                self.color,
            );
        } else {
            cx.scene().fill_rect(bounds, self.color);
        }
    }
}

/// Fixed-size layout-transparent box widget for headless retained-tree tests.
#[derive(Clone, Copy, Debug)]
pub struct SizedBox {
    width: f64,
    height: f64,
}

impl SizedBox {
    /// Create a box constrained to `(width, height)`.
    pub fn exact(width: f64, height: f64) -> Self {
        Self {
            width: width.max(0.0),
            height: height.max(0.0),
        }
    }
}

impl Widget for SizedBox {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let w = self.width.clamp(bc.min().width, bc.max().width);
        let h = self.height.clamp(bc.min().height, bc.max().height);
        let child_bc = BoxConstraints::tight(Size::new(w, h));
        for idx in 0..cx.child_count() {
            if let Some(child) = cx.child_at(idx) {
                cx.layout_child(child, child_bc);
                cx.place_child(child, Point::ZERO);
            }
        }
        bc.constrain(Size::new(w, h))
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }
}

/// Event-recording test widget for verifying three-phase dispatch, hover, focus, and capture.
pub struct Recorder {
    name: &'static str,
    size: Option<Size>,
    focusable: bool,
    cursor: Option<CursorIcon>,
    stop_on_bubble: bool,
    capture_on_down: bool,
    log: Rc<RefCell<Vec<String>>>,
}

impl Recorder {
    /// Create a recorder logging events under `name`.
    pub fn new(name: &'static str, log: Rc<RefCell<Vec<String>>>) -> Self {
        Self {
            name,
            size: None,
            focusable: false,
            cursor: None,
            stop_on_bubble: false,
            capture_on_down: false,
            log,
        }
    }

    /// Pin this recorder to a fixed logical size.
    pub fn with_size(mut self, w: f64, h: f64) -> Self {
        self.size = Some(Size::new(w, h));
        self
    }

    /// Mark this recorder focusable.
    pub fn focusable(mut self) -> Self {
        self.focusable = true;
        self
    }

    /// Attach a custom hover cursor icon.
    pub fn with_cursor(mut self, cursor: CursorIcon) -> Self {
        self.cursor = Some(cursor);
        self
    }

    /// Stop event propagation on bubble phase for `PointerDown`.
    pub fn stop_on_bubble(mut self) -> Self {
        self.stop_on_bubble = true;
        self
    }

    /// Capture the pointer and override cursor to `Grabbing` on target `PointerDown`.
    pub fn capture_on_down(mut self) -> Self {
        self.capture_on_down = true;
        self
    }
}

impl Widget for Recorder {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let child_bc = match self.size {
            Some(sz) => BoxConstraints::tight(bc.constrain(sz)),
            None => bc.loosen(),
        };
        let mut max_child = Size::ZERO;
        for child in cx.children() {
            let s = cx.layout_child(child, child_bc);
            cx.place_child(child, Point::ZERO);
            max_child.width = max_child.width.max(s.width);
            max_child.height = max_child.height.max(s.height);
        }
        match self.size {
            Some(sz) => bc.constrain(sz),
            None => bc.fill_or(max_child),
        }
    }

    fn focusable(&self) -> bool {
        self.focusable
    }

    fn cursor(&self) -> Option<CursorIcon> {
        self.cursor
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        let phase = match cx.phase() {
            EventPhase::Capture => "cap",
            EventPhase::Target => "tgt",
            EventPhase::Bubble => "bub",
        };
        match event {
            UiEvent::PointerDown { pointer, .. } => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:{phase}:down", self.name));
                if self.capture_on_down && cx.phase() == EventPhase::Target {
                    cx.capture_pointer(*pointer);
                    cx.set_cursor(CursorIcon::Grabbing);
                    cx.mark_dirty(DirtyFlags::PAINT);
                }
                if self.stop_on_bubble && cx.phase() == EventPhase::Bubble {
                    cx.stop_propagation();
                }
            }
            UiEvent::PointerMove { position, .. } => {
                self.log.borrow_mut().push(format!(
                    "{}:{phase}:move({},{})",
                    self.name, position.x, position.y
                ));
            }
            UiEvent::PointerUp { .. } => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:{phase}:up", self.name));
            }
            UiEvent::PointerEnter { .. } => {
                self.log.borrow_mut().push(format!("{}:enter", self.name));
            }
            UiEvent::PointerLeave { .. } => {
                self.log.borrow_mut().push(format!("{}:leave", self.name));
            }
            UiEvent::FocusIn => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:focus_in", self.name));
            }
            UiEvent::FocusOut => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:focus_out", self.name));
            }
            UiEvent::Ime(ImeEvent::Commit(text)) if cx.phase() == EventPhase::Target => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:ime:{text}", self.name));
                cx.mark_handled();
            }
            UiEvent::WindowFocused(false) if cx.phase() == EventPhase::Target => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:win_blur", self.name));
            }
            UiEvent::Scroll { .. } => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:{phase}:scroll", self.name));
            }
            UiEvent::PinchZoom { .. } => {
                self.log
                    .borrow_mut()
                    .push(format!("{}:{phase}:pinch", self.name));
            }
            _ => {}
        }
    }
}
