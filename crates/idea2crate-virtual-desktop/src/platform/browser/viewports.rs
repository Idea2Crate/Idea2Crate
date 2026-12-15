//! Present egui deferred viewports as separate windows on the shared canvas.
use egui::{
    Context, Event, FullOutput, Id, LayerId, Order, PointerButton, Pos2, RawInput, Rect,
    ResizeDirection, Vec2, ViewportBuilder, ViewportClass, ViewportCommand, ViewportEvent,
    ViewportId, ViewportInfo, ViewportOutput, WindowLevel, X11WindowType, accesskit,
    emath::TSTransform,
};
use std::collections::BTreeMap;

use crate::{BrowserSession, PointerSnapshot};

#[derive(Default)]
pub(super) struct Viewports {
    windows: BTreeMap<ViewportId, Window>,
    events: BTreeMap<ViewportId, Vec<Event>>,
    pasted: Vec<(ViewportId, Event)>,
    input: RawInput,
    position: Option<Pos2>,
    hover: Option<ViewportId>,
    focus: Option<ViewportId>,
    capture: Option<ViewportId>,
    buttons: u8,
    keys: BTreeMap<egui::Key, Option<ViewportId>>,
    press_sequence: u64,
    primary: Option<PrimaryPress>,
    gesture: Option<(ViewportId, PointerGesture)>,
}

struct PrimaryPress {
    sequence: u64,
    origin: Pos2,
    released_at: Option<Pos2>,
}

struct PointerGesture {
    origin: Pos2,
    rect: Rect,
    resize: Option<ResizeDirection>,
}

impl PointerGesture {
    fn new(command: ViewportCommand, origin: Pos2, rect: Rect) -> Option<Self> {
        let resize = match command {
            ViewportCommand::StartDrag => None,
            ViewportCommand::BeginResize(direction) => Some(direction),
            _ => return None,
        };
        Some(Self {
            origin,
            rect,
            resize,
        })
    }

    fn is_resize(&self) -> bool {
        self.resize.is_some()
    }

    fn rect_at(&self, pointer: Pos2, min: Vec2, max: Vec2) -> Rect {
        let delta = pointer - self.origin;
        let Some(direction) = self.resize else {
            return self.rect.translate(delta);
        };
        use ResizeDirection::*;
        let axes = match direction {
            West => [-1, 0],
            East => [1, 0],
            North => [0, -1],
            South => [0, 1],
            NorthWest => [-1, -1],
            NorthEast => [1, -1],
            SouthWest => [-1, 1],
            SouthEast => [1, 1],
        };
        let mut rect = self.rect;
        for axis in 0..2 {
            let size = rect.size()[axis];
            match axes[axis] {
                -1 => {
                    rect.min[axis] =
                        rect.max[axis] - (size - delta[axis]).clamp(min[axis], max[axis])
                }
                1 => {
                    rect.max[axis] =
                        rect.min[axis] + (size + delta[axis]).clamp(min[axis], max[axis])
                }
                _ => {}
            }
        }
        rect
    }
}

struct Window {
    declared: ViewportBuilder,
    builder: ViewportBuilder,
    placement: Option<Pos2>,
    size: Option<Vec2>,
    info: ViewportInfo,
    rendered_press: Option<u64>,
}

#[derive(Default)]
struct Output {
    drawing_child: bool,
    root_title: Option<String>,
    pending: BTreeMap<ViewportId, ViewportOutput>,
    children: Vec<ChildOutput>,
    pointer: Option<PointerSnapshot>,
    focus_request: Option<FocusRequest>,
    root_paste: bool,
}

enum FocusRequest {
    Root,
    Window(u64),
}

struct ChildOutput {
    layer: LayerId,
    origin: Vec2,
    focused: bool,
    hovered: bool,
    output: FullOutput,
}

impl Viewports {
    pub(super) fn install(ctx: &Context) -> Self {
        ctx.set_embed_viewports(false);
        ctx.add_plugin(Output::default());
        Self::default()
    }

