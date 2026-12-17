//! Shared controls, labels and accessibility identifiers for the bundled applications.
mod list;
pub use list::ListColumns;

use std::sync::OnceLock;

/// Set both palettes once. The host still owns the current light/dark preference.
pub fn setup(ctx: &egui::Context, size: [f32; 2]) {
    use egui::{Color32, FontId, Stroke, TextStyle, vec2};
    ctx.all_styles_mut(|style| {
        style.spacing.default_area_size = size.into();
        style.spacing.window_margin = egui::Margin::same(5);
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(14.0));
        let v = &mut style.visuals;
        let dark = v.dark_mode;
        let color = |light: [u8; 3], night| {
            let [r, g, b] = if dark { night } else { light };
            Color32::from_rgb(r, g, b)
        };
        let ink = color([30, 41, 59], [235, 239, 248]);
        let line = color([219, 226, 235], [62, 73, 90]);
        v.weak_text_color = Some(color([89, 103, 125], [164, 180, 202]));
        v.hyperlink_color = color([30, 93, 193], [130, 183, 255]);
        v.selection.bg_fill = color([215, 232, 255], [40, 73, 117]);
        v.selection.stroke = Stroke::new(1.5, v.hyperlink_color);
        v.panel_fill = color([246, 248, 252], [29, 38, 53]);
        v.window_fill = color([255, 255, 255], [24, 31, 44]);
        v.extreme_bg_color = v.window_fill;
        v.faint_bg_color = color([239, 243, 249], [37, 48, 66]);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, line);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, line);
        v.widgets.inactive.weak_bg_fill = v.window_fill;
        v.widgets.hovered.weak_bg_fill = v.faint_bg_color;
        v.widgets.active.weak_bg_fill = v.selection.bg_fill;
        v.widgets.open.weak_bg_fill = v.panel_fill;
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.fg_stroke.color = ink;
            w.corner_radius = 6.into();
            w.expansion = 0.0;
        }
    });
}

pub fn toolbar(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(ui.visuals().window_fill)
        .inner_margin(egui::Margin::symmetric(10, 7))
}

fn chinese() -> bool {
    static CHINESE: OnceLock<bool> = OnceLock::new();
    *CHINESE.get_or_init(|| {
        sys_locale::get_locales()
            .find_map(|locale| {
                let language = locale.split(['-', '_']).next()?;
                match language.to_ascii_lowercase().as_str() {
                    "zh" => Some(true),
                    "en" => Some(false),
                    _ => None,
                }
            })
            .unwrap_or_default()
    })
}

macro_rules! catalogue {
    ($($key:ident: $en:literal, $zh:literal;)*) => {
        #[derive(Clone, Copy)]
        pub enum Text { $($key,)* }

        impl Text {
            pub fn get(self) -> &'static str {
                match self {
                    $(Self::$key => if chinese() { $zh } else { $en },)*
                }
            }

            pub fn key(self) -> &'static str {
                match self { $(Self::$key => stringify!($key),)* }
            }
        }
    }
}

