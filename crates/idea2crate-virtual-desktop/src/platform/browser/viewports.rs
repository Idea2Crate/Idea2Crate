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
    primary: Option<PrimaryPress>,
}

// Deferred commands may arrive after release. Only the window that drew this
// press can start a gesture, and a new press always starts with a clean slate.
#[derive(Default)]
struct PrimaryPress {
    owner: ViewportId,
    origin: Pos2,
    released_at: Option<Pos2>,
    rendered: bool,
    gesture: Option<PointerGesture>,
}

struct PointerGesture {
    rect: Rect,
    resize: Option<ResizeDirection>,
}

impl PointerGesture {
    fn rect_at(&self, delta: Vec2, min: Vec2, max: Vec2) -> Rect {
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

#[derive(Default)]
struct Window {
    declared: ViewportBuilder,
    builder: ViewportBuilder,
    placement: Option<Pos2>,
    size: Option<Vec2>,
    info: ViewportInfo,
}

#[derive(Default)]
struct Output {
    drawing_child: bool,
    tooltip: Option<(Id, egui::WidgetText)>,
    root_title: Option<String>,
    pending: BTreeMap<ViewportId, ViewportOutput>,
    children: Vec<ChildOutput>,
    pointer: Option<PointerSnapshot>,
    focus_request: Option<FocusRequest>,
    root_paste: bool,
}

enum FocusRequest {
    Root,
    Window(LayerId),
}

struct ChildOutput {
    shell: accesskit::NodeId,
    bounds: Rect,
    origin: Vec2,
    focused: bool,
    hovered: bool,
    textures: egui::TexturesDelta,
    platform: egui::PlatformOutput,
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
                FocusRequest::Window(layer) => self.viewport_for_layer(layer),
            };
        }
        self.events.clear();
        // A window or modal can cover a stationary pointer without a DOM move.
        // Retire the old hover. Keep an active drag with its original target.
        if self.hover.is_some() && self.pointer_target(ctx, false) != self.hover {
            push_event(
                input,
                &mut self.events,
                self.hover.take(),
                Event::PointerGone,
            );
        }
        if !input.focused {
            self.capture = None;
            self.buttons = 0;
            self.primary = None;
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
                    self.pointer_target(ctx, false)
                }
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } => {
                    self.position = Some(*pos);
                    let target = self.pointer_target(ctx, *pressed);
                    let mask = 1 << (*button as u8);
                    if *pressed {
                        self.buttons |= mask;
                    } else {
                        self.buttons &= !mask;
                    }
                    if *button == PointerButton::Primary {
                        if *pressed {
                            self.primary = target.map(|owner| PrimaryPress {
                                owner,
                                origin: *pos,
                                ..Default::default()
                            });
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
                | Event::Rotate(_) => self.pointer_target(ctx, false),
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
        let events = std::mem::take(&mut input.events);
        self.input = input.clone();
        input.events = events;
    }

    fn viewport_for_layer(&self, layer: LayerId) -> Option<ViewportId> {
        self.windows
            .iter()
            .find_map(|(&id, window)| (window.layer(id) == layer).then_some(id))
    }

    // The frame takes focus, but only its content receives child input. Once
    // pressed, keep sending events to the same target until all buttons are up.
    fn pointer_target(&mut self, ctx: &Context, pressed: bool) -> Option<ViewportId> {
        if self.buttons != 0 {
            return self.capture;
        }
        let point = self.position?;
        let hit = ctx
            .layer_id_at(point)
            .and_then(|layer| self.viewport_for_layer(layer))
            .filter(|id| !self.windows[id].passes_pointer());
        let target = hit.filter(|id| {
            self.windows[id]
                .info
                .inner_rect
                .is_some_and(|rect| rect.contains(point))
        });
        if pressed {
            self.focus = hit;
            self.capture = target;
            if let Some(id) = hit {
                ctx.move_to_top(self.windows[&id].layer(id));
            }
        }
        target
    }

    pub(super) fn show(&mut self, ctx: &Context, sandbox: &BrowserSession) {
        // Run callbacks outside the plugin lock. Keep declarations across passes,
        // but consume each window command only once.
        let Some(mut pending) = ctx.with_plugin::<Output, _>(|p| std::mem::take(&mut p.pending))
        else {
            return;
        };
        let root = ctx.viewport_rect();
        // Child windows share the root's texture atlas and hardware limits.
        self.input.max_texture_side = Some(ctx.input(|input| input.max_texture_side));
        self.windows.retain(|id, _| pending.contains_key(id));
        self.focus = self.focus.filter(|id| self.windows.contains_key(id));
        self.capture = self.capture.filter(|id| self.windows.contains_key(id));
        for (&id, output) in &mut pending {
            let callback = ctx.viewport_for(id, |viewport| {
                (viewport.used || output.parent != ViewportId::ROOT)
                    .then(|| viewport.viewport_ui_cb.clone())
                    .flatten()
            });
            let Some(callback) = callback else {
                self.windows.remove(&id);
                continue;
            };
            let mut focus = false;
            let window = self.windows.entry(id).or_insert_with(|| {
                focus = output.builder.active.unwrap_or(true);
                Window::new(output, root)
            });
            let mut press = self.primary.as_mut().filter(|press| press.owner == id);
            let bounds = window.info.inner_rect;
            let mut begin_gesture = |resize| {
                if let Some(press) = press.as_deref_mut()
                    && press.rendered
                    && let Some(rect) = bounds
                {
                    press.gesture = Some(PointerGesture { rect, resize });
                }
            };
            let mut paste = false;
            for command in window
                .builder_changes(&output.builder)
                .into_iter()
                .chain(output.commands.drain(..))
            {
                match command {
                    ViewportCommand::StartDrag => begin_gesture(None),
                    ViewportCommand::BeginResize(direction) => begin_gesture(Some(direction)),
                    ViewportCommand::RequestPaste => paste = true,
                    ViewportCommand::Focus => focus = true,
                    other => window.apply(other),
                }
            }
            let visible = window.builder.visible.unwrap_or(true);
            if !visible || window.passes_pointer() {
                self.capture.take_if(|target| *target == id);
                if self.hover.take_if(|target| *target == id).is_some() {
                    self.events.entry(id).or_default().push(Event::PointerGone);
                }
            }
            if !visible {
                window.info.inner_rect = None;
                window.info.outer_rect = None;
                self.focus.take_if(|target| *target == id);
                continue;
            }
            if focus {
                self.focus = Some(id);
                ctx.move_to_top(window.layer(id));
            }
            let focused = self.input.focused && self.focus == Some(id);
            let hovered = self.hover == Some(id);
            if let Some(press) = press {
                press.rendered = focused && self.capture == Some(id);
                press.gesture.take_if(|gesture| {
                    !press.rendered
                        || (gesture.resize.is_some() && window.builder.resizable == Some(false))
                });
                if let Some(gesture) = &press.gesture
                    && let Some(pointer) = press.released_at.or(self.position)
                {
                    window.apply_gesture(
                        gesture,
                        pointer - press.origin,
                        root,
                        ctx.pixels_per_point().recip(),
                    );
                }
            }
            let mut input = RawInput {
                viewport_id: id,
                focused,
                events: self.events.remove(&id).unwrap_or_default(),
                ..self.input.clone()
            };
            if paste {
                input.events.extend(super::host::request_paste(sandbox, id));
            }
            if !hovered {
                input.dropped_files.clear();
                input.hovered_files.clear();
            }
            if window.show(ctx, root, input, hovered, &*callback) {
                self.focus = (output.parent != ViewportId::ROOT).then_some(output.parent);
                ctx.request_repaint();
            }
        }
        ctx.with_plugin::<Output, _>(|plugin| plugin.pending = pending);
        self.focus = self.focus.filter(|id| self.windows.contains_key(id));
        self.primary
            .take_if(|press| press.released_at.is_some() || self.capture != Some(press.owner));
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
    fn new(output: &ViewportOutput, root: Rect) -> Self {
        let builder = &output.builder;
        // egui reserves themed chrome even with a borderless frame.
        let size = builder
            .inner_size
            .filter(|_| builder.decorations == Some(false))
            .map(|size| size.min(root.size()));
        Self {
            info: ViewportInfo {
                parent: Some(output.parent),
                ..Default::default()
            },
            declared: builder.clone(),
            builder: builder.clone(),
            size,
            ..Default::default()
        }
    }

    // Keep declarative updates separate from one-shot commands. Most frames
    // can reuse the declaration without cloning it or its title.
    fn builder_changes(&mut self, builder: &ViewportBuilder) -> Vec<ViewportCommand> {
        if &self.declared == builder {
            return Vec::new();
        }
        self.declared.patch(builder.clone()).0
    }

    /// Run the child in local coordinates and composite its output on the desktop.
    /// Returns true when Tab leaves this window for its parent.
    fn show(
        &mut self,
        ctx: &Context,
        root: Rect,
        mut input: RawInput,
        hovered: bool,
        callback: &egui::DeferredViewportUiCallback,
    ) -> bool {
        let id = input.viewport_id;
        let layer = self.layer(id);
        let focused = input.focused;
        let passthrough = self.passes_pointer();
        let mut leave_tab_order = false;
        let borderless = self.builder.decorations == Some(false);
        let transparent = self.builder.transparent == Some(true);
        let title = self.builder.title.clone();
        let mut rendered = None;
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
            let output = ctx.run_ui(input, |ui| {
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
            let pointer = hovered
                .then(|| PointerSnapshot::read(ctx, id, origin))
                .flatten();
            ctx.graphics_mut(|graphics| {
                let list = graphics.entry(layer);
                let transform = TSTransform::from_translation(origin);
                for mut shape in output.shapes {
                    shape.transform(transform);
                    let clip = shape.clip_rect.intersect(bounds);
                    let transform = shape.transform_after_tessellation;
                    let start = list.add(transform.inverse() * clip, shape.shape);
                    list.transform_after_rounding_range(start, list.next_idx(), transform);
                }
            });
            let anchor = pointer.as_ref().map(|p| Pos2::from(p.position));
            let tooltip = ctx.with_plugin::<Output, _>(|plugin| {
                plugin.drawing_child = false;
                if hovered {
                    plugin.pointer = pointer;
                }
                plugin.tooltip.take()
            });
            if let Some((widget, text)) = tooltip.flatten()
                && let Some(anchor) = anchor
            {
                egui::Tooltip::always_open(ctx.clone(), layer, id.0.with(widget), anchor)
                    .show(|ui| crate::desktop::tooltip_text(ui, text));
            }
            rendered = Some((origin, output.textures_delta, output.platform_output));
        };
        let mut open = true;
        if let Some(shell) = self.show_shell(ctx, id, root, &mut open, paint) {
            self.info.outer_rect = Some(shell.rect);
            if let Some((origin, textures, platform)) = rendered {
                ctx.with_plugin::<Output, _>(|plugin| {
                    plugin.children.push(ChildOutput {
                        shell: shell.id.accesskit_id(),
                        bounds: shell.rect,
                        origin,
                        focused,
                        hovered,
                        textures,
                        platform,
                    });
                });
            }
            if !open {
                self.info.events.push(ViewportEvent::Close);
                ctx.request_repaint();
            }
        }
        leave_tab_order
    }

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
    ) -> Option<egui::Response> {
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
                .response,
            );
        }

        let mut shell = egui::Window::from_viewport(id, self.builder.clone())
            .id(layer.id)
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
            .map(|shown| shown.response)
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

    fn apply_gesture(&mut self, gesture: &PointerGesture, delta: Vec2, desktop: Rect, pixel: f32) {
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
        let requested = gesture.rect_at(delta, min, max);
        if requested.min != inner.min {
            self.placement = Some(outer.min + (requested.min - inner.min));
        }
        if gesture.resize.is_some() && requested.size() != inner.size() {
            self.size = Some(requested.size());
        }
    }

    fn apply(&mut self, command: ViewportCommand) {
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
            _ => {}
        }
    }
}

