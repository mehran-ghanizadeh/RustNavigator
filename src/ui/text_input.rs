use crate::platform::theme::ThemePalette;
use gpui::prelude::*;
use gpui::{
    canvas, div, fill, point, px, rgba, size, Bounds, ClipboardItem, Context, FocusHandle,
    Focusable, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Render, ShapedLine, SharedString, TextRun, Window,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Debug)]
pub enum TextInputEvent {
    Changed(String),
    Submitted(String),
    ShiftSubmit(String),
    CtrlSubmit(String),
    Escape,
    ArrowUp,
    ArrowDown,
    PageUp,
    PageDown,
    RightClicked { x: f32, y: f32 },
}

struct TextLayoutCache {
    origin_x: f32,
    scroll_x: f32,
    shaped: ShapedLine,
    /// Maps each display-string char index to byte offset in `value` (len = chars + 1).
    value_char_bytes: Vec<usize>,
    /// Maps each display-string char index to byte offset in `display_text` (len = chars + 1).
    display_char_bytes: Vec<usize>,
}

impl TextLayoutCache {
    fn value_byte_for_x(&self, mouse_x: f32) -> usize {
        let local_x = px((mouse_x - self.origin_x + self.scroll_x).max(0.0));
        let disp_byte = self.shaped.closest_index_for_x(local_x);
        // Find matching char index from display_char_bytes
        let char_idx = match self.display_char_bytes.binary_search(&disp_byte) {
            Ok(i) => i,
            Err(i) => i.min(self.value_char_bytes.len().saturating_sub(1)),
        };
        self.value_char_bytes
            .get(char_idx)
            .copied()
            .unwrap_or_else(|| *self.value_char_bytes.last().unwrap_or(&0))
    }
}

pub struct TextInput {
    focus_handle: FocusHandle,
    value: String,
    placeholder: SharedString,
    cursor: usize,
    selection_anchor: Option<usize>,
    dragging: bool,
    cursor_visible: bool,
    scroll_x: Rc<RefCell<f32>>,
    last_layout: Rc<RefCell<Option<TextLayoutCache>>>,
    select_all_on_focus: bool,
    is_password: bool,
    palette: ThemePalette,
    height_px: f32,
}