    pub(super) fn route_input(
        &mut self,
        ctx: &Context,
        input: &mut RawInput,
        sandbox: &BrowserSession,
    ) {
        let (focus_request, root_paste) = ctx
            .with_plugin::<Output, _>(|plugin| {
                (
                    plugin.focus_request.take(),
                    std::mem::take(&mut plugin.root_paste),
                )
            })
            .unwrap_or_default();
        if let Some(request) = focus_request {
            self.focus = match request {
                FocusRequest::Root => None,
                FocusRequest::Window(window) => self
                    .windows
                    .keys()
                    .copied()
                    .find(|&id| Id::unique(id).with("move").value() == window),
            };
        }
        self.events.clear();
        if !input.focused {
            self.capture = None;
            self.buttons = 0;
            self.primary = None;
            self.gesture = None;
            self.keys.clear();
        } else if self.focus.is_some() {
            input
                .events
                .extend(std::mem::take(&mut sandbox.0.lock().clipboard_events));
        }
        for event in std::mem::take(&mut input.events) {
            let target = match &event {
                Event::PointerMoved(pos) => {
                    self.position = Some(*pos);
                    self.pointer_target(ctx)
                }
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } => {
                    self.position = Some(*pos);
                    let hit = self.hit(ctx, *pos);
                    if *pressed && self.buttons == 0 {
                        self.focus = hit;
                        self.capture = self.pointer_target(ctx);
                        if let Some(id) = hit {
                            ctx.move_to_top(self.windows[&id].layer(id));
                        }
                    }
                    let target = self.pointer_target(ctx);
                    let mask = 1 << (*button as u8);
                    if *pressed {
                        self.buttons |= mask;
                    } else {
                        self.buttons &= !mask;
                    }
                    if *button == PointerButton::Primary {
                        if *pressed {
                            self.press_sequence = self.press_sequence.wrapping_add(1);
                            self.primary = Some(PrimaryPress {
                                sequence: self.press_sequence,
                                origin: *pos,
                                released_at: None,
                            });
                            self.gesture = None;
                        } else if let Some(press) = &mut self.primary {
                            press.released_at = Some(*pos);
                        }
                    }
                    target
                }
                Event::PointerGone => {
                    self.position = None;
                    self.hover.take()
                }
                Event::Touch { .. }
                | Event::MiddleClickPaste { .. }
                | Event::MouseMoved(_)
                | Event::MouseWheel { .. }
                | Event::Zoom(_)
                | Event::Rotate(_) => self.pointer_target(ctx),
                Event::ModifiersChanged(modifiers) => {
                    for id in self.windows.keys() {
                        self.events
                            .entry(*id)
                            .or_default()
                            .push(Event::ModifiersChanged(*modifiers));
                    }
                    None
                }
                Event::Key { key, pressed, .. } => {
                    // A key already held at the focus change must not become a
                    // fresh press in the newly focused viewport.
                    if *pressed {
                        let owner = *self.keys.entry(*key).or_insert(self.focus);
                        if owner != self.focus {
                            continue;
                        }
                        owner
                    } else {
                        self.keys.remove(key).unwrap_or(self.focus)
                    }
                }
                Event::Text(_)
                | Event::Ime(_)
                | Event::Copy
                | Event::Cut
                | Event::Paste(_)
                | Event::PasteImage(_) => self.focus,
                _ => None,
            };
            if matches!(event, Event::PointerMoved(_) | Event::PointerButton { .. })
                && self.hover != target
            {
                push_event(input, &mut self.events, self.hover, Event::PointerGone);
                self.hover = target;
            }
            push_event(input, &mut self.events, target, event);
        }
        if root_paste {
            input
                .events
                .extend(super::host::request_paste(sandbox, ViewportId::ROOT));
        }
        for (target, event) in self.pasted.drain(..) {
            let child = (target != ViewportId::ROOT).then_some(target);
            push_event(input, &mut self.events, child, event);
        }
        for (&id, window) in &mut self.windows {
            window.info.focused = Some(input.focused && self.focus == Some(id));
            input.viewports.insert(id, window.info.clone());
        }
        self.input = input.clone();
        self.input.events.clear();
    }

    fn hit(&self, ctx: &Context, point: Pos2) -> Option<ViewportId> {
        let layer = ctx.layer_id_at(point)?;
        self.windows.iter().find_map(|(&id, window)| {
            (!window.passes_pointer() && window.layer(id) == layer).then_some(id)
        })
    }

    fn pointer_target(&self, ctx: &Context) -> Option<ViewportId> {
        if self.buttons != 0 {
            return self.capture;
        }
        let point = self.position?;
        let id = self.hit(ctx, point)?;
        self.windows[&id]
            .info
            .inner_rect?
            .contains(point)
            .then_some(id)
    }

    pub(super) fn show(&mut self, ctx: &Context, sandbox: &BrowserSession) {
        let Some(pending) = ctx.with_plugin::<Output, _>(|plugin| {
            plugin
                .pending
                .iter_mut()
                .map(|(&id, output)| {
                    let commands = std::mem::take(&mut output.commands);
                    (
                        id,
                        ViewportOutput {
                            commands,
                            ..output.clone()
                        },
                    )
                })
                .collect::<BTreeMap<_, _>>()
        }) else {
            return;
        };
        let root = ctx.viewport_rect();
        self.windows.retain(|id, _| pending.contains_key(id));
        self.focus = self.focus.filter(|id| self.windows.contains_key(id));
        self.capture = self.capture.filter(|id| self.windows.contains_key(id));
        for (id, output) in pending {
            let callback = ctx.viewport_for(id, |viewport| {
                (viewport.used || output.parent != ViewportId::ROOT)
                    .then(|| viewport.viewport_ui_cb.clone())
                    .flatten()
            });
            let Some(callback) = callback else {
                self.windows.remove(&id);
                continue;
            };
            let parent = output.parent;
            let mut focus = false;
            let window = self.windows.entry(id).or_insert_with(|| {
                let builder = output.builder.clone();
                focus = builder.active.unwrap_or(true);
                // egui's default window size reserves themed chrome even with
                // a borderless frame. Apply its requested content size once.
                let size = builder
                    .inner_size
                    .filter(|_| builder.decorations == Some(false))
                    .map(|size| size.min(root.size()));
                Window {
                    info: ViewportInfo {
                        parent: Some(parent),
                        ..Default::default()
                    },
                    declared: builder.clone(),
                    builder,
                    placement: None,
                    size,
                    rendered_press: None,
                }
            });
            let (commands, _) = window.declared.patch(output.builder);
            let mut paste = false;
            for command in commands.into_iter().chain(output.commands) {
                if command == ViewportCommand::RequestPaste {
                    paste = true;
                } else if matches!(
                    command,
                    ViewportCommand::StartDrag | ViewportCommand::BeginResize(_)
                ) {
                    if let Some(press) = &self.primary
                        && self.capture == Some(id)
                        && window.rendered_press == Some(press.sequence)
                        && let Some(bounds) = window.info.inner_rect
                        && let Some(gesture) = PointerGesture::new(command, press.origin, bounds)
                    {
                        self.gesture = Some((id, gesture));
                    }
                } else {
                    focus |= window.apply(command);
                }
            }
            if !window.builder.visible.unwrap_or(true) {
                window.info.inner_rect = None;
                window.info.outer_rect = None;
                if self.focus == Some(id) {
                    self.focus = None;
                }
                self.gesture.take_if(|(target, _)| *target == id);
                continue;
            }
            let layer = window.layer(id);
            let passthrough = window.passes_pointer();
            if passthrough {
                if self.capture == Some(id) {
                    self.capture = None;
                    self.gesture = None;
                }
                if self.hover == Some(id) {
                    self.hover = None;
                    self.events.entry(id).or_default().push(Event::PointerGone);
                }
            }
            if focus {
                self.focus = Some(id);
                ctx.move_to_top(layer);
            }
            let focused = self.input.focused && self.focus == Some(id);
            let hovered = self.hover == Some(id);
            if let Some((target, gesture)) = &self.gesture
                && *target == id
                && let Some(press) = &self.primary
            {
                let allowed =
                    focused && (!gesture.is_resize() || window.builder.resizable.unwrap_or(true));
                if allowed && let Some(pointer) = press.released_at.or(self.position) {
                    window.apply_gesture(gesture, pointer, root, ctx.pixels_per_point().recip());
                }
                if !allowed || press.released_at.is_some() {
                    self.gesture = None;
                }
            }
            window.rendered_press = self
                .primary
                .as_ref()
                .filter(|press| focused && self.capture == Some(id) && press.released_at.is_none())
                .map(|press| press.sequence);
            let mut input = self.input.clone();
            input.viewport_id = id;
            // A new viewport otherwise defaults to a different texture limit.
            // Both viewports paint from the same atlas on this canvas.
            input.max_texture_side = Some(ctx.input(|root_input| root_input.max_texture_side));
            input.focused = focused;
            input.events = self.events.remove(&id).unwrap_or_default();
            if paste {
                input.events.extend(super::host::request_paste(sandbox, id));
            }
            if !hovered {
                input.dropped_files.clear();
                input.hovered_files.clear();
            }

            let borderless = window.builder.decorations == Some(false);
            let transparent = window.builder.transparent == Some(true);
            let title = window.builder.title.clone();
            let paint = |ui: &mut egui::Ui, info: &mut ViewportInfo| {
                let bounds = ui.available_rect_before_wrap();
                ui.allocate_space(bounds.size());
                if ui.is_sizing_pass() {
                    return;
                }
                if borderless && !transparent {
                    ui.painter()
                        .rect_filled(bounds, 0, ui.visuals().window_fill());
                }
                if borderless && !passthrough {
                    ctx.layer_painter(layer).with_clip_rect(root).rect_stroke(
                        bounds,
                        0,
                        super::surface::window_edge(ctx),
                        egui::StrokeKind::Outside,
                    );
                }
                info.title = title;
                info.monitor_size = Some(root.size());
                info.inner_rect = Some(bounds);
                info.native_pixels_per_point = Some(ctx.pixels_per_point() / ctx.zoom_factor());
                info.focused = Some(focused);
                info.occluded = Some(false);
                info.minimized = Some(false);
                input.viewports.insert(id, info.take());
                input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, bounds.size()));
                input.safe_area_insets = None;
                let origin = bounds.min.to_vec2();
                for event in &mut input.events {
                    translate_event(event, -origin);
                }
                ctx.with_plugin::<Output, _>(|plugin| plugin.drawing_child = true);
                let mut leave_tab_order = false;
                let mut output = ctx.run_ui(input, |ui| {
                    if !focused && ui.ctx().input(|input| input.pointer.any_down()) {
                        ui.ctx()
                            .input_mut(|input| input.pointer = Default::default());
                        ui.ctx().stop_dragging();
                        egui::DragAndDrop::clear_payload(ui.ctx());
                    }
                    callback(ui);
                    leave_tab_order |= focused
                        && !ui.ctx().egui_wants_keyboard_input()
                        && ui.input(|input| {
                            input.events.iter().any(|event| {
                                matches!(event, Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. }
                                    if !modifiers.any() || modifiers.shift_only())
                            })
                        });
                });
                if leave_tab_order {
                    self.focus = (parent != ViewportId::ROOT).then_some(parent);
                    ctx.request_repaint();
                }
                let pointer = hovered.then(|| child_pointer(ctx, id, origin)).flatten();
                ctx.graphics_mut(|graphics| {
                    let list = graphics.entry(layer);
                    let transform = TSTransform::from_translation(origin);
                    for mut shape in std::mem::take(&mut output.shapes) {
                        shape.transform(transform);
                        let clip = shape.clip_rect.intersect(bounds);
                        let transform = shape.transform_after_tessellation;
                        let start = list.add(transform.inverse() * clip, shape.shape);
                        list.transform_after_rounding_range(start, list.next_idx(), transform);
                    }
                });
                ctx.with_plugin::<Output, _>(|plugin| {
                    plugin.drawing_child = false;
                    plugin.children.push(ChildOutput {
                        layer,
                        origin,
                        focused,
                        hovered,
                        output,
                    });
                    if hovered {
                        plugin.pointer = pointer;
                    }
                });
            };
            let mut open = true;
            let shown = window.show_shell(ctx, id, root, &mut open, paint);
            if let Some(rect) = shown {
                window.info.outer_rect = Some(rect);
                if !open {
                    window.info.events.push(ViewportEvent::Close);
                    ctx.request_repaint();
                }
            }
        }
        self.focus = self.focus.filter(|id| self.windows.contains_key(id));
        self.gesture
            .take_if(|(target, _)| !self.windows.contains_key(target));
    }

    pub(super) fn paste_into(&mut self, viewport: u64, event: Event) {
        if let Some(target) = std::iter::once(ViewportId::ROOT)
            .chain(self.windows.keys().copied())
            .find(|id| id.0.value() == viewport)
        {
            self.pasted.push((target, event));
        }
    }
}