impl egui::plugin::Plugin for Output {
    fn debug_name(&self) -> &'static str {
        "sandbox-viewports"
    }

    fn on_begin_pass(&mut self, _: &mut egui::Ui) {
        // A discarded layout pass must not leave a hint for the final pass.
        self.tooltip = None;
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        if self.drawing_child {
            return;
        }
        if let Some(root) = output.viewport_output.get_mut(&ViewportId::ROOT) {
            root.commands.retain(|command| {
                match command {
                    ViewportCommand::Focus => self.focus_request = Some(FocusRequest::Root),
                    ViewportCommand::RequestPaste => self.root_paste = true,
                    ViewportCommand::Title(title) => self.root_title = Some(title.clone()),
                    _ => return true,
                }
                ctx.request_repaint();
                false
            });
        }
        let pending: BTreeMap<_, _> = output
            .viewport_output
            .extract_if(.., |&id, _| id != ViewportId::ROOT)
            .filter(|(_, viewport)| viewport.class == ViewportClass::Deferred)
            .collect();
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
            textures.append(child.textures);
            let mut child_platform = child.platform;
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
                merge_tree(
                    tree,
                    update,
                    child.shell,
                    child.origin,
                    child.bounds,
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

pub(crate) fn tooltip(response: &egui::Response, text: egui::WidgetText) {
    if !drawing_child(&response.ctx) {
        crate::desktop::inline_tooltip(response, text);
    } else if response.enabled() && egui::Tooltip::should_show_tooltip(response, false) {
        response.ctx.with_plugin::<Output, _>(|p| {
            p.tooltip.get_or_insert((response.id, text));
        });
    }
}

pub(super) fn take_root_title(ctx: &Context) -> Option<String> {
    ctx.with_plugin::<Output, _>(|plugin| plugin.root_title.take())
        .flatten()
}

pub(crate) fn pointer(ctx: &Context) -> Option<PointerSnapshot> {
    ctx.with_plugin::<Output, _>(|plugin| plugin.pointer.take())
        .flatten()
}

pub(super) fn focus_from_desktop(ctx: &Context, layer: LayerId) {
    ctx.with_plugin::<Output, _>(|plugin| {
        plugin.focus_request = Some(FocusRequest::Window(layer));
    });
    ctx.move_to_top(layer);
    ctx.request_repaint();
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

fn merge_tree(
    root: &mut accesskit::TreeUpdate,
    child: accesskit::TreeUpdate,
    shell: accesskit::NodeId,
    origin: Vec2,
    bounds: Rect,
    focused: bool,
) {
    let Some(child_root) = child.tree.map(|tree| tree.root) else {
        return;
    };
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
    // The final shell response includes the result of laying out the contents.
    root.nodes[parent].1.set_bounds(accesskit::Rect::new(
        f64::from(bounds.min.x),
        f64::from(bounds.min.y),
        f64::from(bounds.max.x),
        f64::from(bounds.max.y),
    ));
    if focused {
        root.focus = if child.focus == child_root {
            shell
        } else {
            child.focus
        };
    }
}