impl TextInput {
    pub fn new(
        placeholder: impl Into<SharedString>,
        palette: ThemePalette,
        cx: &mut Context<Self>,
    ) -> Self {
        // Blink cursor every 530ms
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(530))
                .await;
            let ok = this.update(cx, |ti, cx| {
                ti.cursor_visible = !ti.cursor_visible;
                cx.notify();
            });
            if ok.is_err() {
                break;
            }
        })
        .detach();

        Self {
            focus_handle: cx.focus_handle(),
            value: String::new(),
            placeholder: placeholder.into(),
            cursor: 0,
            selection_anchor: None,
            dragging: false,
            cursor_visible: true,
            scroll_x: Rc::new(RefCell::new(0.0)),
            last_layout: Rc::new(RefCell::new(None)),
            select_all_on_focus: false,
            is_password: false,
            palette,
            height_px: 28.0,
        }
    }

    pub fn with_select_all_on_focus(mut self, enabled: bool) -> Self {
        self.select_all_on_focus = enabled;
        self
    }

    pub fn with_password(mut self, enabled: bool) -> Self {
        self.is_password = enabled;
        self
    }

    pub fn with_height(mut self, h: f32) -> Self {
        self.height_px = h;
        self
    }

    pub fn set_height(&mut self, h: f32, cx: &mut Context<Self>) {
        self.height_px = h;
        cx.notify();
    }

    pub fn set_palette(&mut self, palette: ThemePalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn set_value(&mut self, val: impl Into<String>, cx: &mut Context<Self>) {
        self.value = val.into();
        self.cursor = self.value.len();
        self.selection_anchor = None;
        *self.scroll_x.borrow_mut() = 0.0;
        cx.notify();
    }

    fn selection_range(&self) -> Option<(usize, usize)> {
        let anchor = self.selection_anchor?;
        let a = anchor.min(self.value.len());
        let b = self.cursor.min(self.value.len());
        if a == b {
            None
        } else {
            Some((a.min(b), a.max(b)))
        }
    }

    fn delete_selection(&mut self) -> bool {
        if let Some((start, end)) = self.selection_range() {
            self.value.drain(start..end);
            self.cursor = start;
            self.selection_anchor = None;
            true
        } else {
            false
        }
    }

    pub fn focus_and_select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::platform::win32::focus_window_hwnd(window);
        window.focus(&self.focus_handle, cx);
        self.cursor = self.value.len();
        self.selection_anchor = if self.value.is_empty() { None } else { Some(0) };
        self.cursor_visible = true;
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.cursor = self.value.len();
        self.selection_anchor = if self.value.is_empty() { None } else { Some(0) };
        self.cursor_visible = true;
        cx.notify();
    }

    fn select_word_at(&mut self, byte_idx: usize) {
        let idx = byte_idx.min(self.value.len());
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let mut start = idx;
        for (i, c) in self.value[..idx].char_indices().rev() {
            if is_word(c) {
                start = i;
            } else {
                break;
            }
        }
        let mut end = idx;
        for (i, c) in self.value[idx..].char_indices() {
            if is_word(c) {
                end = idx + i + c.len_utf8();
            } else {
                break;
            }
        }
        if start == end && idx < self.value.len() {
            end = self.next_char_boundary(idx);
        }
        self.selection_anchor = Some(start);
        self.cursor = end;
    }

    pub fn cut(&mut self, cx: &mut Context<Self>) {
        if let Some((start, end)) = self.selection_range() {
            let slice = self.value[start..end].to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(slice));
            self.value.drain(start..end);
            self.cursor = start;
            self.selection_anchor = None;
            self.cursor_visible = true;
            cx.emit(TextInputEvent::Changed(self.value.clone()));
            cx.notify();
        } else if !self.value.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.value.clone()));
            self.value.clear();
            self.cursor = 0;
            self.selection_anchor = None;
            self.cursor_visible = true;
            cx.emit(TextInputEvent::Changed(String::new()));
            cx.notify();
        }
    }

    pub fn copy(&self, cx: &mut Context<Self>) {
        if let Some((start, end)) = self.selection_range() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.value[start..end].to_string()));
        } else if !self.value.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.value.clone()));
        }
    }

    pub fn paste(&mut self, cx: &mut Context<Self>) -> String {
        if let Some(item) = cx.read_from_clipboard() {
            if let Some(text) = item.text() {
                let clean: String = text.chars().filter(|&c| c != '\r' && c != '\n').collect();
                self.insert_str(&clean, cx);
            }
        }
        self.value.clone()
    }

    fn insert_str(&mut self, s: &str, cx: &mut Context<Self>) {
        self.delete_selection();
        let idx = self.cursor.min(self.value.len());
        self.value.insert_str(idx, s);
        self.cursor = idx + s.len();
        self.cursor_visible = true;
        cx.emit(TextInputEvent::Changed(self.value.clone()));
        cx.notify();
    }

    fn prev_char_boundary(&self, pos: usize) -> usize {
        self.value[..pos.min(self.value.len())]
            .char_indices()
            .last()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn next_char_boundary(&self, pos: usize) -> usize {
        let p = pos.min(self.value.len());
        self.value[p..]
            .chars()
            .next()
            .map(|c| p + c.len_utf8())
            .unwrap_or(self.value.len())
    }

    fn move_cursor(&mut self, new_pos: usize, extend_selection: bool) {
        if extend_selection {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(self.cursor);
            }
        } else {
            self.selection_anchor = None;
        }
        self.cursor = new_pos.min(self.value.len());
        self.cursor_visible = true;
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;

        if ctrl {
            match ks.key.as_str() {
                "a" => {
                    self.select_all(cx);
                    return;
                }
                "c" => {
                    self.copy(cx);
                    return;
                }
                "x" => {
                    self.cut(cx);
                    return;
                }
                "v" => {
                    self.paste(cx);
                    return;
                }
                _ => {}
            }
        }

        match ks.key.as_str() {
            "enter" => {
                self.selection_anchor = None;
                self.cursor_visible = true;
                if ctrl {
                    cx.emit(TextInputEvent::CtrlSubmit(self.value.clone()));
                } else if shift {
                    cx.emit(TextInputEvent::ShiftSubmit(self.value.clone()));
                } else {
                    cx.emit(TextInputEvent::Submitted(self.value.clone()));
                }
                cx.notify();
            }
            "escape" => {
                cx.emit(TextInputEvent::Escape);
            }
            "up" => {
                cx.emit(TextInputEvent::ArrowUp);
            }
            "down" => {
                cx.emit(TextInputEvent::ArrowDown);
            }
            "pageup" => {
                cx.emit(TextInputEvent::PageUp);
            }
            "pagedown" => {
                cx.emit(TextInputEvent::PageDown);
            }
            "backspace" => {
                if self.delete_selection() {
                    self.cursor_visible = true;
                    cx.emit(TextInputEvent::Changed(self.value.clone()));
                } else if self.cursor > 0 {
                    let prev = self.prev_char_boundary(self.cursor);
                    self.value.drain(prev..self.cursor);
                    self.cursor = prev;
                    self.cursor_visible = true;
                    cx.emit(TextInputEvent::Changed(self.value.clone()));
                }
                cx.notify();
            }
            "delete" => {
                if self.delete_selection() {
                    self.cursor_visible = true;
                    cx.emit(TextInputEvent::Changed(self.value.clone()));
                } else if self.cursor < self.value.len() {
                    let next = self.next_char_boundary(self.cursor);
                    self.value.drain(self.cursor..next);
                    self.cursor_visible = true;
                    cx.emit(TextInputEvent::Changed(self.value.clone()));
                }
                cx.notify();
            }
            "left" => {
                if !shift {
                    if let Some((start, _)) = self.selection_range() {
                        self.move_cursor(start, false);
                        cx.notify();
                        return;
                    }
                }
                let prev = self.prev_char_boundary(self.cursor);
                self.move_cursor(prev, shift);
                cx.notify();
            }
            "right" => {
                if !shift {
                    if let Some((_, end)) = self.selection_range() {
                        self.move_cursor(end, false);
                        cx.notify();
                        return;
                    }
                }
                let next = self.next_char_boundary(self.cursor);
                self.move_cursor(next, shift);
                cx.notify();
            }
            "home" => {
                self.move_cursor(0, shift);
                cx.notify();
            }
            "end" => {
                self.move_cursor(self.value.len(), shift);
                cx.notify();
            }
            _ => {
                if !ctrl && !ks.modifiers.alt {
                    if let Some(ref ch) = ks.key_char {
                        if !ch.chars().any(|c| c.is_control()) {
                            self.insert_str(ch, cx);
                        }
                    }
                }
            }
        }
    }
}