impl Window {
    fn passes_pointer(&self) -> bool {
        self.builder.mouse_passthrough.unwrap_or(false)
    }

    fn show_shell(
        &mut self,
        ctx: &Context,
        id: ViewportId,
        root: Rect,
        open: &mut bool,
        paint: impl FnOnce(&mut egui::Ui, &mut ViewportInfo),
    ) -> Option<Rect> {
        let layer = self.layer(id);
        if self.builder.window_type == Some(X11WindowType::Tooltip) {
            // A tooltip is a non-window accessibility node on the desktop,
            // even if a tiny child viewport owns it.
            let size = self.size.or(self.builder.inner_size)?.min(root.size());
            let position = self.placement.or(self.builder.position)?;
            let area = egui::Area::new(layer.id)
                .kind(egui::UiKind::Tooltip)
                .order(layer.order)
                .interactable(!self.passes_pointer())
                .fade_in(false)
                .fixed_pos(position)
                .default_size(size)
                .constrain_to(root);
            ctx.move_to_top(layer);
            return Some(
                area.show(ctx, |ui| {
                    ui.set_min_size(size);
                    ui.set_max_size(size);
                    paint(ui, &mut self.info);
                })
                .response
                .rect,
            );
        }

        let mut shell = egui::Window::from_viewport(id, self.builder.clone())
            .order(layer.order)
            .interactable(!self.passes_pointer())
            .frame(super::surface::window_frame(ctx))
            .collapsible(false)
            .fade_in(false)
            .fade_out(false)
            .constrain_to(root);
        let borderless = self.builder.decorations == Some(false);
        if borderless {
            shell = shell
                .frame(egui::Frame::NONE)
                .movable(false)
                .min_size(self.minimum_size(ctx.pixels_per_point().recip()));
        }
        if let Some(position) = self.builder.position {
            shell = shell.default_pos(position);
        }
        if let Some(position) = self.placement.take() {
            shell = shell.current_pos(position);
        }
        if let Some(size) = self.size.take() {
            shell = shell.fixed_size(size + self.chrome_size());
        }
        if self.builder.close_button.unwrap_or(true) {
            shell = shell.open(open);
        }
        shell
            .show(ctx, |ui| paint(ui, &mut self.info))
            .map(|shown| shown.response.rect)
    }

