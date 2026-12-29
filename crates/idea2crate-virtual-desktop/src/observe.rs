use super::*;
use egui::{
    Event, Key, Rect,
    accesskit::{Node, Role, Toggled, TreeUpdate},
};
use serde::Serialize;
use std::collections::HashMap;

/// All rectangles use egui points, [left, top, right, bottom]. No image bytes.
#[derive(Clone, Default, Serialize)]
#[non_exhaustive]
pub struct Snapshot {
    pub schema_version: u32,
    pub generation: u32,
    pub frame: u64,
    pub bounds: [f32; 4],
    pub pixels_per_point: f32,
    pub zoom_factor: f32,
    pub focused_window: Option<String>,
    pub windows: Vec<WindowSnapshot>,
    pub controls: Vec<Control>,
    pub clipboard_image_size: Option<[usize; 2]>,
    pub clipboard_has_text: bool,
    pub ready: bool,
    pub reset_supported: bool,
    pub focused_control: Option<String>,
    pub pointer: Option<PointerSnapshot>,
}

/// The current pointer in egui points and the widget IDs egui reports as hovered.
#[derive(Clone, Serialize)]
#[non_exhaustive]
pub struct PointerSnapshot {
    pub position: [f32; 2],
    pub hovered: Vec<String>,
}

#[derive(Clone, Serialize)]
#[non_exhaustive]
pub struct WindowSnapshot {
    #[serde(serialize_with = "serialize_id")]
    pub id: u64,
    pub title: String,
    pub bounds: [f32; 4],
    #[serde(skip)]
    pub(crate) layer: Option<egui::LayerId>,
}

impl WindowSnapshot {
    // AccessKit names the widget. egui's completed root pass tells us which
    // desktop layer owns it, even for a dialog with a custom widget ID.
    fn link_layers(ctx: &Context, windows: &mut [Self]) {
        if windows.is_empty() {
            return;
        }
        windows.sort_unstable_by_key(|window| window.id);
        ctx.viewport_for(egui::ViewportId::ROOT, |root| {
            for (&layer, widgets) in root.prev_pass.widgets.layers() {
                if layer.order == egui::Order::Background {
                    continue;
                }
                if let Some(index) = widgets.iter().find_map(|widget| {
                    windows
                        .binary_search_by_key(&widget.id.accesskit_id().0, |w| w.id)
                        .ok()
                }) {
                    windows[index].layer = Some(layer);
                }
            }
        });
    }
}