impl gpui::EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let p = self.palette;

        let value_snapshot = self.value.clone();
        let placeholder_snapshot = self.placeholder.clone();
        let is_password = self.is_password;
        let cursor_byte = self.cursor.min(value_snapshot.len());
        let sel_range = self.selection_range();
        let cursor_visible = self.cursor_visible;
        let last_layout = self.last_layout.clone();
        let scroll_x_rc = self.scroll_x.clone();

        let text_canvas = canvas(
            |_bounds, _window, _cx| (),
            move |bounds: Bounds<Pixels>, _, window: &mut Window, cx: &mut gpui::App| {
                let show_placeholder = value_snapshot.is_empty() && !focused;
                let (display_text, value_char_bytes, display_char_bytes) = if show_placeholder {
                    (
                        placeholder_snapshot.to_string(),
                        vec![0usize],
                        vec![0usize],
                    )
                } else if is_password {
                    let mut v_bytes = Vec::new();
                    let mut d_bytes = Vec::new();
                    let mut disp = String::new();
                    for (bi, _) in value_snapshot.char_indices() {
                        v_bytes.push(bi);
                        d_bytes.push(disp.len());
                        disp.push('•');
                    }
                    v_bytes.push(value_snapshot.len());
                    d_bytes.push(disp.len());
                    (disp, v_bytes, d_bytes)
                } else {
                    let mut bytes: Vec<usize> =
                        value_snapshot.char_indices().map(|(bi, _)| bi).collect();
                    bytes.push(value_snapshot.len());
                    (value_snapshot.clone(), bytes.clone(), bytes)
                };

                let text_color = if show_placeholder { p.muted_fg } else { p.chrome_fg };
                let style = window.text_style();
                let font_size = px(12.5);
                let run = TextRun {
                    len: display_text.len(),
                    font: style.font(),
                    color: text_color.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };

                let shaped = window.text_system().shape_line(
                    SharedString::from(display_text),
                    font_size,
                    &[run],
                    None,
                );

                // Helper to map value byte offset -> display byte offset
                let to_disp_byte = |v_byte: usize| -> usize {
                    let ci = match value_char_bytes.binary_search(&v_byte) {
                        Ok(i) => i,
                        Err(i) => i.min(display_char_bytes.len().saturating_sub(1)),
                    };
                    display_char_bytes.get(ci).copied().unwrap_or(0)
                };

                let caret_x_f = if show_placeholder {
                    0.0
                } else {
                    f32::from(shaped.x_for_index(to_disp_byte(cursor_byte)))
                };

                let avail_w = f32::from(bounds.size.width).max(1.0);
                let mut scroll_x = *scroll_x_rc.borrow();
                if focused {
                    if caret_x_f - scroll_x > avail_w - 4.0 {
                        scroll_x = (caret_x_f - avail_w + 8.0).max(0.0);
                    } else if caret_x_f - scroll_x < 0.0 {
                        scroll_x = (caret_x_f - 4.0).max(0.0);
                    }
                    let total_w = f32::from(shaped.width);
                    if total_w <= avail_w {
                        scroll_x = 0.0;
                    }
                    *scroll_x_rc.borrow_mut() = scroll_x;
                } else {
                    scroll_x = 0.0;
                    *scroll_x_rc.borrow_mut() = 0.0;
                }

                // Paint selection highlight when focused
                if focused {
                    if let Some((s_byte, e_byte)) = sel_range {
                        let x0 = f32::from(shaped.x_for_index(to_disp_byte(s_byte))) - scroll_x;
                        let x1 = f32::from(shaped.x_for_index(to_disp_byte(e_byte))) - scroll_x;
                        let vis_x0 = x0.clamp(0.0, avail_w);
                        let vis_x1 = x1.clamp(0.0, avail_w);
                        if vis_x1 > vis_x0 {
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(
                                        bounds.origin.x + px(vis_x0),
                                        bounds.origin.y + px(3.0),
                                    ),
                                    size(
                                        px(vis_x1 - vis_x0),
                                        (bounds.size.height - px(6.0)).max(px(12.0)),
                                    ),
                                ),
                                rgba(0x0078D455),
                            ));
                        }
                    }
                }

                // Paint shaped text line vertically centered (with +0.5px optical balance)
                let line_h = px(15.0);
                let text_y =
                    bounds.origin.y + ((bounds.size.height - line_h) / 2.0).max(px(0.0)) + px(0.5);
                let _ = shaped.paint(
                    point(bounds.origin.x - px(scroll_x), text_y),
                    line_h,
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                );

                // Paint crisp 1px blinking caret when focused
                if focused && cursor_visible {
                    let cx_pos = (caret_x_f - scroll_x).clamp(0.0, avail_w - 1.0);
                    window.paint_quad(fill(
                        Bounds::new(
                            point(bounds.origin.x + px(cx_pos), bounds.origin.y + px(4.0)),
                            size(px(1.0), (bounds.size.height - px(8.0)).max(px(12.0))),
                        ),
                        p.accent,
                    ));
                }

                *last_layout.borrow_mut() = Some(TextLayoutCache {
                    origin_x: f32::from(bounds.origin.x),
                    scroll_x,
                    shaped,
                    value_char_bytes,
                    display_char_bytes,
                });
            },
        )
        .size_full();

        div()
            .id(SharedString::from(format!("ti_{:?}", cx.entity_id())))
            .track_focus(&self.focus_handle)
            .flex()
            .items_center()
            .w_full()
            .h(px(self.height_px))
            .px(px(9.0))
            .bg(p.field_bg)
            .border_1()
            .border_color(if focused { p.accent } else { p.field_border })
            .rounded(px(5.0))
            .cursor_text()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let was_focused = this.focus_handle.is_focused(window);
                    crate::platform::win32::focus_window_hwnd(window);
                    window.focus(&this.focus_handle, cx);
                    this.cursor_visible = true;

                    let clicked_byte = this
                        .last_layout
                        .borrow()
                        .as_ref()
                        .map(|c| c.value_byte_for_x(f32::from(ev.position.x)))
                        .unwrap_or(this.value.len());

                    if ev.click_count >= 3 {
                        this.select_all(cx);
                        this.dragging = false;
                    } else if ev.click_count == 2 {
                        this.select_word_at(clicked_byte);
                        this.dragging = false;
                    } else if !was_focused && this.select_all_on_focus && !this.value.is_empty() {
                        this.select_all(cx);
                        this.dragging = false;
                    } else if ev.modifiers.shift {
                        if this.selection_anchor.is_none() {
                            this.selection_anchor = Some(this.cursor);
                        }
                        this.cursor = clicked_byte;
                        this.dragging = true;
                    } else {
                        this.cursor = clicked_byte;
                        this.selection_anchor = Some(clicked_byte);
                        this.dragging = true;
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _window, cx| {
                if !this.dragging {
                    return;
                }
                if let Some(byte_idx) = this
                    .last_layout
                    .borrow()
                    .as_ref()
                    .map(|c| c.value_byte_for_x(f32::from(ev.position.x)))
                {
                    if this.cursor != byte_idx {
                        this.cursor = byte_idx;
                        this.cursor_visible = true;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                    if this.dragging {
                        this.dragging = false;
                        if this.selection_anchor == Some(this.cursor) {
                            this.selection_anchor = None;
                        }
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    crate::platform::win32::focus_window_hwnd(window);
                    window.focus(&this.focus_handle, cx);
                    this.cursor_visible = true;
                    cx.emit(TextInputEvent::RightClicked {
                        x: f32::from(ev.position.x),
                        y: f32::from(ev.position.y),
                    });
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(Self::on_key_down))
            .child(text_canvas)
    }
}