    fn layer(&self, id: ViewportId) -> LayerId {
        let order = match (self.builder.window_level, self.builder.window_type) {
            (_, Some(X11WindowType::Tooltip)) => Order::Tooltip,
            // A floating toolbox stays above its document even when the
            // document takes keyboard focus.
            (
                Some(WindowLevel::AlwaysOnTop),
                Some(X11WindowType::Toolbar | X11WindowType::Utility),
            ) => Order::Tooltip,
            (Some(WindowLevel::AlwaysOnTop), _) => Order::Foreground,
            _ => Order::Middle,
        };
        LayerId::new(order, Id::unique(id))
    }

    fn chrome_size(&self) -> Vec2 {
        self.info
            .outer_rect
            .zip(self.info.inner_rect)
            .map_or(Vec2::ZERO, |(outer, inner)| {
                (outer.size() - inner.size()).max(Vec2::ZERO)
            })
    }

    fn minimum_size(&self, pixel: f32) -> Vec2 {
        self.builder
            .min_inner_size
            .unwrap_or(Vec2::ZERO)
            .max(Vec2::splat(pixel))
    }

    fn apply_gesture(
        &mut self,
        gesture: &PointerGesture,
        pointer: Pos2,
        desktop: Rect,
        pixel: f32,
    ) {
        let (Some(outer), Some(inner)) = (self.info.outer_rect, self.info.inner_rect) else {
            return;
        };
        let available = desktop.size() - self.chrome_size();
        let max = self
            .builder
            .max_inner_size
            .unwrap_or(available)
            .min(available)
            .max(Vec2::splat(pixel));
        let min = self.minimum_size(pixel).min(max);
        let requested = gesture.rect_at(pointer, min, max);
        if requested.min != inner.min {
            self.placement = Some(outer.min + (requested.min - inner.min));
        }
        if gesture.is_resize() && requested.size() != inner.size() {
            self.size = Some(requested.size());
        }
    }