catalogue! {
    About: "About", "关于";
    Allow: "Allow", "允许";
    Appearance: "Appearance", "外观";
    Application: "Application", "应用";
    ApplicationCount: "{} applications", "{} 个应用";
    Ask: "Ask", "询问";
    Cancel: "Cancel", "取消";
    Characters: "{} characters", "{} 个字符";
    CaptureFor: "Screen capture for {}", "“{}”的截图权限";
    CaptureHelp: "Allow individual apps to capture this virtual desktop.", "按应用设置虚拟桌面的截图权限。";
    ChooseImage: "Choose image…", "选择图片…";
    CloseDocument: "Close document", "关闭文档";
    ClipboardHelp: "When disconnected, apps share only this desktop's clipboard.", "断开后，应用仅共享此桌面内的剪贴板。";
    CouldNotOpenFolder: "Could not open folder: {}", "无法打开文件夹：{}";
    Create: "Create", "创建";
    CurrentSession: "Current session", "当前会话";
    CustomImage: "Custom image is active.", "已启用自定义图片。";
    Dark: "Dark", "深色";
    Delete: "Delete", "删除";
    DeleteFile: "Delete {}?", "删除“{}”？";
    DeleteMore: "Delete…", "删除…";
    Deny: "Don't Allow", "不允许";
    DesktopApi: "Desktop API", "桌面 API";
    DesktopName: "Virtual Desktop", "虚拟桌面";
    Discard: "Discard", "放弃";
    DiscardChanges: "Discard unsaved changes?", "放弃未保存的更改？";
    Dusk: "Dusk", "暮色";
    EndApplication: "End application…", "结束应用…";
    EndNamed: "End {}?", "结束“{}”？";
    EndTask: "End task", "结束任务";
    EmptyFolder: "This folder is empty.", "此文件夹为空。";
    File: "File", "文件";
    FileName: "File name", "文件名";
    FileOperationFailed: "File operation failed: {}", "文件操作失败：{}";
    Find: "Find", "查找";
    FindNext: "Next match", "下一个匹配项";
    FindPrevious: "Previous match", "上一个匹配项";
    Folder: "Folder", "文件夹";
    FolderName: "Folder name", "文件夹名称";
    Go: "Go", "前往";
    Install: "Install…", "安装…";
    Installed: "Installed", "已安装";
    InstalledApplications: "Installed applications", "已安装的应用";
    ItemCount: "{} items", "{} 项";
    Kind: "Kind", "类型";
    Light: "Light", "浅色";
    LoadingFiles: "Loading files…", "正在加载文件…";
    MissingFileResult: "File operation ended without a result", "文件操作已结束，但未返回结果";
    Matches: "{} matches", "{} 个匹配项";
    Minimized: "Minimized", "已最小化";
    Moss: "Moss", "苔绿";
    Name: "Name", "名称";
    New: "New", "新建";
    NewFolder: "New folder", "新建文件夹";
    NewFolderMore: "New folder…", "新建文件夹…";
    NewNoteWindow: "Create a note in a new window", "在新窗口中新建笔记";
    NoResults: "No matches", "无匹配项";
    Note: "Note", "笔记";
    NoteText: "Note text", "笔记正文";
    Notes: "Notes", "记事本";
    Open: "Open", "打开";
    OpenFile: "Open file", "打开文件";
    OpenMore: "Open…", "打开…";
    Opened: "Opened", "已打开";
    OneApplication: "1 application", "1 个应用";
    OneCharacter: "1 character", "1 个字符";
    OneMatch: "1 match", "1 个匹配项";
    OneItem: "1 item", "1 项";
    Preinstalled: "Preinstalled", "预装";
    Refresh: "Refresh", "刷新";
    Reopen: "Reopen saved", "重新打开已保存内容";
    Running: "Running", "运行中";
    RunningApplications: "Running applications", "运行中的应用";
    Save: "Save", "保存";
    SaveAs: "Save as…", "另存为…";
    SaveFile: "Save file", "保存文件";
    Saved: "Saved", "已保存";
    ScreenCapture: "Screen capture", "屏幕截图";
    Search: "Search", "搜索";
    Security: "Security", "安全";
    Size: "Size", "大小";
    Source: "Source", "来源";
    Status: "Status", "状态";
    SwitchTo: "Switch to", "切换到";
    System: "System", "跟随系统";
    SystemClipboard: "System clipboard", "系统剪贴板";
    Theme: "Theme", "主题";
    Tide: "Tide", "潮汐";
    Uninstall: "Uninstall", "卸载";
    Unsaved: "Unsaved changes", "有未保存的更改";
    UnsavedLost: "Unsaved changes may be lost.", "未保存的更改可能丢失。";
    Untitled: "Untitled", "未命名";
    Up: "Up", "上一级";
    ValidFolderName: "Enter one folder name.", "请输入单个文件夹名称。";
    Version: "Version", "版本";
    Wallpaper: "Wallpaper", "壁纸";
    Windows: "Windows", "窗口";
    Working: "Working…", "正在处理…";
    Workspace: "Workspace", "工作区";
}

impl Text {
    pub fn with(self, value: impl std::fmt::Display) -> String {
        self.get().replacen("{}", &value.to_string(), 1)
    }

    pub fn tag(self, response: egui::Response) -> egui::Response {
        tag(self.key(), response)
    }

    pub fn button(self, ui: &mut egui::Ui) -> egui::Response {
        self.tag(ui.button(self.get()))
    }

    pub fn enabled_button(self, ui: &mut egui::Ui, enabled: bool) -> egui::Response {
        self.tag(ui.add_enabled(enabled, egui::Button::new(self.get())))
    }
}

pub fn tag(key: &str, response: egui::Response) -> egui::Response {
    response
        .ctx
        .accesskit_node_builder(response.id, |node| node.set_author_id(key));
    response
}

/// Returns a decision only when the modal has been dismissed.
pub fn confirm(
    ctx: &egui::Context,
    action: Text,
    contents: impl FnOnce(&mut egui::Ui),
) -> Option<bool> {
    let dialog = egui::Modal::new(egui::Id::unique(action.key())).show(ctx, |ui| {
        contents(ui);
        ui.horizontal(|ui| {
            if Text::Cancel.button(ui).clicked() {
                ui.close();
            }
            action.button(ui).clicked()
        })
        .inner
    });
    if dialog.inner {
        Some(true)
    } else {
        dialog.should_close().then_some(false)
    }
}

pub fn count(n: usize, one: Text, many: Text) -> String {
    if n == 1 {
        one.get().to_owned()
    } else {
        many.with(n)
    }
}