#[derive(Clone, Serialize)]
#[non_exhaustive]
pub struct Control {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub role: ControlRole,
    pub label: String,
    pub value: Option<String>,
    pub bounds: [f64; 4],
    pub disabled: bool,
    pub parent: Option<String>,
    pub window: Option<String>,
    pub focused: bool,
    pub checked: Option<bool>,
    pub mixed: bool,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub numeric_value: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

// These names belong to our protocol, rather than AccessKit's Debug implementation.
macro_rules! roles {
    ($($role:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
        #[non_exhaustive]
        pub enum ControlRole { $($role,)* Other }
        impl From<egui::accesskit::Role> for ControlRole {
            fn from(role: egui::accesskit::Role) -> Self {
                match role {
                    $(egui::accesskit::Role::$role => Self::$role,)*
                    _ => Self::Other,
                }
            }
        }
    };
}
roles!(
    Button,
    DefaultButton,
    Label,
    Image,
    Link,
    TextInput,
    MultilineTextInput,
    SearchInput,
    PasswordInput,
    NumberInput,
    CheckBox,
    RadioButton,
    Switch,
    Slider,
    SpinButton,
    ComboBox,
    ListBox,
    ListBoxOption,
    List,
    ListItem,
    Menu,
    MenuItem,
    Tab,
    TabList,
    TabPanel,
    Window,
    Dialog,
    Group,
    ScrollView,
    Splitter,
    Table,
    Row,
    Cell,
    ProgressIndicator,
    Canvas,
    DisclosureTriangle
);

pub(crate) fn rect_array(rect: Rect) -> [f32; 4] {
    [rect.min.x, rect.min.y, rect.max.x, rect.max.y]
}
fn serialize_id<S: serde::Serializer>(id: &u64, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&id.to_string())
}

fn accessible_name(id: u64, nodes: &HashMap<u64, &Node>, visited: &mut Vec<u64>) -> String {
    if visited.contains(&id) {
        return String::new();
    }
    visited.push(id);
    let Some(node) = nodes.get(&id) else {
        return String::new();
    };
    if let Some(label) = node.label() {
        return label.to_owned();
    }
    if node.role() == Role::Label {
        return node.value().unwrap_or_default().to_owned();
    }
    node.labelled_by()
        .iter()
        .map(|id| accessible_name(id.0, nodes, visited))
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Snapshot {
    fn update_accesskit(&mut self, ctx: &Context, tree: &TreeUpdate) {
        let parents = tree
            .nodes
            .iter()
            .flat_map(|(id, node)| node.children().iter().map(move |child| (child.0, id.0)))
            .collect::<HashMap<_, _>>();
        let nodes = tree
            .nodes
            .iter()
            .map(|(id, node)| (id.0, node))
            .collect::<HashMap<_, _>>();
        let is_window = |node: &Node| matches!(node.role(), Role::Window | Role::Dialog);
        let window_of = |mut id: u64| {
            for _ in 0..=nodes.len() {
                let node = nodes.get(&id)?;
                if is_window(node) && node.bounds().is_some() {
                    return Some(id.to_string());
                }
                id = *parents.get(&id)?;
            }
            None
        };

        self.controls.clear();
        self.windows.clear();
        let mut visited = Vec::new();
        for (id, node) in &tree.nodes {
            let Some(bounds) = node.bounds() else {
                continue;
            };
            if node.is_hidden() || node.role() == Role::TextRun {
                continue;
            }
            let bounds = [bounds.x0, bounds.y0, bounds.x1, bounds.y1];
            if is_window(node) {
                self.windows.push(WindowSnapshot {
                    id: id.0,
                    layer: None,
                    title: node.label().unwrap_or_default().to_owned(),
                    bounds: bounds.map(|value| value as f32),
                });
            }
            visited.clear();
            let toggled = node.toggled();
            self.controls.push(Control {
                id: id.0.to_string(),
                key: node.author_id().map(str::to_owned),
                role: node.role().into(),
                label: accessible_name(id.0, &nodes, &mut visited),
                value: node.value().map(str::to_owned),
                bounds,
                disabled: node.is_disabled(),
                parent: parents.get(&id.0).map(u64::to_string),
                window: window_of(id.0),
                focused: tree.focus == *id,
                checked: match toggled {
                    Some(Toggled::True) => Some(true),
                    Some(Toggled::False) => Some(false),
                    _ => None,
                },
                mixed: toggled == Some(Toggled::Mixed),
                selected: node.is_selected(),
                expanded: node.is_expanded(),
                numeric_value: node.numeric_value(),
                min: node.min_numeric_value(),
                max: node.max_numeric_value(),
            });
        }
        self.controls.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        self.focused_control = Some(tree.focus.0.to_string());
        self.focused_window = if ctx.input(|input| input.focused) {
            window_of(tree.focus.0)
        } else {
            None
        };
        WindowSnapshot::link_layers(ctx, &mut self.windows);
    }
}

// A minimized app can miss pointer-up. Clear the gesture without a synthetic click.
pub(crate) fn cancel_gesture(ctx: &Context) {
    if ctx.input(|input| input.pointer.any_down()) {
        ctx.input_mut(|input| input.pointer = Default::default());
        ctx.stop_dragging();
        egui::DragAndDrop::clear_payload(ctx);
    }
}

pub(super) struct Observer(pub BrowserSession);
impl egui::plugin::Plugin for Observer {
    fn debug_name(&self) -> &'static str {
        "idea2crate-virtual-desktop"
    }
    fn input_hook(&mut self, ctx: &Context, input: &mut egui::RawInput) {
        // The web bridge suppresses the browser's clipboard default action. Keep
        // real key events for application shortcuts and add standard egui events.
        if !input.focused {
            if input.viewport_id == egui::ViewportId::ROOT {
                self.0.0.lock().clipboard_events.clear();
                cancel_gesture(ctx);
            }
            return;
        }
        input
            .events
            .extend(std::mem::take(&mut self.0.0.lock().clipboard_events));
        let mut clipboard = Vec::new();
        for event in &input.events {
            if let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
                && (modifiers.command || modifiers.ctrl)
                && !modifiers.alt
                && !modifiers.shift
            {
                match key {
                    Key::C if !input.events.contains(&Event::Copy) => clipboard.push(Event::Copy),
                    Key::X if !input.events.contains(&Event::Cut) => clipboard.push(Event::Cut),
                    Key::V
                        if !input.events.iter().any(|event| {
                            matches!(event, Event::Paste(_) | Event::PasteImage(_))
                        }) =>
                    {
                        clipboard.extend(self.0.paste_event());
                    }
                    _ => {}
                }
            }
        }
        input.events.extend(clipboard);
    }
    fn output_hook(&mut self, ctx: &Context, output: &mut egui::FullOutput) {
        let mut clipboard = None;
        output.platform_output.commands.retain_mut(|command| {
            match command {
                egui::OutputCommand::CopyText(text) => {
                    clipboard = Some(Clipboard::Text(std::mem::take(text)));
                }
                egui::OutputCommand::CopyImage(image) => {
                    clipboard = Some(Clipboard::Image(Arc::new(std::mem::take(image))));
                }
                _ => return true,
            }
            false
        });
        if let Some(clipboard) = clipboard {
            self.0.set_clipboard(Some(clipboard));
        }
        if platform::drawing_child(ctx) {
            return;
        }
        let mut state = self.0.0.lock();
        if let Some(tree) = &output.platform_output.accesskit_update {
            state.snapshot.update_accesskit(ctx, tree);
        }
        state.snapshot.bounds = rect_array(ctx.viewport_rect());
        state.snapshot.frame = ctx.cumulative_frame_nr();
        state.snapshot.schema_version = PROTOCOL_VERSION;
        state.snapshot.pixels_per_point = ctx.pixels_per_point();
        state.snapshot.zoom_factor = ctx.zoom_factor();
        state.snapshot.pointer = platform::pointer(ctx)
            .or_else(|| PointerSnapshot::read(ctx, ctx.viewport_id(), egui::Vec2::ZERO));
        state.snapshot.clipboard_image_size = match &state.surface.clipboard {
            Some(Clipboard::Image(image)) => Some(image.resolution()),
            _ => None,
        };
        state.snapshot.clipboard_has_text =
            matches!(state.surface.clipboard, Some(Clipboard::Text(_)));
        state.snapshot.ready = true;
    }
}

impl PointerSnapshot {
    pub(crate) fn read(ctx: &Context, id: egui::ViewportId, origin: egui::Vec2) -> Option<Self> {
        ctx.viewport_for(id, |viewport| {
            let position = viewport.input.pointer.hover_pos()? + origin;
            let mut hovered = viewport
                .interact_widgets
                .hovered
                .iter()
                .map(|id| id.value().to_string())
                .collect::<Vec<_>>();
            hovered.sort_unstable();
            Some(Self {
                position: position.into(),
                hovered,
            })
        })
    }
}