    fn apply(&mut self, command: ViewportCommand) -> bool {
        match command {
            ViewportCommand::Title(title) => self.builder.title = Some(title),
            ViewportCommand::Visible(visible) => self.builder.visible = Some(visible),
            ViewportCommand::OuterPosition(position) => self.placement = Some(position),
            ViewportCommand::InnerSize(size) => self.size = Some(size),
            ViewportCommand::MinInnerSize(size) => self.builder.min_inner_size = Some(size),
            ViewportCommand::MaxInnerSize(size) => self.builder.max_inner_size = Some(size),
            ViewportCommand::Resizable(resizable) => self.builder.resizable = Some(resizable),
            ViewportCommand::WindowLevel(level) => self.builder.window_level = Some(level),
            ViewportCommand::Transparent(value) => self.builder.transparent = Some(value),
            ViewportCommand::MousePassthrough(value) => {
                self.builder.mouse_passthrough = Some(value)
            }
            ViewportCommand::Decorations(decorations) => {
                self.builder.decorations = Some(decorations)
            }
            ViewportCommand::EnableButtons { close, .. } => self.builder.close_button = Some(close),
            ViewportCommand::Close => self.info.events.push(ViewportEvent::Close),
            ViewportCommand::CancelClose => self.info.events.clear(),
            ViewportCommand::Focus => return true,
            _ => {}
        }
        false
    }
}

impl egui::plugin::Plugin for Output {
    fn debug_name(&self) -> &'static str {
        "sandbox-viewports"
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        if self.drawing_child {
            return;
        }
        let mut pending = BTreeMap::new();
        output.viewport_output.retain(|&id, viewport| {
            if id == ViewportId::ROOT {
                viewport.commands.retain(|command| {
                    match command {
                        ViewportCommand::Focus => self.focus_request = Some(FocusRequest::Root),
                        ViewportCommand::RequestPaste => self.root_paste = true,
                        ViewportCommand::Title(title) => self.root_title = Some(title.clone()),
                        _ => return true,
                    }
                    ctx.request_repaint();
                    false
                });
                return true;
            }
            if viewport.class == ViewportClass::Deferred {
                pending.insert(id, viewport.clone());
            }
            false
        });
        if pending.len() != self.pending.len()
            || pending.iter().any(|(id, window)| {
                self.pending
                    .get(id)
                    .is_none_or(|previous| previous.builder != window.builder)
                    || !window.commands.is_empty()
            })
        {
            ctx.request_repaint();
        }
        self.pending = pending;

        let platform = &mut output.platform_output;
        let mut textures = egui::TexturesDelta::default();
        for child in self.children.drain(..) {
            textures.append(child.output.textures_delta);
            let mut child_platform = child.output.platform_output;
            platform.commands.append(&mut child_platform.commands);
            if child.hovered {
                platform.cursor_icon = child_platform.cursor_icon;
                platform.cursor_image = child_platform.cursor_image;
                platform.mutable_text_under_cursor = child_platform.mutable_text_under_cursor;
            }
            if child.focused {
                platform.ime = child_platform.ime.map(|mut ime| {
                    ime.rect = ime.rect.translate(child.origin);
                    ime.cursor_rect = ime.cursor_rect.translate(child.origin);
                    ime
                });
            }
            if let (Some(tree), Some(update)) = (
                &mut platform.accesskit_update,
                child_platform.accesskit_update,
            ) {
                let bounds = ctx.memory(|memory| memory.area_rect(child.layer.id));
                merge_tree(
                    tree,
                    update,
                    child.layer,
                    child.origin,
                    bounds,
                    child.focused,
                );
            }
        }
        textures.append(std::mem::take(&mut output.textures_delta));
        output.textures_delta = textures;
    }
}

pub(crate) fn drawing_child(ctx: &Context) -> bool {
    ctx.with_plugin::<Output, _>(|plugin| plugin.drawing_child)
        .unwrap_or(false)
}

pub(super) fn take_root_title(ctx: &Context) -> Option<String> {
    ctx.with_plugin::<Output, _>(|plugin| plugin.root_title.take())
        .flatten()
}

pub(crate) fn pointer(ctx: &Context) -> Option<PointerSnapshot> {
    ctx.with_plugin::<Output, _>(|plugin| plugin.pointer.take())
        .flatten()
}

pub(super) fn focus_from_desktop(ctx: &Context, window: Option<u64>) {
    ctx.with_plugin::<Output, _>(|plugin| {
        plugin.focus_request = Some(window.map_or(FocusRequest::Root, FocusRequest::Window));
    });
}

fn push_event(
    input: &mut RawInput,
    children: &mut BTreeMap<ViewportId, Vec<Event>>,
    target: Option<ViewportId>,
    event: Event,
) {
    if let Some(id) = target {
        children.entry(id).or_default().push(event);
    } else {
        input.events.push(event);
    }
}

fn translate_event(event: &mut Event, offset: Vec2) {
    match event {
        Event::PointerMoved(pos)
        | Event::PointerButton { pos, .. }
        | Event::Touch { pos, .. }
        | Event::MiddleClickPaste { pos, .. } => *pos += offset,
        _ => {}
    }
}

fn child_pointer(ctx: &Context, id: ViewportId, origin: Vec2) -> Option<PointerSnapshot> {
    ctx.viewport_for(id, |viewport| {
        viewport.input.pointer.hover_pos().map(|position| {
            let mut hovered = viewport
                .interact_widgets
                .hovered
                .iter()
                .map(|id| id.value().to_string())
                .collect::<Vec<_>>();
            hovered.sort_unstable();
            PointerSnapshot {
                position: (position + origin).into(),
                hovered,
            }
        })
    })
}

fn merge_tree(
    root: &mut accesskit::TreeUpdate,
    child: accesskit::TreeUpdate,
    layer: LayerId,
    origin: Vec2,
    bounds: Option<Rect>,
    focused: bool,
) {
    let Some(child_root) = child.tree.map(|tree| tree.root) else {
        return;
    };
    let shell = layer.id.with("move").accesskit_id();
    let Some(parent) = root.nodes.iter().position(|(id, _)| *id == shell) else {
        return;
    };
    let mut children = root.nodes[parent].1.children().to_vec();
    for (id, mut node) in child.nodes {
        if id == child_root {
            children.extend_from_slice(node.children());
            continue;
        }
        if let Some(bounds) = node.bounds() {
            let (x, y) = (origin.x as f64, origin.y as f64);
            node.set_bounds(accesskit::Rect::new(
                bounds.x0 + x,
                bounds.y0 + y,
                bounds.x1 + x,
                bounds.y1 + y,
            ));
        }
        root.nodes.push((id, node));
    }
    root.nodes[parent].1.set_children(children);
    if let Some(bounds) = bounds {
        // Area's accessibility response is created before its contents lay
        // out. Publish the same final bounds that the compositor uses.
        root.nodes[parent].1.set_bounds(accesskit::Rect::new(
            f64::from(bounds.min.x),
            f64::from(bounds.min.y),
            f64::from(bounds.max.x),
            f64::from(bounds.max.y),
        ));
    }
    if focused {
        root.focus = if child.focus == child_root {
            shell
        } else {
            child.focus
        };
    }
}
