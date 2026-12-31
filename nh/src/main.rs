#![feature(unsize, coerce_unsized, associated_type_defaults)]
// hide console window on Windows in release
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::any::Any;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, RwLock};

use common::canvas::UiCanvas;
use common::controller::{
    Arrangement, GlobalDrawingContext, HierarchyNode, ProjectCommand, SimpleProjectCommand,
};
use common::project_serde::{NhDeserializeError, NhDeserializer, NhSerializeError};
use common::uuid::{ControllerUuid, ModelUuid, ViewUuid};
use eframe::egui::{self, CentralPanel, Frame, Slider, ViewportBuilder, WidgetText, vec2};

use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::{
    AllowedSplits, DockArea, DockState, NodeIndex, NodePath, Style, SurfaceIndex, TabViewer,
};
use egui_ltreeview::{NodeBuilder, TreeView, TreeViewState};
use rfd::FileHandle;

mod common;
mod domains;

use crate::common::canvas::{HeaderMode, Highlight, MeasuringCanvas, SvgCanvas};
use crate::common::controller::{
    CollapseMode, ColorBundle, ColorHierarchyNode, DeleteKind, DiagramCommand, DiagramController,
    LabelProvider, ModifierKeys, ModifierSettings, TOOL_PALETTE_MAX_HEIGHT,
    TOOL_PALETTE_MIN_HEIGHT, UnintendedDeleteBehavior,
};
use crate::common::diagram_settings::{DiagramSettings, ShowSettingsResult};
use crate::common::entity::EntityUuid;
use crate::common::eref::ERef;
use crate::common::project_serde::{
    FsRawReader, FsRawWriter, FsReadAbstraction, FsWriteAbstraction, ZipFsReader, ZipFsWriter,
};
use crate::common::search::{ModelSearchResults, ResourceSearchResults};
use crate::common::ui_ext::UiExt;
use crate::common::uuid::{FolderUuid, ResourceUuid};

/// Adds a widget with a label next to it, can be given an extra parameter in order to show a hover text
macro_rules! labeled_widget {
    ($ui:expr, $x:expr, $l:expr) => {
        $ui.horizontal(|ui| {
            ui.add($x);
            ui.label($l);
        });
    };
    ($ui:expr, $x:expr, $l:expr, $d:expr) => {
        $ui.horizontal(|ui| {
            ui.add($x).on_hover_text($d);
            ui.label($l).on_hover_text($d);
        });
    };
}

// Creates a slider which has a unit attached to it
// When given an extra parameter it will be used as a multiplier (e.g 100.0 when working with percentages)
macro_rules! unit_slider {
    ($val:expr, $range:expr) => {
        egui::Slider::new($val, $range)
    };
    ($val:expr, $range:expr, $unit:expr) => {
        egui::Slider::new($val, $range).custom_formatter(|value, decimal_range| {
            egui::emath::format_with_decimals_in_range(value, decimal_range) + $unit
        })
    };
    ($val:expr, $range:expr, $unit:expr, $mul:expr) => {
        egui::Slider::new($val, $range)
            .custom_formatter(|value, decimal_range| {
                egui::emath::format_with_decimals_in_range(value * $mul, decimal_range) + $unit
            })
            .custom_parser(|string| string.parse::<f64>().ok().map(|valid| valid / $mul))
    };
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    unsafe {
        std::env::set_var("RUST_BACKTRACE", "1");
    }

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png"))
        .expect("Invalid icon data");

    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size(vec2(1024.0, 1024.0))
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };

    eframe::run_native(
        "Nihonium",
        options,
        Box::new(|cc| Ok(Box::new(NhApp::load_or_new(cc)))),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;

    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window()
            .expect("No window")
            .document()
            .expect("No document");

        let canvas = document
            .get_element_by_id("the_canvas_id")
            .expect("Failed to find the_canvas_id")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("the_canvas_id was not a HtmlCanvasElement");

        let start_result = eframe::WebRunner::new()
            .start(
                canvas,
                Default::default(),
                Box::new(|cc| Ok(Box::new(NhApp::load_or_new(cc)))),
            )
            .await;

        // Remove the loading text and spinner:
        if let Some(loading_text) = document.get_element_by_id("loading_text") {
            match start_result {
                Ok(_) => {
                    loading_text.remove();
                }
                Err(e) => {
                    loading_text.set_inner_html(
                        "<p> The app has crashed. See the developer console for details. </p>",
                    );
                    panic!("Failed to start eframe: {e:?}");
                }
            }
        }
    });
}

#[derive(Debug, Hash, Eq, PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub enum ResourceTabMode {
    Preview,
    EditAndPreview,
    Edit,
}

#[derive(Debug, Hash, Eq, PartialEq, Clone, serde::Serialize, serde::Deserialize)]
pub enum NhTab {
    NewDiagram,
    Settings,

    ProjectHierarchy,
    ModelHierarchy,

    Search,
    Toolbar,
    ClipboardHistory,
    Properties,
    ProjectSettings,
    Outline,

    Diagram {
        uuid: ViewUuid,
    },
    Resource {
        uuid: ResourceUuid,
        mode: ResourceTabMode,
    },
    CustomTab {
        uuid: uuid::Uuid,
    },
}

impl NhTab {
    pub fn name<'a>(&self, gdc: &'a GlobalDrawingContext) -> Cow<'a, str> {
        match self {
            NhTab::NewDiagram => gdc.translate_0("nh-tab-newdiagram"),
            NhTab::Settings => gdc.translate_0("nh-tab-settings"),

            NhTab::ProjectHierarchy => gdc.translate_0("nh-tab-projecthierarchy"),
            NhTab::ModelHierarchy => gdc.translate_0("nh-tab-modelhierarchy"),

            NhTab::Search => gdc.translate_0("nh-tab-search"),
            NhTab::Toolbar => gdc.translate_0("nh-tab-toolbar"),
            NhTab::ClipboardHistory => gdc.translate_0("nh-tab-clipboardhistory"),
            NhTab::Properties => gdc.translate_0("nh-tab-properties"),
            NhTab::ProjectSettings => gdc.translate_0("nh-tab-projectsettings"),
            NhTab::Outline => gdc.translate_0("nh-tab-outline"),

            NhTab::Diagram { .. } => gdc.translate_0("nh-tab-diagram"),
            NhTab::Resource { .. } => gdc.translate_0("nh-tab-document"),
            NhTab::CustomTab { .. } => gdc.translate_0("nh-tab-customtab"),
        }
    }

    pub fn is_persistable(&self) -> bool {
        !matches!(
            self,
            Self::Diagram { .. } | Self::Resource { .. } | Self::CustomTab { .. }
        )
    }
}

pub trait CustomTab {
    fn title(&self) -> String;
    fn show(
        &mut self,
        gdc: &GlobalDrawingContext,
        ui: &mut egui::Ui,
        commands: &mut Vec<ProjectCommand>,
    );
    //fn on_close(&mut self, context: &mut NhApp);
}

pub enum CustomModalResult {
    KeepOpen,
    CloseUnmodified,
    CloseModified(ModelUuid),
}

pub trait CustomModal {
    fn show(
        &mut self,
        d: &mut GlobalDrawingContext,
        ui: &mut egui::Ui,
        commands: &mut Vec<ProjectCommand>,
    ) -> CustomModalResult;
}

pub struct ErrorModal {
    message: String,
}

impl ErrorModal {
    pub fn new_box(message: String) -> Box<dyn CustomModal> {
        Box::new(Self { message })
    }
}

impl CustomModal for ErrorModal {
    fn show(
        &mut self,
        gdc: &mut GlobalDrawingContext,
        ui: &mut egui::Ui,
        _commands: &mut Vec<ProjectCommand>,
    ) -> CustomModalResult {
        ui.label(&self.message);

        if ui.button(gdc.translate_0("nh-generic-ok")).clicked() {
            CustomModalResult::CloseUnmodified
        } else {
            CustomModalResult::KeepOpen
        }
    }
}

enum FileIOOperation {
    ProjectOpen(FileHandle),
    ProjectOpenContent(
        FileHandle,
        Result<Box<dyn FsReadAbstraction + Send>, NhDeserializeError>,
    ),
    FilesUpload(Vec<FileHandle>),
    FilesUploadContent(Vec<(FileHandle, Vec<u8>)>),
    ProjectSave(FileHandle),
    ImageExport(FileHandle, ViewUuid, ERef<dyn DiagramController>),
    Error(String),
}

#[derive(Clone, PartialEq)]
pub enum SetShortcut {
    Global(SimpleProjectCommand),
    Diagram(&'static str, uuid::Uuid),
}
impl SetShortcut {
    pub fn is_global(&self, command: &SimpleProjectCommand) -> bool {
        match self {
            SetShortcut::Global(cmd) => cmd == command,
            SetShortcut::Diagram(..) => false,
        }
    }
    pub fn is_diagram(&self, uuid: &uuid::Uuid) -> bool {
        match self {
            SetShortcut::Global(_) => false,
            SetShortcut::Diagram(_, id) => id == uuid,
        }
    }
}

type DefaultSettingsF = fn() -> Box<dyn DiagramSettings>;
type DeserializeSettingsF = fn(toml::Value) -> Result<Box<dyn DiagramSettings>, ()>;
type DefaultNameF = fn(u32) -> String;
type DiagramConstructorF = fn(&str) -> (ViewUuid, ERef<dyn DiagramController + 'static>);
type DeserializeControllerF = fn(
    ControllerUuid,
    &mut NhDeserializer,
) -> Result<ERef<dyn DiagramController>, NhDeserializeError>;
type ShowClipboardF =
    fn(&mut egui::Ui, egui::Rect, &GlobalDrawingContext, &dyn DiagramSettings, &[Box<dyn Any>]);

#[derive(Clone)]
struct DiagramCreationData {
    directory: &'static str,
    description: &'static str,
    constructors: &'static [(
        &'static str,
        &'static DefaultNameF,
        &'static DiagramConstructorF,
    )],
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct ShadesProfile {
    name: String,
    default_color: egui::Color32,
}

impl ShadesProfile {
    fn new(name: &str, default_color: egui::Color32) -> Self {
        Self {
            name: name.to_owned(),
            default_color,
        }
    }
    fn get(&self, _diagram_type: &str) -> egui::Color32 {
        self.default_color
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize, Debug)]
pub struct ProjectMeta {
    name: String,
    version: String,
    description: String,
    author: String,
}

struct NhContext {
    file_io_channel: (Sender<FileIOOperation>, Receiver<FileIOOperation>),
    project_path: Option<std::path::PathBuf>,
    pub diagram_controllers: HashMap<ViewUuid, ERef<dyn DiagramController>>,
    project_meta: ProjectMeta,
    project_hierarchy: HierarchyNode,
    project_hierarchy_filter: String,
    filtered_project_hierarchy: Option<Option<HierarchyNode>>,
    tree_view_state: TreeViewState<EntityUuid>,
    diagram_deserializers: HashMap<String, &'static DeserializeControllerF>,
    new_diagram_no: u32,
    document_buffers: HashMap<ResourceUuid, Option<String>>,
    clipboard_empty: bool,
    clipboards: Vec<(&'static str, ViewUuid, usize, Arc<Vec<Box<dyn Any>>>)>,
    clipboard_history_item_height: u32,
    pub custom_tabs: HashMap<uuid::Uuid, Arc<RwLock<dyn CustomTab>>>,
    custom_modal: Option<Box<dyn CustomModal>>,

    pub style: Option<Style>,
    zoom_factor: f32,
    zoom_with_keyboard: bool,
    diagram_type_hierarchy: DiagramTypeHierarchyNode,
    diagram_settings: HashMap<
        &'static str,
        (
            Box<dyn DiagramSettings>,
            Box<dyn DiagramSettings>,
            &'static DefaultSettingsF,
            &'static ShowClipboardF,
        ),
    >,
    shades_profiles: Vec<ShadesProfile>,
    selected_shades_profile: usize,
    selected_language: usize,
    languages_order: Vec<unic_langid::LanguageIdentifier>,
    shortcut_top_order: Vec<(SimpleProjectCommand, egui::KeyboardShortcut)>,
    modifier_settings: ModifierSettings,
    drawing_context: GlobalDrawingContext,

    new_diagram_data: HashMap<usize, (&'static str, DiagramCreationData)>,
    new_diagram_selected_kind: usize,
    new_diagram_selected_constructor: usize,
    new_diagram_name: String,
    new_diagram_target_folder: FolderUuid,

    unprocessed_commands: Vec<ProjectCommand>,
    affected_models: HashSet<ModelUuid>,
    should_change_title: bool,
    has_unsaved_changes: bool,

    open_unique_tabs: HashSet<NhTab>,
    last_focused_diagram: Option<ViewUuid>,
    svg_export_menu: Option<(
        ViewUuid,
        ERef<dyn DiagramController>,
        Option<FileHandle>,
        bool,
        bool,
        Highlight,
        f32,
        f32,
    )>,
    confirm_modal_reason: Option<ProjectCommand>,
    unintended_deletes_data: Option<(Vec<ModelUuid>, Vec<ModelUuid>, Vec<(usize, ViewUuid)>)>,
    shortcut_being_set: Option<SetShortcut>,
    selected_global_color: Option<uuid::Uuid>,

    search_query: String,
    search_error: String,
    model_search_results: ModelSearchResults,
    resource_search_results: ResourceSearchResults,

    show_close_buttons: bool,
    show_add_buttons: bool,
    draggable_tabs: bool,
    show_tab_name_on_hover: bool,
    allowed_splits: AllowedSplits,
    show_window_close: bool,
    show_window_collapse: bool,
}

impl NhContext {
    const DEFAULT_TOOL_ITEM_HEIGHT: u32 = 60;

    fn default_shades_profiles() -> Vec<ShadesProfile> {
        vec![
            ShadesProfile::new("Light", egui::Color32::TRANSPARENT),
            ShadesProfile::new("Medium", egui::Color32::BLACK.gamma_multiply(0.4)),
            ShadesProfile::new("Dark", egui::Color32::BLACK.gamma_multiply(0.6)),
        ]
    }

    fn default_modifier_settings() -> ModifierSettings {
        Default::default()
    }

    fn default_shortcuts() -> HashMap<SimpleProjectCommand, egui::KeyboardShortcut> {
        let mut shortcuts = HashMap::new();
        shortcuts.insert(
            SimpleProjectCommand::SwapTopLanguages,
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::L),
        );
        shortcuts.insert(
            SimpleProjectCommand::CycleShadesProfiles,
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::K),
        );
        shortcuts.insert(
            SimpleProjectCommand::OpenProject(false),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O),
        );
        shortcuts.insert(
            SimpleProjectCommand::SaveProject,
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::S),
        );
        shortcuts.insert(
            SimpleProjectCommand::SaveProjectAs,
            egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::S,
            ),
        );
        shortcuts.insert(
            DiagramCommand::UndoImmediate.into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z),
        );
        shortcuts.insert(
            DiagramCommand::RedoImmediate.into(),
            egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            ),
        );
        shortcuts.insert(
            DiagramCommand::HighlightAllElements(true, Highlight::SELECTED).into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::A),
        );
        shortcuts.insert(
            DiagramCommand::HighlightAllElements(false, Highlight::SELECTED).into(),
            egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::A,
            ),
        );
        shortcuts.insert(
            DiagramCommand::InvertSelection.into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::I),
        );
        shortcuts.insert(
            DiagramCommand::CutSelectedElements(None).into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::X),
        );
        shortcuts.insert(
            DiagramCommand::CopySelectedElements.into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::C),
        );
        shortcuts.insert(
            DiagramCommand::PasteClipboardElements(None, None).into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::V),
        );
        shortcuts.insert(
            DiagramCommand::DeleteSelectedElements(None, None).into(),
            egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Delete),
        );
        shortcuts.insert(
            DiagramCommand::ArrangeSelected(Arrangement::BringToFront).into(),
            egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Plus,
            ),
        );
        shortcuts.insert(
            DiagramCommand::ArrangeSelected(Arrangement::ForwardOne).into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Plus),
        );
        shortcuts.insert(
            DiagramCommand::ArrangeSelected(Arrangement::BackwardOne).into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Minus),
        );
        shortcuts.insert(
            DiagramCommand::ArrangeSelected(Arrangement::SendToBack).into(),
            egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Minus,
            ),
        );
        shortcuts.insert(
            DiagramCommand::ZoomToFit {
                selected_only: false,
            }
            .into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::J),
        );
        shortcuts.insert(
            DiagramCommand::PanCamera(-1, 0).into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::ArrowLeft),
        );
        shortcuts.insert(
            DiagramCommand::PanCamera(1, 0).into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::ArrowRight),
        );
        shortcuts.insert(
            DiagramCommand::PanCamera(0, -1).into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::ArrowUp),
        );
        shortcuts.insert(
            DiagramCommand::PanCamera(0, 1).into(),
            egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::ArrowDown),
        );
        shortcuts
    }
}

impl TabViewer for NhContext {
    type Tab = NhTab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        egui::Id::unique(tab)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> WidgetText {
        match tab {
            NhTab::Diagram { uuid } => {
                let c = self.diagram_controllers.get(uuid).unwrap().read();
                (&*c.view_name(uuid)).into()
            }
            NhTab::Resource { uuid, .. } => self
                .drawing_context
                .raw_resources
                .get(uuid)
                .unwrap()
                .0
                .clone()
                .into(),
            NhTab::CustomTab { uuid } => self
                .custom_tabs
                .get(uuid)
                .unwrap()
                .read()
                .unwrap()
                .title()
                .into(),
            t => t.name(&self.drawing_context).into(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        // TODO: remove when egui/#5138 is fixed?
        ui.spacing_mut().combo_width = 250.0;
        ui.spacing_mut().combo_height = 400.0;

        match tab {
            NhTab::NewDiagram => self.show_newdiagram_tab(ui),
            NhTab::Settings => self.show_settings_tab(ui),

            NhTab::ProjectHierarchy => self.show_project_hierarchy(ui),
            NhTab::ModelHierarchy => self.show_model_hierarchy(ui),

            NhTab::Search => self.show_search(ui),
            NhTab::Toolbar => self.show_toolbar(ui),
            NhTab::ClipboardHistory => self.show_clipboard_history(ui),
            NhTab::Properties => self.show_properties(ui),
            NhTab::ProjectSettings => self.show_project_settings(ui),
            NhTab::Outline => self.show_outline(ui),

            NhTab::Diagram { uuid } => self.show_diagram_tab(uuid, ui),
            NhTab::Resource { uuid, mode } => match mode {
                ResourceTabMode::Preview => {
                    if let Some(new_mode) = self.show_resource_preview_tab(uuid, ui) {
                        *mode = new_mode;
                    }
                }
                ResourceTabMode::EditAndPreview => {
                    ui.columns(2, |columns| {
                        egui::ScrollArea::vertical().show(&mut columns[0], |ui| {
                            if let Some(new_mode) = self.show_resource_edit_tab(uuid, ui) {
                                *mode = new_mode;
                            }
                        });
                        self.show_resource_preview_tab(uuid, &mut columns[1]);
                    });
                }
                ResourceTabMode::Edit => {
                    if let Some(new_mode) = self.show_resource_edit_tab(uuid, ui) {
                        *mode = new_mode;
                    }
                }
            },
            NhTab::CustomTab { uuid } => self.show_custom_tab(uuid, ui),
        }
    }

    fn context_menu(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab, _node: NodePath) {
        match tab {
            NhTab::Toolbar => {
                if ui.button("Edit").clicked() {
                    self.unprocessed_commands
                        .push(ProjectCommand::OpenAndFocusTab(NhTab::Settings, None));
                    // TODO: open relevant collapsible headers
                }
            }
            NhTab::Resource { uuid, mode } => {
                let res = self.drawing_context.raw_resources.get(uuid).unwrap();
                let is_previewable = is_previewable_resource(&res.0);

                if ui
                    .add_enabled(
                        is_previewable,
                        egui::RadioButton::new(*mode == ResourceTabMode::Preview, "Preview"),
                    )
                    .clicked()
                {
                    *mode = ResourceTabMode::Preview;
                }
                if ui
                    .add_enabled(
                        is_previewable,
                        egui::RadioButton::new(
                            *mode == ResourceTabMode::EditAndPreview,
                            "Edit and Preview",
                        ),
                    )
                    .clicked()
                {
                    *mode = ResourceTabMode::EditAndPreview;
                }
                if ui
                    .add(egui::RadioButton::new(
                        *mode == ResourceTabMode::Edit,
                        "Edit",
                    ))
                    .clicked()
                {
                    *mode = ResourceTabMode::Edit;
                }
                ui.separator();
            }
            _ => {}
        }
    }

    fn on_close(&mut self, tab: &mut Self::Tab) -> OnCloseResponse {
        self.open_unique_tabs.remove(tab);
        OnCloseResponse::Close
    }
}

fn add_project_element_block(
    gdc: &GlobalDrawingContext,
    ui: &mut egui::Ui,
    commands: &mut Vec<ProjectCommand>,
    target_folder: &FolderUuid,
) {
    if ui
        .button(gdc.translate_0("nh-project-addnewdocument"))
        .clicked()
    {
        commands.push(ProjectCommand::AddNewResource {
            into: *target_folder,
            uuid: ResourceUuid::now_v7(),
            name: "New Document.txt".to_owned(),
            content: vec![],
        });
    }

    if ui
        .button(gdc.translate_0("nh-project-addnewdiagram"))
        .clicked()
    {
        commands.push(ProjectCommand::SetInsertionTargetFolder(*target_folder));
        commands.push(ProjectCommand::OpenAndFocusTab(NhTab::NewDiagram, None));
    }

    if ui
        .button(gdc.translate_0("nh-project-uploadnewresource"))
        .clicked()
    {
        commands.push(SimpleProjectCommand::UploadNewResource.into());
    }
    ui.separator();
}

fn collect_implied_nodes(
    e: &HierarchyNode,
    targets: &HashSet<EntityUuid>,
    total: &mut HashSet<EntityUuid>,
) {
    fn add_all(e: &HierarchyNode, total: &mut HashSet<EntityUuid>) {
        total.insert(e.uuid());
        match e {
            HierarchyNode::Folder(_, _, hierarchy_nodes) => {
                hierarchy_nodes.iter().for_each(|e| add_all(e, total));
            }
            HierarchyNode::Diagram(..) | HierarchyNode::Resource(..) => {}
        }
    }

    if targets.contains(&e.uuid()) {
        add_all(e, total);
    } else {
        match e {
            HierarchyNode::Folder(_, _, hierarchy_nodes) => {
                hierarchy_nodes
                    .iter()
                    .for_each(|e| collect_implied_nodes(e, targets, total));
            }
            HierarchyNode::Diagram(..) | HierarchyNode::Resource(..) => {}
        }
    }
}

macro_rules! supported_extensions {
    ($got:expr) => {
        format!(
            "Expected a path with a known extension (.nhp, .nhpz), got {:?}",
            $got
        )
    };
}

#[cfg(not(target_arch = "wasm32"))]
fn execute<F: Future<Output = ()> + Send + 'static>(f: F) {
    // this is stupid... use any executor of your choice instead
    std::thread::spawn(move || futures::executor::block_on(f));
}
#[cfg(target_arch = "wasm32")]
fn execute<F: Future<Output = ()> + 'static>(f: F) {
    wasm_bindgen_futures::spawn_local(f);
}

fn is_previewable_resource(name: &str) -> bool {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str());
    ext.is_some_and(|e| {
        e.eq_ignore_ascii_case("svg")
            || e.eq_ignore_ascii_case("jpg")
            || e.eq_ignore_ascii_case("jpeg")
            || e.eq_ignore_ascii_case("png")
    })
}

impl NhContext {
    fn set_project_path(&mut self, project_path: Option<PathBuf>) {
        self.project_path = project_path;
        self.should_change_title = true;
    }
    fn set_has_unsaved_changes(&mut self, has_unsaved_changes: bool) {
        self.has_unsaved_changes = has_unsaved_changes;
        self.should_change_title = true;
    }

    fn export_project(&self, fh: FileHandle) -> Result<(), NhSerializeError> {
        let project_file_name = PathBuf::from(fh.file_name());
        let extension = if cfg!(target_arch = "wasm32") {
            "nhpz"
        } else {
            project_file_name
                .extension()
                .and_then(|e| e.to_str())
                .ok_or_else(|| supported_extensions!(project_file_name))?
        };
        match extension {
            #[cfg(not(target_arch = "wasm32"))]
            "nhp" => {
                let project_file_path = fh.path().to_path_buf();
                let containing_folder = project_file_path.parent().ok_or_else(|| {
                    format!("Path {:?} does not have a valid parent", project_file_path)
                })?;
                let (sources_folder_name, sources_folder_name_str, file_name) = project_file_path
                    .file_stem()
                    .and_then(|s| {
                        project_file_path
                            .file_name()
                            .and_then(|n| s.to_str().map(|s2| (s, s2, n)))
                    })
                    .ok_or_else(|| supported_extensions!(project_file_path))?;
                let mut wa = FsRawWriter::new(containing_folder, file_name, sources_folder_name)?;
                self.export_project_nhp(&mut wa, sources_folder_name_str)
            }
            "nhpz" => {
                let s = self.file_io_channel.0.clone();
                let mut wa = ZipFsWriter::new("project.nhp", "project");
                if let Err(e) = self.export_project_nhp(&mut wa, "project") {
                    let _ = s.send(FileIOOperation::Error(format!("Error exporting: {:?}", e)));
                    return Err(e);
                };
                execute(async move {
                    match ZipFsWriter::into_bytes(wa) {
                        Err(e) => {
                            let _ =
                                s.send(FileIOOperation::Error(format!("Error exporting: {:?}", e)));
                        }
                        Ok(bytes) => {
                            if let Err(e) = fh.write(&bytes).await {
                                let _ = s
                                    .send(FileIOOperation::Error(format!("Error saving: {:?}", e)));
                            }
                        }
                    }
                });
                Ok(())
            }
            _otherwise => Err(supported_extensions!(project_file_name).into()),
        }
    }
    fn export_project_nhp<WA: FsWriteAbstraction>(
        &self,
        wa: &mut WA,
        sources_folder_name: &str,
    ) -> Result<(), NhSerializeError> {
        let HierarchyNode::Folder(.., children) = &self.project_hierarchy else {
            return Err("invalid hierarchy root for project export"
                .to_owned()
                .into());
        };

        common::project_serde::NhProjectSerialization::write_to(
            wa,
            &self.project_meta,
            sources_folder_name,
            self.new_diagram_no as usize,
            children,
            &self.drawing_context.global_colors,
            &self.diagram_controllers,
            &self.drawing_context.raw_resources,
        )
    }
    fn import_project(&mut self, fh: FileHandle) -> Result<(), NhDeserializeError> {
        let project_file_name = PathBuf::from(fh.file_name());
        let extension = if cfg!(target_arch = "wasm32") {
            "nhpz"
        } else {
            project_file_name
                .extension()
                .and_then(|e| e.to_str())
                .ok_or_else(|| supported_extensions!(project_file_name))?
        };
        match extension {
            #[cfg(not(target_arch = "wasm32"))]
            "nhp" => {
                let project_file_path = fh.path().to_path_buf();
                let containing_folder = project_file_path.parent().ok_or_else(|| {
                    format!("Path {:?} does not have a valid parent", project_file_path)
                })?;
                let file_name = project_file_path
                    .file_name()
                    .ok_or_else(|| supported_extensions!(project_file_path))?;
                let rr =
                    FsRawReader::new(containing_folder.to_path_buf(), file_name.to_os_string())
                        .map(|e| Box::new(e) as Box<dyn FsReadAbstraction + Send>)
                        .map_err(|e| e.into());
                let _ = self
                    .file_io_channel
                    .0
                    .send(FileIOOperation::ProjectOpenContent(fh, rr));
                Ok(())
            }
            "nhpz" => {
                let s = self.file_io_channel.0.clone();
                execute(async move {
                    let file_contents = fh.read().await;
                    let zfsr = ZipFsReader::new(file_contents, "project.nhp", "project")
                        .map(|e| Box::new(e) as Box<dyn FsReadAbstraction + Send>)
                        .map_err(|e| e.into());
                    let _ = s.send(FileIOOperation::ProjectOpenContent(fh, zfsr));
                });
                Ok(())
            }
            _otherwise => Err(supported_extensions!(project_file_name).into()),
        }
    }
    fn import_project_nhp(
        &mut self,
        ra: &mut dyn FsReadAbstraction,
    ) -> Result<(), NhDeserializeError> {
        let project_file_bytes = ra.read_manifest_file()?;
        let project_file_str = str::from_utf8(&project_file_bytes)?;
        let pdto: common::project_serde::NhProjectSerialization =
            toml::from_str(project_file_str).map_err(|e| (e, None))?;
        let (hierarchy, top_level_views, resources) =
            pdto.deserialize_all(ra, &self.diagram_deserializers)?;

        // All good, clear and set fields
        self.clear_project_data();

        let HierarchyNode::Folder(_, project_name, children) = &mut self.project_hierarchy else {
            unreachable!("clear_project_data set hierarchy root to non-folder value")
        };
        for e in hierarchy {
            children.push(e);
        }
        self.project_meta = pdto.project_meta();
        *project_name = self.project_meta.name.clone().into();
        self.new_diagram_no = pdto.new_diagram_no_counter() as u32;
        for e in &top_level_views {
            e.1.write()
                .refresh_all_buffers(&mut self.drawing_context.model_labels);
        }
        self.diagram_controllers = top_level_views;
        self.drawing_context.raw_resources = resources;
        self.drawing_context.global_colors = pdto.global_colors();

        Ok(())
    }
    fn clear_project_data(&mut self) {
        self.project_path = None;
        self.diagram_controllers.clear();
        self.project_meta = ProjectMeta {
            name: "New Project".to_owned(),
            version: "".to_owned(),
            description: "".to_owned(),
            author: "".to_owned(),
        };
        self.project_hierarchy =
            HierarchyNode::Folder(FolderUuid::nil(), "New Project".to_owned().into(), vec![]);
        self.new_diagram_no = 1;
        self.drawing_context.raw_resources.clear();
        self.document_buffers.clear();
        self.drawing_context.image_data.write().unwrap().clear();
        self.custom_tabs.clear();
        self.drawing_context.global_colors = ColorBundle::new();

        self.unprocessed_commands.clear();
        self.should_change_title = true;
        self.has_unsaved_changes = false;

        self.last_focused_diagram = None;
        self.svg_export_menu = None;
        self.confirm_modal_reason = None;
    }

    fn sort_shortcuts(&mut self) {
        self.shortcut_top_order = self
            .drawing_context
            .shortcuts
            .iter()
            .map(|(&k, &v)| (k, v))
            .collect();

        fn weight(m: &egui::KeyboardShortcut) -> u32 {
            m.modifiers.alt as u32 + m.modifiers.command as u32 + m.modifiers.shift as u32
        }

        self.shortcut_top_order
            .sort_by_key(|e| std::cmp::Reverse(weight(&e.1)));
    }

    fn new_diagram_name(&self) -> String {
        self.new_diagram_data
            .get(&self.new_diagram_selected_kind)
            .and_then(|e| e.1.constructors.get(self.new_diagram_selected_constructor))
            .map(|e| e.1(self.new_diagram_no))
            .unwrap_or_else(|| "diagram".to_owned())
    }

    fn show_project_hierarchy(&mut self, ui: &mut egui::Ui) {
        if self.filtered_project_hierarchy.is_none() {
            fn h(
                hn: &HierarchyNode,
                resources: &HashMap<ResourceUuid, (String, Vec<u8>)>,
                filter_string: &str,
            ) -> Option<HierarchyNode> {
                match hn {
                    HierarchyNode::Folder(folder_uuid, folder_name, hierarchy_nodes) => {
                        let matching_children: Vec<_> = hierarchy_nodes
                            .iter()
                            .flat_map(|e| h(e, resources, filter_string))
                            .collect();
                        match !matching_children.is_empty()
                            || caseless::default_case_fold_str(&folder_name).contains(filter_string)
                        {
                            true => Some(HierarchyNode::Folder(
                                *folder_uuid,
                                folder_name.clone(),
                                matching_children,
                            )),
                            false => None,
                        }
                    }
                    HierarchyNode::Diagram(view_uuid, eref) => {
                        match caseless::default_case_fold_str(&eref.read().view_name(view_uuid))
                            .contains(filter_string)
                        {
                            true => Some(hn.clone()),
                            false => None,
                        }
                    }
                    HierarchyNode::Resource(resource_uuid) => match resources.get(resource_uuid) {
                        Some(e)
                            if caseless::default_case_fold_str(&e.0).contains(filter_string) =>
                        {
                            Some(hn.clone())
                        }
                        _ => None,
                    },
                }
            }

            self.filtered_project_hierarchy = Some(h(
                &self.project_hierarchy,
                &self.drawing_context.raw_resources,
                &caseless::default_case_fold_str(&self.project_hierarchy_filter),
            ));
        }

        macro_rules! translate {
            ($msg_name:expr) => {
                self.drawing_context.translate_0($msg_name)
            };
        }

        enum ContextMenuAction {
            NewFolder {
                target: FolderUuid,
            },
            CollapseAt {
                collapse: CollapseMode,
                recurse: bool,
                target: FolderUuid,
            },
            RenameElements(EntityUuid),
            DeleteElements(EntityUuid),
        }

        fn hierarchy(
            builder: &mut egui_ltreeview::TreeViewBuilder<EntityUuid>,
            gdc: &GlobalDrawingContext,
            hn: &HierarchyNode,
            resources: &HashMap<ResourceUuid, (String, Vec<u8>)>,
            cma: &mut Option<ContextMenuAction>,
            commands: &mut Vec<ProjectCommand>,
            target_folder: &FolderUuid,
        ) {
            match hn {
                HierarchyNode::Folder(uuid, name, children) => {
                    builder.node(
                        NodeBuilder::dir((*uuid).into())
                            .label(&**name)
                            .context_menu(|ui| {
                                ui.set_min_width(MIN_MENU_WIDTH);

                                if uuid.is_nil() {
                                    if ui.button(gdc.translate_0("nh-edit")).clicked() {
                                        commands.push(ProjectCommand::OpenAndFocusTab(
                                            NhTab::ProjectSettings,
                                            None,
                                        ));
                                    }
                                    ui.separator();
                                }

                                if ui
                                    .button(gdc.translate_0("nh-tab-projecthierarchy-newfolder"))
                                    .clicked()
                                {
                                    *cma = Some(ContextMenuAction::NewFolder { target: *uuid });
                                    ui.close();
                                }

                                add_project_element_block(gdc, ui, commands, uuid);

                                if ui
                                    .button(
                                        gdc.translate_0("nh-tab-projecthierarchy-togglecollapse"),
                                    )
                                    .clicked()
                                {
                                    *cma = Some(ContextMenuAction::CollapseAt {
                                        collapse: CollapseMode::Toggle,
                                        recurse: false,
                                        target: *uuid,
                                    });
                                    ui.close();
                                }
                                if ui
                                    .button(
                                        gdc.translate_0("nh-tab-projecthierarchy-collapsechildren"),
                                    )
                                    .clicked()
                                {
                                    *cma = Some(ContextMenuAction::CollapseAt {
                                        collapse: CollapseMode::Collapse,
                                        recurse: true,
                                        target: *uuid,
                                    });
                                    ui.close();
                                }
                                if ui
                                    .button(
                                        gdc.translate_0(
                                            "nh-tab-projecthierarchy-uncollapsechildren",
                                        ),
                                    )
                                    .clicked()
                                {
                                    *cma = Some(ContextMenuAction::CollapseAt {
                                        collapse: CollapseMode::Uncollapse,
                                        recurse: true,
                                        target: *uuid,
                                    });
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .button(gdc.translate_0("nh-tab-projecthierarchy-rename"))
                                    .clicked()
                                {
                                    *cma = Some(ContextMenuAction::RenameElements((*uuid).into()));
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .button(gdc.translate_0("nh-tab-projecthierarchy-delete"))
                                    .clicked()
                                {
                                    *cma = Some(ContextMenuAction::DeleteElements((*uuid).into()));
                                    ui.close();
                                }
                            }),
                    );

                    for c in children {
                        hierarchy(builder, gdc, c, resources, cma, commands, uuid);
                    }

                    builder.close_dir();
                }
                HierarchyNode::Diagram(uuid, c) => {
                    let view_name = c.read().view_name(uuid);
                    builder.node(
                        NodeBuilder::leaf((*uuid).into())
                            .label(&*view_name)
                            .context_menu(|ui| {
                                ui.set_min_width(MIN_MENU_WIDTH);

                                if ui
                                    .button(gdc.translate_0("nh-tab-projecthierarchy-open"))
                                    .clicked()
                                {
                                    commands.push(ProjectCommand::OpenAndFocusTab(
                                        NhTab::Diagram { uuid: *uuid },
                                        None,
                                    ));
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .button(gdc.translate_0("nh-tab-projecthierarchy-newfolder"))
                                    .clicked()
                                {
                                    *cma = Some(ContextMenuAction::NewFolder {
                                        target: *target_folder,
                                    });
                                    ui.close();
                                }

                                add_project_element_block(gdc, ui, commands, target_folder);

                                if let Some((new_uuid, new_c)) =
                                    c.write().show_duplication_menu(gdc, ui, uuid)
                                {
                                    let new_c = new_c.unwrap_or_else(|| c.clone());
                                    commands.push(ProjectCommand::AddNewDiagram {
                                        parent: FolderUuid::nil(),
                                        view_uuid: new_uuid,
                                        diagram: new_c,
                                    });
                                    commands.push(ProjectCommand::OpenAndFocusTab(
                                        NhTab::Diagram { uuid: new_uuid },
                                        None,
                                    ));
                                }

                                ui.separator();
                                if ui
                                    .button(gdc.translate_0("nh-tab-projecthierarchy-rename"))
                                    .clicked()
                                {
                                    *cma = Some(ContextMenuAction::RenameElements((*uuid).into()));
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .button(gdc.translate_0("nh-tab-projecthierarchy-delete"))
                                    .clicked()
                                {
                                    *cma = Some(ContextMenuAction::DeleteElements((*uuid).into()));
                                    ui.close();
                                }
                            }),
                    );
                }
                HierarchyNode::Resource(uuid) => {
                    let r = resources.get(uuid).unwrap();
                    builder.node(NodeBuilder::leaf((*uuid).into()).label(&r.0).context_menu(
                        |ui| {
                            ui.set_min_width(MIN_MENU_WIDTH);

                            if is_previewable_resource(&r.0)
                                && ui
                                    .button(gdc.translate_0("nh-tab-projecthierarchy-open"))
                                    .clicked()
                            {
                                commands.push(ProjectCommand::OpenAndFocusTab(
                                    NhTab::Resource {
                                        uuid: *uuid,
                                        mode: ResourceTabMode::Preview,
                                    },
                                    None,
                                ));
                                ui.close();
                            }
                            if ui.button(gdc.translate_0("nh-edit")).clicked() {
                                commands.push(ProjectCommand::OpenAndFocusTab(
                                    NhTab::Resource {
                                        uuid: *uuid,
                                        mode: ResourceTabMode::Edit,
                                    },
                                    None,
                                ));
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .button(gdc.translate_0("nh-tab-projecthierarchy-newfolder"))
                                .clicked()
                            {
                                *cma = Some(ContextMenuAction::NewFolder {
                                    target: *target_folder,
                                });
                                ui.close();
                            }

                            add_project_element_block(gdc, ui, commands, target_folder);

                            if ui
                                .button(gdc.translate_0("nh-tab-projecthierarchy-duplicate"))
                                .clicked()
                            {
                                commands.push(ProjectCommand::DuplicateResource(*uuid));
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .button(gdc.translate_0("nh-tab-projecthierarchy-rename"))
                                .clicked()
                            {
                                *cma = Some(ContextMenuAction::RenameElements((*uuid).into()));
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .button(gdc.translate_0("nh-tab-projecthierarchy-delete"))
                                .clicked()
                            {
                                *cma = Some(ContextMenuAction::DeleteElements((*uuid).into()));
                                ui.close();
                            }
                        },
                    ));
                }
            }
        }

        let mut fallback_menu_action = None;
        let mut node_menu_action = None;
        let mut fallback_menu_commands = Vec::new();
        let mut node_menu_commands = Vec::new();
        let mut actions_commands = Vec::new();

        let tree_height =
            (ui.available_height() - ui.spacing().interact_size.y - ui.spacing().item_spacing.y)
                .max(0.0);
        egui::ScrollArea::vertical()
            .max_height(tree_height)
            .auto_shrink(false)
            .show(ui, |ui| {
                let id = ui.make_persistent_id("Project Hierarchy Tree View");
                let (_response, actions) = TreeView::new(id)
                    .fallback_context_menu(|ui, selected_nodes| {
                        if ui
                            .button(translate!("nh-tab-projecthierarchy-newfolder"))
                            .clicked()
                        {
                            fallback_menu_action = Some(ContextMenuAction::NewFolder {
                                target: FolderUuid::nil(),
                            });
                            ui.close();
                        }
                        add_project_element_block(
                            &self.drawing_context,
                            ui,
                            &mut fallback_menu_commands,
                            &FolderUuid::nil(),
                        );

                        if ui
                            .button(translate!("nh-tab-projecthierarchy-collapseall"))
                            .clicked()
                        {
                            fallback_menu_action = Some(ContextMenuAction::CollapseAt {
                                collapse: CollapseMode::Collapse,
                                recurse: true,
                                target: FolderUuid::nil(),
                            });
                        }
                        if ui
                            .button(translate!("nh-tab-projecthierarchy-uncollapseall"))
                            .clicked()
                        {
                            fallback_menu_action = Some(ContextMenuAction::CollapseAt {
                                collapse: CollapseMode::Uncollapse,
                                recurse: true,
                                target: FolderUuid::nil(),
                            });
                        }

                        if !selected_nodes.is_empty() {
                            ui.separator();
                            if ui
                                .button(translate!("nh-tab-projecthierarchy-renameselected"))
                                .clicked()
                            {
                                fallback_menu_action = Some(ContextMenuAction::RenameElements(
                                    selected_nodes.first().cloned().unwrap(),
                                ));
                                ui.close();
                            }

                            ui.separator();
                            if ui
                                .button(translate!("nh-tab-projecthierarchy-deleteselected"))
                                .clicked()
                            {
                                fallback_menu_action = Some(ContextMenuAction::DeleteElements(
                                    selected_nodes.first().cloned().unwrap(),
                                ));
                                ui.close();
                            }
                        }
                    })
                    .show_state(ui, &mut self.tree_view_state, |builder| {
                        if let Some(Some(fph)) = &self.filtered_project_hierarchy {
                            hierarchy(
                                builder,
                                &self.drawing_context,
                                fph,
                                &self.drawing_context.raw_resources,
                                &mut node_menu_action,
                                &mut node_menu_commands,
                                &FolderUuid::nil(),
                            );
                        }
                    });

                macro_rules! node_to_tab {
                    ($node:expr) => {
                        match ($node, self.project_hierarchy.get($node)) {
                            (EntityUuid::View(uuid), Some((HierarchyNode::Diagram(..), _))) => {
                                Some(NhTab::Diagram { uuid: *uuid })
                            }
                            (
                                EntityUuid::Resource(uuid),
                                Some((HierarchyNode::Resource(..), _)),
                            ) => {
                                let r = self.drawing_context.raw_resources.get(uuid).unwrap();
                                Some(NhTab::Resource {
                                    uuid: *uuid,
                                    mode: match is_previewable_resource(&r.0) {
                                        true => ResourceTabMode::Preview,
                                        false => ResourceTabMode::Edit,
                                    },
                                })
                            }
                            _ => None,
                        }
                    };
                }

                for action in actions.into_iter() {
                    match action {
                        egui_ltreeview::Action::Activate(a) => {
                            for tab in a.selected.iter().flat_map(|e| node_to_tab!(e)) {
                                actions_commands.push(ProjectCommand::OpenAndFocusTab(tab, None));
                            }
                        }
                        egui_ltreeview::Action::MoveExternal(dnde) => {
                            for tab in dnde.source.iter().flat_map(|e| node_to_tab!(e)) {
                                actions_commands.push(ProjectCommand::OpenAndFocusTab(
                                    tab,
                                    Some(dnde.position),
                                ));
                            }
                        }
                        egui_ltreeview::Action::Move(dnd) => {
                            let target_is_folder = matches!(&dnd.target, EntityUuid::Folder(_));

                            for source_id in &dnd.source {
                                if let Some((_source_node, source_node_parent)) =
                                    self.project_hierarchy.get(source_id)
                                    && (target_is_folder || dnd.target == source_node_parent.uuid())
                                    && let Some(source) = self.project_hierarchy.remove(source_id)
                                {
                                    _ = self.project_hierarchy.insert(
                                        &dnd.target,
                                        dnd.position,
                                        source,
                                    );
                                    self.set_has_unsaved_changes(true);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            });

        let filter_response = ui.add(
            egui::TextEdit::singleline(&mut self.project_hierarchy_filter)
                .hint_text("Filter…")
                .desired_width(f32::INFINITY)
                .return_key(None),
        );
        if filter_response.changed() {
            self.filtered_project_hierarchy = None;
        }

        let get_multiple_targets = |target| -> HashSet<EntityUuid> {
            if self
                .tree_view_state
                .selected()
                .iter()
                .find(|e| **e == target)
                .is_some()
            {
                self.tree_view_state.selected().iter().cloned().collect()
            } else {
                std::iter::once(target).collect()
            }
        };
        let context_menu_action = fallback_menu_action.or(node_menu_action);
        if let Some(c) = context_menu_action {
            match c {
                ContextMenuAction::NewFolder { target: uuid } => {
                    let _ = self.project_hierarchy.insert(
                        &uuid.into(),
                        egui_ltreeview::DirPosition::Last,
                        HierarchyNode::Folder(FolderUuid::now_v7(), "New folder".into(), vec![]),
                    );
                    self.set_has_unsaved_changes(true);
                }
                ContextMenuAction::CollapseAt {
                    collapse,
                    recurse,
                    target,
                } => {
                    let mut f = |e: &HierarchyNode| {
                        if recurse {
                            e.for_each(&mut |e| {
                                self.tree_view_state.set_openness(
                                    e.uuid(),
                                    collapse.get_openness(
                                        self.tree_view_state.is_open(&e.uuid()).unwrap_or(true),
                                    ),
                                )
                            })
                        } else {
                            self.tree_view_state.set_openness(
                                e.uuid(),
                                collapse.get_openness(
                                    self.tree_view_state.is_open(&e.uuid()).unwrap_or(true),
                                ),
                            );
                        }
                    };
                    if target.is_nil() {
                        f(&self.project_hierarchy);
                    } else if let Some(e) = self.project_hierarchy.get(&target.into()) {
                        f(e.0);
                    }
                }
                ContextMenuAction::RenameElements(uuid) => 'a: {
                    let targets = get_multiple_targets(uuid);
                    let f = |e: &HierarchyNode| match e {
                        HierarchyNode::Folder(_, name, _) => name.to_string(),
                        HierarchyNode::Diagram(uuid, c) => (*c.read().view_name(uuid)).to_string(),
                        HierarchyNode::Resource(view_uuid) => self
                            .drawing_context
                            .raw_resources
                            .get(view_uuid)
                            .map(|e| e.0.clone())
                            .unwrap(),
                    };
                    let original_name = if let EntityUuid::Folder(uuid) = uuid
                        && uuid.is_nil()
                    {
                        f(&self.project_hierarchy)
                    } else if let Some(e) = self.project_hierarchy.get(&uuid) {
                        f(e.0)
                    } else {
                        break 'a;
                    };

                    struct ViewRenameModal {
                        first_frame: bool,
                        targets: HashSet<EntityUuid>,
                        name_buffer: String,
                    }

                    impl CustomModal for ViewRenameModal {
                        fn show(
                            &mut self,
                            gdc: &mut GlobalDrawingContext,
                            ui: &mut egui::Ui,
                            commands: &mut Vec<ProjectCommand>,
                        ) -> CustomModalResult {
                            fn validate_filename(name: &str) -> Option<&'static str> {
                                if name.is_empty() {
                                    return Some("A filename is required.");
                                }

                                if name == "." || name == ".." {
                                    return Some("'.' and '..' are reserved names.");
                                }

                                if name.ends_with(' ') || name.ends_with('.') {
                                    return Some("A filename cannot end with a space or period.");
                                }

                                if name.chars().any(|c| {
                                    matches!(
                                        c,
                                        '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                                    )
                                }) {
                                    return Some(
                                        "The characters < > : \" / \\ | ? * are not allowed.",
                                    );
                                }

                                let stem = std::path::Path::new(name)
                                    .file_stem()
                                    .and_then(|e| e.to_str())
                                    .unwrap_or(name);

                                if matches!(
                                    stem.to_ascii_uppercase().as_str(),
                                    "CON"
                                        | "PRN"
                                        | "AUX"
                                        | "NUL"
                                        | "COM1"
                                        | "COM2"
                                        | "COM3"
                                        | "COM4"
                                        | "COM5"
                                        | "COM6"
                                        | "COM7"
                                        | "COM8"
                                        | "COM9"
                                        | "LPT1"
                                        | "LPT2"
                                        | "LPT3"
                                        | "LPT4"
                                        | "LPT5"
                                        | "LPT6"
                                        | "LPT7"
                                        | "LPT8"
                                        | "LPT9"
                                ) {
                                    return Some("That name is reserved on Windows.");
                                }

                                None
                            }

                            ui.label(gdc.translate_0("nh-tab-projecthierarchy-newname"));
                            let r = ui.text_edit_singleline(&mut self.name_buffer);
                            if self.first_frame {
                                r.request_focus();
                                self.first_frame = false;
                            }

                            let validation = validate_filename(&self.name_buffer);
                            if let Some(error) = validation {
                                ui.label(egui::RichText::new(error).color(egui::Color32::RED));
                            } else {
                                ui.label(
                                    egui::RichText::new(
                                        "Allowed: letters, numbers, spaces, -, _, and .",
                                    )
                                    .color(egui::Color32::GRAY),
                                );
                            }

                            let mut result = CustomModalResult::KeepOpen;
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(
                                        validation.is_none(),
                                        egui::Button::new(gdc.translate_0("nh-generic-ok")),
                                    )
                                    .clicked()
                                {
                                    commands.push(ProjectCommand::RenameProjectElements {
                                        targets: self.targets.clone(),
                                        new_name: self.name_buffer.clone(),
                                    });
                                    result = CustomModalResult::CloseUnmodified;
                                }
                                if ui.button(gdc.translate_0("nh-generic-cancel")).clicked() {
                                    result = CustomModalResult::CloseUnmodified;
                                }
                            });

                            result
                        }
                    }

                    self.custom_modal = Some(Box::new(ViewRenameModal {
                        first_frame: true,
                        targets,
                        name_buffer: original_name,
                    }));
                }
                ContextMenuAction::DeleteElements(target) => {
                    let targets = get_multiple_targets(target);
                    let mut total_elements = HashSet::new();
                    collect_implied_nodes(&self.project_hierarchy, &targets, &mut total_elements);

                    self.confirm_modal_reason = Some(ProjectCommand::DeleteProjectElements {
                        targets,
                        total_elements: total_elements.len(),
                    });
                }
            }
        }

        self.unprocessed_commands.extend(fallback_menu_commands);
        self.unprocessed_commands.extend(node_menu_commands);
        self.unprocessed_commands.extend(actions_commands);
    }

    fn show_model_hierarchy(&mut self, ui: &mut egui::Ui) {
        let Some(last_focused_diagram) = &self.last_focused_diagram else {
            return;
        };
        let Some(lfc) = self.diagram_controllers.get(last_focused_diagram) else {
            return;
        };
        lfc.write().show_model_hierarchy(
            last_focused_diagram,
            &self.drawing_context,
            ui,
            &mut self.unprocessed_commands,
            &mut self.affected_models,
        );
    }

    fn show_search(&mut self, ui: &mut egui::Ui) {
        //compile_error!("TODO: Translate");
        if ui
            .add_sized(
                [ui.available_width(), 20.0],
                egui::TextEdit::singleline(&mut self.search_query).return_key(None),
            )
            .changed()
        {
            if self.search_query.is_empty() {
                self.model_search_results = Default::default();
                self.resource_search_results = Default::default();
                return;
            }

            match crate::common::search::parser::parse(&self.search_query) {
                Err(e) => {
                    self.search_error = format!(
                        "{e}\n\nHint:\nExpr := \"[^\"]*\"i? | ( Expr )\n\t\t\t| NOT Expr | Expr OR Expr | Expr AND? Expr"
                    );
                }
                Ok(r) => {
                    self.search_error.clear();

                    // Search models
                    let mut acc = crate::common::search::ModelSearcher::new(&r);

                    let mut searched_controllers = HashSet::new();
                    for e in &self.diagram_controllers {
                        let r = e.1.read();
                        if !searched_controllers.contains(&*r.uuid()) {
                            r.full_text_search(&mut acc);
                            searched_controllers.insert(*r.uuid());
                        }
                    }

                    self.model_search_results = acc.results();

                    // Search resources
                    let mut acc = crate::common::search::ResourceSearcher::new(&r);

                    for e in &self.drawing_context.raw_resources {
                        if let Ok(as_str) = str::from_utf8(&e.1.1) {
                            acc.check_resource(*e.0, as_str);
                        }
                    }

                    self.resource_search_results = acc.results();
                }
            }
        }

        if !self.search_error.is_empty() {
            ui.colored_label(egui::Color32::RED, &self.search_error);
        }

        egui_ltreeview::TreeView::new(egui::Id::unique("search results")).show(ui, |builder| {
            self.model_search_results.show(
                builder,
                &self.drawing_context,
                &self.last_focused_diagram,
                &self.diagram_controllers,
                &mut self.unprocessed_commands,
            );
            self.resource_search_results.show(
                builder,
                &self.drawing_context,
                &mut self.unprocessed_commands,
            );
        });
    }

    fn show_toolbar(&self, ui: &mut egui::Ui) {
        let Some(last_focused_diagram) = &self.last_focused_diagram else {
            return;
        };
        let Some(c) = self.diagram_controllers.get(last_focused_diagram) else {
            return;
        };
        let ctype = c.read().controller_type();
        let Some(s) = self.diagram_settings.get(ctype) else {
            return;
        };
        c.write().show_toolbar(
            last_focused_diagram,
            &self.drawing_context,
            s.0.as_ref(),
            ui,
        );
    }

    fn show_clipboard_history(&mut self, ui: &mut egui::Ui) {
        let button_height = self.clipboard_history_item_height as f32;
        if self.clipboard_empty {
            ui.add_enabled_ui(false, |ui| {
                let size = (ui.available_width(), button_height);
                let _ = ui.add_sized(size, egui::Button::new("[clipboard is empty]"));
            });
        }
        let mut selected_clipboard = None;
        for (idx, e) in self.clipboards.iter().rev().enumerate() {
            ui.add_enabled_ui(idx != 0 || self.clipboard_empty, |ui| {
                let Some(s) = self.diagram_settings.get(&e.0) else {
                    return;
                };

                let view_name = self
                    .diagram_controllers
                    .get(&e.1)
                    .map(|c| c.read().view_name(&e.1));
                let size = (ui.available_width(), button_height);
                let resp = ui.add_sized(
                    size,
                    egui::Button::new(format!(
                        "{} elements\nfrom: {}",
                        e.2,
                        view_name
                            .as_ref()
                            .map(|e| &**e)
                            .unwrap_or("unknown diagram"),
                    )),
                );

                s.3(
                    ui,
                    egui::Rect::from_min_size(resp.rect.min, egui::Vec2::splat(button_height)),
                    &self.drawing_context,
                    s.0.as_ref(),
                    &*e.3,
                );

                if resp.clicked() {
                    selected_clipboard = Some(idx);
                }
            });
        }
        if let Some(idx) = selected_clipboard {
            let clipboard = self.clipboards.remove(self.clipboards.len() - idx - 1);
            self.clipboards.push(clipboard);
            self.clipboard_empty = false;
        }
    }

    fn show_properties(&mut self, ui: &mut egui::Ui) {
        let Some(last_focused_diagram) = &self.last_focused_diagram else {
            return;
        };
        let Some(c) = self.diagram_controllers.get(last_focused_diagram) else {
            return;
        };

        if let Some(m) = c.write().show_properties(
            last_focused_diagram,
            &self.drawing_context,
            ui,
            &mut self.affected_models,
        ) {
            self.custom_modal = Some(m);
        }
    }

    fn show_project_settings(&mut self, ui: &mut egui::Ui) {
        let mut anything_changed = false;
        ui.heading(self.drawing_context.translate_0("nh-tab-projectsettings"));

        egui::CollapsingHeader::new(
            self.drawing_context
                .translate_0("nh-tab-projectsettings-general"),
        )
        .id_salt("General")
        .default_open(true)
        .show(ui, |ui| {
            if ui
                .labeled_text_edit_singleline(
                    self.drawing_context
                        .translate_0("nh-tab-projectsettings-general-projectname"),
                    &mut self.project_meta.name,
                )
                .changed()
            {
                if let HierarchyNode::Folder(_, s, _) = &mut self.project_hierarchy {
                    *s = self.project_meta.name.clone().into();
                }
                anything_changed = true;
            }

            anything_changed |= ui
                .labeled_text_edit_singleline(
                    self.drawing_context
                        .translate_0("nh-tab-projectsettings-general-projectversion"),
                    &mut self.project_meta.version,
                )
                .changed();

            anything_changed |= ui
                .labeled_text_edit_multiline(
                    self.drawing_context
                        .translate_0("nh-tab-projectsettings-general-projectdescription"),
                    &mut self.project_meta.description,
                )
                .changed();

            anything_changed |= ui
                .labeled_text_edit_multiline(
                    self.drawing_context
                        .translate_0("nh-tab-projectsettings-general-projectauthor"),
                    &mut self.project_meta.author,
                )
                .changed();
        });

        egui::CollapsingHeader::new(
            self.drawing_context
                .translate_0("nh-tab-projectsettings-globalcolors"),
        )
        .id_salt("Global Colors")
        .show(ui, |ui| {
            macro_rules! gc {
                () => {
                    self.drawing_context.global_colors
                };
            }

            ui.columns(2, |columns| {
                enum ColorCommand {
                    AddFolder {
                        name: String,
                        into: uuid::Uuid,
                    },
                    AddColor {
                        name: String,
                        color: egui::Color32,
                        into: uuid::Uuid,
                    },
                    Delete(uuid::Uuid),
                }
                let mut cmd = None;
                let (_, actions) = egui_ltreeview::TreeView::new(
                    columns[0].make_persistent_id("global colors treeview"),
                )
                .allow_multi_selection(false)
                .show(&mut columns[0], |builder| {
                    fn h(
                        e: &ColorHierarchyNode,
                        gdc: &GlobalDrawingContext,
                        builder: &mut egui_ltreeview::TreeViewBuilder<'_, uuid::Uuid>,
                        cmd: &mut Option<ColorCommand>,
                    ) {
                        match e {
                            ColorHierarchyNode::Folder(uuid, color_hierarchy_nodes) => {
                                if let Some(name) = gdc.global_colors.folders.get(uuid) {
                                    let node = egui_ltreeview::NodeBuilder::dir(*uuid)
                                        .label(name)
                                        .context_menu(|ui| {
                                            if ui
                                                .button(gdc.translate_0(
                                                    "nh-tab-projectsettings-globalcolors-addfolder",
                                                ))
                                                .clicked()
                                            {
                                                *cmd = Some(ColorCommand::AddFolder {
                                                    name: "New Folder".to_owned(),
                                                    into: *uuid,
                                                });
                                            }
                                            if ui
                                                .button(gdc.translate_0(
                                                    "nh-tab-projectsettings-globalcolors-addcolor",
                                                ))
                                                .clicked()
                                            {
                                                *cmd = Some(ColorCommand::AddColor {
                                                    name: "New Color".to_owned(),
                                                    color: egui::Color32::WHITE,
                                                    into: *uuid,
                                                });
                                            }
                                            if ui
                                                .button(gdc.translate_0(
                                                    "nh-tab-projectsettings-globalcolors-delete",
                                                ))
                                                .clicked()
                                            {
                                                *cmd = Some(ColorCommand::Delete(*uuid));
                                            }
                                        });
                                    builder.node(node);

                                    for e in color_hierarchy_nodes {
                                        h(e, gdc, builder, cmd);
                                    }

                                    builder.close_dir();
                                }
                            }
                            ColorHierarchyNode::Color(uuid) => {
                                if let Some(v) = gdc.global_colors.colors.get(uuid) {
                                    let node = egui_ltreeview::NodeBuilder::leaf(*uuid)
                                        .label_ui(|ui| {
                                            let (r, p) = ui.allocate_painter(
                                                egui::Vec2::splat(15.0),
                                                egui::Sense::empty(),
                                            );
                                            p.rect(
                                                r.rect,
                                                egui::CornerRadius::ZERO,
                                                v.1,
                                                egui::Stroke::new(0.0, egui::Color32::TRANSPARENT),
                                                egui::StrokeKind::Middle,
                                            );
                                            ui.label(&v.0);
                                        })
                                        .context_menu(|ui| {
                                            if ui
                                                .button(gdc.translate_0(
                                                    "nh-tab-projectsettings-globalcolors-addfolder",
                                                ))
                                                .clicked()
                                            {
                                                *cmd = Some(ColorCommand::AddFolder {
                                                    name: "New Folder".to_owned(),
                                                    into: uuid::Uuid::nil(),
                                                });
                                            }
                                            if ui
                                                .button(gdc.translate_0(
                                                    "nh-tab-projectsettings-globalcolors-addcolor",
                                                ))
                                                .clicked()
                                            {
                                                *cmd = Some(ColorCommand::AddColor {
                                                    name: "New Color".to_owned(),
                                                    color: egui::Color32::WHITE,
                                                    into: uuid::Uuid::nil(),
                                                });
                                            }
                                            if ui
                                                .button(gdc.translate_0(
                                                    "nh-tab-projectsettings-globalcolors-duplicate",
                                                ))
                                                .clicked()
                                            {
                                                *cmd = Some(ColorCommand::AddColor {
                                                    name: v.0.clone(),
                                                    color: v.1,
                                                    into: uuid::Uuid::nil(),
                                                });
                                            }
                                            if ui
                                                .button(gdc.translate_0(
                                                    "nh-tab-projectsettings-globalcolors-delete",
                                                ))
                                                .clicked()
                                            {
                                                *cmd = Some(ColorCommand::Delete(*uuid));
                                            }
                                        });
                                    builder.node(node);
                                }
                            }
                        }
                    }
                    h(
                        &gc!().colors_hierarchy,
                        &self.drawing_context,
                        builder,
                        &mut cmd,
                    );
                });
                for e in actions {
                    match e {
                        egui_ltreeview::Action::SetSelected(items) => {
                            self.selected_global_color =
                                items.iter().find(|e| !e.is_nil()).cloned();
                        }
                        egui_ltreeview::Action::Move(drag_and_drop) => {
                            for src in drag_and_drop.source {
                                let Some(node) = gc!().colors_hierarchy.remove(&src) else {
                                    continue;
                                };
                                let _ = gc!().colors_hierarchy.insert(
                                    &drag_and_drop.target,
                                    drag_and_drop.position,
                                    node,
                                );
                            }
                            anything_changed = true;
                        }
                        egui_ltreeview::Action::Activate(_)
                        | egui_ltreeview::Action::Drag(_)
                        | egui_ltreeview::Action::DragExternal(_)
                        | egui_ltreeview::Action::MoveExternal(_)
                        | egui_ltreeview::Action::DirOpened(_)
                        | egui_ltreeview::Action::DirClosed(_) => {}
                    }
                }

                if let Some(k) = &self.selected_global_color {
                    let name_string = self
                        .drawing_context
                        .translate_0("nh-tab-projectsettings-globalcolors-name")
                        .to_string();
                    let color_string = self
                        .drawing_context
                        .translate_0("nh-tab-projectsettings-globalcolors-color")
                        .to_string();
                    let delete_string = self
                        .drawing_context
                        .translate_0("nh-tab-projectsettings-globalcolors-delete")
                        .to_string();
                    if let Some(v) = gc!().colors.get_mut(k) {
                        anything_changed |= columns[1]
                            .labeled_text_edit_singleline(name_string, &mut v.0)
                            .changed();

                        columns[1].label(color_string);
                        anything_changed |= egui::widgets::color_picker::color_edit_button_srgba(
                            &mut columns[1],
                            &mut v.1,
                            egui::widgets::color_picker::Alpha::OnlyBlend,
                        )
                        .changed();

                        columns[1].separator();
                        if columns[1].button(delete_string).clicked() {
                            cmd = Some(ColorCommand::Delete(*k));
                        }
                    } else if let Some(v) = gc!().folders.get_mut(k) {
                        anything_changed |= columns[1]
                            .labeled_text_edit_singleline(name_string, v)
                            .changed();

                        columns[1].separator();
                        if columns[1].button(delete_string).clicked() {
                            cmd = Some(ColorCommand::Delete(*k));
                        }
                    }
                }

                match cmd {
                    Some(ColorCommand::AddFolder { name, into }) => {
                        let new_uuid = uuid::Uuid::now_v7();
                        let _ = gc!().colors_hierarchy.insert(
                            &into,
                            egui_ltreeview::DirPosition::Last,
                            common::controller::ColorHierarchyNode::Folder(new_uuid, Vec::new()),
                        );
                        gc!().folders.insert(new_uuid, name);
                        anything_changed = true;
                    }
                    Some(ColorCommand::AddColor { name, color, into }) => {
                        let new_uuid = uuid::Uuid::now_v7();
                        let _ = gc!().colors_hierarchy.insert(
                            &into,
                            egui_ltreeview::DirPosition::Last,
                            common::controller::ColorHierarchyNode::Color(new_uuid),
                        );
                        gc!().colors.insert(new_uuid, (name, color));
                        anything_changed = true;
                    }
                    Some(ColorCommand::Delete(uuid)) => {
                        gc!().colors.remove(&uuid);
                        gc!().colors_hierarchy.remove(&uuid);
                        self.selected_global_color =
                            self.selected_global_color.filter(|e| *e != uuid);
                        anything_changed = true;
                    }
                    None => {}
                }
            });
        });

        if anything_changed {
            self.set_has_unsaved_changes(true);
        }
    }

    fn show_outline(&mut self, ui: &mut egui::Ui) {
        let Some(last_focused_diagram) = &self.last_focused_diagram else {
            return;
        };
        let Some(c) = self.diagram_controllers.get(last_focused_diagram) else {
            return;
        };
        let mut c = c.write();
        let ctype = c.controller_type();
        let Some(s) = self.diagram_settings.get(ctype) else {
            return;
        };
        let outline_rect = ui.content_rect();

        c.show_outline(
            last_focused_diagram,
            &self.drawing_context,
            s.0.as_ref(),
            ui,
        );

        let shade_color = self.shades_profiles[self.selected_shades_profile].get(ctype);
        ui.painter().rect(
            outline_rect,
            egui::CornerRadius::ZERO,
            shade_color,
            egui::Stroke::NONE,
            egui::StrokeKind::Middle,
        );
    }

    fn show_newdiagram_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading(self.drawing_context.translate_0("nh-project-addnewdiagram"));

        ui.columns(2, |columns| {
            let (_, actions) = egui_ltreeview::TreeView::new(
                columns[0].make_persistent_id("new diagram modal hierarchy"),
            )
            .allow_drag_and_drop(false)
            .allow_multi_selection(false)
            .show(&mut columns[0], |builder| {
                fn h<'a, 'ui>(
                    e: &'a DiagramTypeHierarchyNode,
                    builder: &mut egui_ltreeview::TreeViewBuilder<'ui, usize>,
                ) {
                    match e {
                        DiagramTypeHierarchyNode::Folder(id, name, children) => {
                            builder.dir(*id, name);

                            for e in children {
                                h(e, builder);
                            }

                            builder.close_dir();
                        }
                        DiagramTypeHierarchyNode::DiagramType(id, _dtype, dname) => {
                            builder.leaf(*id, dname);
                        }
                    }
                }
                let DiagramTypeHierarchyNode::Folder(.., children) = &self.diagram_type_hierarchy
                else {
                    return;
                };
                for e in children {
                    h(e, builder);
                }
            });
            for e in actions {
                if let egui_ltreeview::Action::SetSelected(items) = e {
                    self.new_diagram_selected_kind = items.first().map_or(0, |e| *e);
                    self.new_diagram_name = self.new_diagram_name();
                }
            }

            columns[1].vertical(|ui| {
                if let Some((_dt, dd)) = self.new_diagram_data.get(&self.new_diagram_selected_kind)
                {
                    ui.label(dd.description);
                    ui.separator();

                    for (idx, e) in dd.constructors.iter().enumerate() {
                        if ui
                            .radio_value(&mut self.new_diagram_selected_constructor, idx, e.0)
                            .changed()
                        {
                            self.new_diagram_name = self.new_diagram_name();
                        }
                    }
                    ui.separator();

                    ui.labeled_text_edit_singleline(
                        self.drawing_context.translate_0("nh-tab-newdiagram-name"),
                        &mut self.new_diagram_name,
                    );
                    ui.label(
                        self.drawing_context
                            .translate_0("nh-tab-newdiagram-targetfolder"),
                    );
                    if let HierarchyNode::Folder(_, name, _) = self
                        .project_hierarchy
                        .get(&self.new_diagram_target_folder.into())
                        .map(|e| e.0)
                        .unwrap_or(&self.project_hierarchy)
                    {
                        fn pop(s: &mut String, n: usize) {
                            for _ in 0..n {
                                s.pop();
                            }
                        }

                        let mut folder_count: usize = 0;
                        self.project_hierarchy.for_each(&mut |e| {
                            if matches!(e, HierarchyNode::Folder(..)) {
                                folder_count += 1;
                            }
                        });
                        egui::ComboBox::from_id_salt(("newdiagram targetfolder", folder_count))
                            .selected_text(&**name)
                            .show_ui(ui, |ui| {
                                fn h(
                                    ui: &mut egui::Ui,
                                    prefix: &mut String,
                                    is_root: bool,
                                    is_last: bool,
                                    e: &HierarchyNode,
                                    t: &mut FolderUuid,
                                ) {
                                    if let HierarchyNode::Folder(view_uuid, name, children) = e {
                                        ui.selectable_value(
                                            t,
                                            *view_uuid,
                                            if is_root {
                                                format!("{}", name)
                                            } else {
                                                let branch = if is_last { "`-- " } else { "|-- " };
                                                format!("{}{}{}", prefix, branch, name)
                                            },
                                        );

                                        if !is_root {
                                            if is_last {
                                                prefix.push_str("    ");
                                            } else {
                                                prefix.push_str("|   ");
                                            }
                                        }

                                        let mut iter = children
                                            .iter()
                                            .filter(|e| matches!(e, HierarchyNode::Folder(..)))
                                            .peekable();
                                        while let Some(e) = iter.next() {
                                            h(ui, prefix, false, iter.peek().is_none(), e, t);
                                        }

                                        pop(prefix, 4);
                                    }
                                }

                                let mut prefix = String::new();

                                h(
                                    ui,
                                    &mut prefix,
                                    true,
                                    true,
                                    &self.project_hierarchy,
                                    &mut self.new_diagram_target_folder,
                                );
                            });
                    }
                    ui.separator();

                    ui.horizontal(|ui| {
                        let enable = self.new_diagram_selected_constructor < dd.constructors.len();
                        if ui
                            .add_enabled(
                                enable,
                                egui::Button::new(
                                    self.drawing_context.translate_0("nh-tab-newdiagram-open"),
                                ),
                            )
                            .clicked()
                        {
                            let (uuid, c) = dd.constructors[self.new_diagram_selected_constructor]
                                .2(
                                &self.new_diagram_name
                            );
                            self.unprocessed_commands
                                .push(ProjectCommand::SetNewDiagramNumber(self.new_diagram_no + 1));
                            self.unprocessed_commands
                                .push(ProjectCommand::AddNewDiagram {
                                    parent: self.new_diagram_target_folder,
                                    view_uuid: uuid,
                                    diagram: c,
                                });
                            self.unprocessed_commands
                                .push(ProjectCommand::OpenAndFocusTab(
                                    NhTab::Diagram { uuid },
                                    None,
                                ));
                        }
                        if ui
                            .add_enabled(
                                enable,
                                egui::Button::new(
                                    self.drawing_context
                                        .translate_0("nh-tab-newdiagram-background"),
                                ),
                            )
                            .clicked()
                        {
                            let (uuid, c) = dd.constructors[self.new_diagram_selected_constructor]
                                .2(
                                &self.new_diagram_name
                            );
                            self.unprocessed_commands
                                .push(ProjectCommand::SetNewDiagramNumber(self.new_diagram_no + 1));
                            self.unprocessed_commands
                                .push(ProjectCommand::AddNewDiagram {
                                    parent: self.new_diagram_target_folder,
                                    view_uuid: uuid,
                                    diagram: c,
                                });
                        }
                    });
                }
            });
        });
    }

    fn show_settings_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading(self.drawing_context.translate_0("nh-tab-settings"));

        let visuals_response = egui::CollapsingHeader::new("Visuals")
            .default_open(true)
            .show(ui, |ui| {
                if ui.button("Switch light/dark theme").clicked() {
                    let (new_theme, new_visuals) = match ui.ctx().theme() {
                        egui::Theme::Light => (egui::Theme::Dark, egui::Visuals::dark()),
                        egui::Theme::Dark => (egui::Theme::Light, egui::Visuals::light()),
                    };
                    ui.ctx().set_theme(new_theme);
                    ui.ctx().set_visuals(new_visuals);
                    self.style = Some(Style::from_egui(&ui.ctx().global_style()));
                }

                ui.label("UI Scale");
                egui::ComboBox::from_id_salt("zoom_factor")
                    .selected_text(self.zoom_factor.to_string())
                    .show_ui(ui, |ui| {
                        for e in [1.0, 1.25, 1.5, 1.75, 2.0, 4.0, 8.0] {
                            ui.selectable_value(&mut self.zoom_factor, e, e.to_string());
                        }
                    });

                ui.collapsing("Advanced", |ui| {
                    ui.collapsing("DockArea Options", |ui| {
                        ui.checkbox(&mut self.show_close_buttons, "Show close buttons");
                        ui.checkbox(&mut self.show_add_buttons, "Show add buttons");
                        ui.checkbox(&mut self.draggable_tabs, "Draggable tabs");
                        ui.checkbox(&mut self.show_tab_name_on_hover, "Show tab name on hover");
                        ui.checkbox(&mut self.show_window_close, "Show close button on windows");
                        ui.checkbox(
                            &mut self.show_window_collapse,
                            "Show collaspse button on windows",
                        );
                        egui::ComboBox::new("cbox:allowed_splits", "Split direction(s)")
                            .selected_text(format!("{:?}", self.allowed_splits))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.allowed_splits, AllowedSplits::All, "All");
                                ui.selectable_value(
                                    &mut self.allowed_splits,
                                    AllowedSplits::LeftRightOnly,
                                    "LeftRightOnly",
                                );
                                ui.selectable_value(
                                    &mut self.allowed_splits,
                                    AllowedSplits::TopBottomOnly,
                                    "TopBottomOnly",
                                );
                                ui.selectable_value(&mut self.allowed_splits, AllowedSplits::None, "None");
                            });
                    });

                    let style = self.style.as_mut().unwrap();

                    ui.collapsing("Border", |ui| {
                        egui::Grid::new("border").show(ui, |ui| {
                            ui.label("Width:");
                            ui.add(Slider::new(
                                &mut style.main_surface_border_stroke.width,
                                1.0..=50.0,
                            ));
                            ui.end_row();

                            ui.label("Color:");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.main_surface_border_stroke.color,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();

                            ui.label("Rounding:");
                            corner_radius_ui(ui, &mut style.main_surface_border_rounding);
                            ui.end_row();
                        });
                    });

                    ui.collapsing("Separator", |ui| {
                        egui::Grid::new("separator").show(ui, |ui| {
                            ui.label("Width:");
                            ui.add(Slider::new(&mut style.separator.width, 1.0..=50.0));
                            ui.end_row();

                            ui.label("Extra Interact Width:");
                            ui.add(Slider::new(
                                &mut style.separator.extra_interact_width,
                                0.0..=50.0,
                            ));
                            ui.end_row();

                            ui.label("Offset limit:");
                            ui.add(Slider::new(&mut style.separator.extra, 1.0..=300.0));
                            ui.end_row();

                            ui.label("Idle color:");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.separator.color_idle,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();

                            ui.label("Hovered color:");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.separator.color_hovered,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();

                            ui.label("Dragged color:");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.separator.color_dragged,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();
                        });
                    });

                    ui.collapsing("Tabs", |ui| {
                        ui.separator();

                        ui.checkbox(&mut style.tab_bar.fill_tab_bar, "Expand tabs");
                        ui.checkbox(
                            &mut style.tab_bar.show_scroll_bar_on_overflow,
                            "Show scroll bar on tab overflow",
                        );
                        ui.checkbox(
                            &mut style.tab.hline_below_active_tab_name,
                            "Show a line below the active tab name",
                        );
                        ui.horizontal(|ui| {
                            ui.add(Slider::new(&mut style.tab_bar.height, 20.0..=50.0));
                            ui.label("Tab bar height");
                        });

                        egui::ComboBox::new("add_button_align", "Add button align")
                            .selected_text(format!("{:?}", style.buttons.add_tab_align))
                            .show_ui(ui, |ui| {
                                for align in [egui_dock::TabAddAlign::Left, egui_dock::TabAddAlign::Right] {
                                    ui.selectable_value(
                                        &mut style.buttons.add_tab_align,
                                        align,
                                        format!("{:?}", align),
                                    );
                                }
                            });

                        ui.separator();

                        fn tab_style_editor_ui(ui: &mut egui::Ui, tab_style: &mut egui_dock::TabInteractionStyle) {
                            ui.separator();

                            ui.label("Rounding");
                            labeled_widget!(
                                ui,
                                Slider::new(&mut tab_style.corner_radius.nw, 0..=15),
                                "North-West"
                            );
                            labeled_widget!(
                                ui,
                                Slider::new(&mut tab_style.corner_radius.ne, 0..=15),
                                "North-East"
                            );
                            labeled_widget!(
                                ui,
                                Slider::new(&mut tab_style.corner_radius.sw, 0..=15),
                                "South-West"
                            );
                            labeled_widget!(
                                ui,
                                Slider::new(&mut tab_style.corner_radius.se, 0..=15),
                                "South-East"
                            );

                            ui.separator();

                            egui::Grid::new("tabs_colors").show(ui, |ui| {
                                ui.label("Title text color:");
                                egui::color_picker::color_edit_button_srgba(
                                    ui,
                                    &mut tab_style.text_color,
                                    egui::color_picker::Alpha::OnlyBlend,
                                );
                                ui.end_row();

                                ui.label("Outline color:")
                                    .on_hover_text("The outline around the active tab name.");
                                egui::color_picker::color_edit_button_srgba(
                                    ui,
                                    &mut tab_style.outline_color,
                                    egui::color_picker::Alpha::OnlyBlend,
                                );
                                ui.end_row();

                                ui.label("Background color:");
                                egui::color_picker::color_edit_button_srgba(
                                    ui,
                                    &mut tab_style.bg_fill,
                                    egui::color_picker::Alpha::OnlyBlend,
                                );
                                ui.end_row();
                            });
                        }

                        ui.collapsing("Active", |ui| {
                            tab_style_editor_ui(ui, &mut style.tab.active);
                        });

                        ui.collapsing("Inactive", |ui| {
                            tab_style_editor_ui(ui, &mut style.tab.inactive);
                        });

                        ui.collapsing("Focused", |ui| {
                            tab_style_editor_ui(ui, &mut style.tab.focused);
                        });

                        ui.collapsing("Hovered", |ui| {
                            tab_style_editor_ui(ui, &mut style.tab.hovered);
                        });

                        ui.separator();

                        egui::Grid::new("tabs_colors").show(ui, |ui| {
                            ui.label("Close button color unfocused:");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.buttons.close_tab_color,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();

                            ui.label("Close button color focused:");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.buttons.close_tab_active_color,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();

                            ui.label("Close button background color:");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.buttons.close_tab_bg_fill,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();

                            ui.label("Bar background color:");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.tab_bar.bg_fill,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();

                            ui.label("Horizontal line color:").on_hover_text(
                                "The line separating the tab name area from the tab content area",
                            );
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.tab_bar.hline_color,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();
                        });
                    });

                    ui.collapsing("Tab body", |ui| {
                        ui.separator();

                        ui.label("Rounding");
                        corner_radius_ui(ui, &mut style.tab.tab_body.corner_radius);

                        ui.label("Stroke width:");
                        ui.add(Slider::new(
                            &mut style.tab.tab_body.stroke.width,
                            0.0..=10.0,
                        ));
                        ui.end_row();

                        egui::Grid::new("tab_body_colors").show(ui, |ui| {
                            ui.label("Stroke color:");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.tab.tab_body.stroke.color,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();

                            ui.label("Background color:");
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut style.tab.tab_body.bg_fill,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.end_row();
                        });
                    });
                    ui.collapsing("Overlay", |ui| {
                        let selected_text = match style.overlay.overlay_type {
                            egui_dock::OverlayType::HighlightedAreas => "Highlighted Areas",
                            egui_dock::OverlayType::Widgets => "Widgets",
                        };
                        ui.label("Overlay Style:");
                        egui::ComboBox::new("overlay styles", "")
                            .selected_text(selected_text)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut style.overlay.overlay_type,
                                    egui_dock::OverlayType::HighlightedAreas,
                                    "Highlighted Areas",
                                );
                                ui.selectable_value(
                                    &mut style.overlay.overlay_type,
                                    egui_dock::OverlayType::Widgets,
                                    "Widgets",
                                );
                            });
                        ui.collapsing("Feel", |ui| {
                            labeled_widget!(
                                ui,
                                unit_slider!(&mut style.overlay.feel.center_drop_coverage, 0.0..=1.0, "%", 100.0),
                                "Center drop coverage",
                                "how big the area where dropping a tab into the center of another should be."
                            );
                            labeled_widget!(
                                ui,
                                unit_slider!(&mut style.overlay.feel.fade_hold_time, 0.0..=4.0, "s"),
                                "Fade hold time",
                                "How long faded windows should hold their fade before unfading, in seconds."
                            );
                            labeled_widget!(
                                ui,
                                unit_slider!(&mut style.overlay.feel.max_preference_time, 0.0..=4.0, "s"),
                                "Max preference time",
                                "How long the overlay may prefer to stick to a surface despite hovering over another, in seconds."
                            );
                            labeled_widget!(
                                ui,
                                unit_slider!(&mut style.overlay.feel.window_drop_coverage, 0.0..=1.0, "%", 100.0),
                                "Window drop coverage",
                                "How big the area for undocking a window should be. [is overshadowed by center drop coverage]"
                            );
                            labeled_widget!(
                                ui,
                                unit_slider!(&mut style.overlay.feel.interact_expansion, 1.0..=100.0, "ps"),
                                "Interact expansion",
                                "How much extra interaction area should be allocated for buttons on the overlay"
                            );
                        });

                        ui.collapsing("Visuals", |ui| {
                            labeled_widget!(
                                ui,
                                unit_slider!(&mut style.overlay.max_button_size, 10.0..=500.0, "ps"),
                                "Max button size",
                                "The max length of a side on a overlay button in egui points"
                            );
                            labeled_widget!(
                                ui,
                                unit_slider!(&mut style.overlay.button_spacing, 0.0..=50.0, "ps"),
                                "Button spacing",
                                "Spacing between buttons on the overlay, in egui units."
                            );
                            labeled_widget!(
                                ui,
                                unit_slider!(&mut style.overlay.surface_fade_opacity, 0.0..=1.0, "%", 100.0),
                                "Window fade opacity",
                                "how visible windows are when dragging a tab behind them."
                            );
                            labeled_widget!(
                                ui,
                                egui::Slider::new(&mut style.overlay.selection_stroke_width, 0.0..=50.0),
                                "Selection stroke width",
                                "width of a selection which uses a outline stroke instead of filled rect."
                            );
                            egui::Grid::new("overlay style preferences").show(ui, |ui| {
                                ui.label("Button color:");
                                egui::color_picker::color_edit_button_srgba(ui, &mut style.overlay.button_color, egui::color_picker::Alpha::OnlyBlend);
                                ui.end_row();

                                ui.label("Button border color:");
                                egui::color_picker::color_edit_button_srgba(ui, &mut style.overlay.button_border_stroke.color, egui::color_picker::Alpha::OnlyBlend);
                                ui.end_row();

                                ui.label("Selection color:");
                                egui::color_picker::color_edit_button_srgba(ui, &mut style.overlay.selection_color, egui::color_picker::Alpha::OnlyBlend);
                                ui.end_row();

                                ui.label("Button stroke color:");
                                egui::color_picker::color_edit_button_srgba(ui, &mut style.overlay.button_border_stroke.color, egui::color_picker::Alpha::OnlyBlend);
                                ui.end_row();

                                ui.label("Button stroke width:");
                                ui.add(Slider::new(&mut style.overlay.button_border_stroke.width, 0.0..=50.0));
                                ui.end_row();
                            });
                        });

                        ui.collapsing("Hover highlight", |ui| {
                            egui::Grid::new("leaf highlighting prefs").show(ui, |ui|{
                                ui.label("Fill color:");
                                egui::color_picker::color_edit_button_srgba(ui, &mut style.overlay.hovered_leaf_highlight.color, egui::color_picker::Alpha::OnlyBlend);
                                ui.end_row();

                                ui.label("Stroke color:");
                                egui::color_picker::color_edit_button_srgba(ui, &mut style.overlay.hovered_leaf_highlight.stroke.color, egui::color_picker::Alpha::OnlyBlend);
                                ui.end_row();

                                ui.label("Stroke width:");
                                ui.add(Slider::new(&mut style.overlay.hovered_leaf_highlight.stroke.width, 0.0..=50.0));
                                ui.end_row();

                                ui.label("Expansion:");
                                ui.add(Slider::new(&mut style.overlay.hovered_leaf_highlight.expansion, -50.0..=50.0));
                                ui.end_row();
                            });
                            ui.label("Rounding:");
                            corner_radius_ui(ui, &mut style.overlay.hovered_leaf_highlight.corner_radius);
                        });
                    });
                });
            });
        visuals_response.header_response.context_menu(|ui| {
            if ui.button("Reset 'Visuals' settings").clicked() {
                self.zoom_factor = 1.0;
                self.style = Some(Style::from_egui(&ui.global_style()));
            }
        });

        let shades_response = ui.collapsing("Diagram shades profiles", |ui| {
            for (idx, e) in self.shades_profiles.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let l = if idx == self.selected_shades_profile {
                        ui.label(format!("[{}]", e.name))
                    } else {
                        ui.label(&e.name)
                    };
                    if l.clicked() {
                        self.selected_shades_profile = idx;
                    }
                    egui::widgets::color_picker::color_edit_button_srgba(
                        ui,
                        &mut e.default_color,
                        egui::widgets::color_picker::Alpha::OnlyBlend,
                    );
                });
            }
        });
        shades_response.header_response.context_menu(|ui| {
            if ui
                .button("Reset 'Diagram shades profiles' settings")
                .clicked()
            {
                self.shades_profiles = Self::default_shades_profiles();
                self.selected_shades_profile = 0;
            }
        });

        ui.collapsing("Diagram specific settings", |ui| {
            for (ctype, ctypename) in self.diagram_type_hierarchy.iter_diagrams() {
                if let Some((ctype, (settings, _, d, _))) = self
                    .diagram_settings
                    .iter_mut()
                    .filter(|e| *e.0 == ctype)
                    .next()
                {
                    ui.collapsing(ctypename, |ui| {
                        match settings.show(&mut self.drawing_context, ui, &self.shortcut_being_set)
                        {
                            ShowSettingsResult::None => {}
                            ShowSettingsResult::SetShortcut(uuid) => {
                                self.shortcut_being_set = Some(SetShortcut::Diagram(ctype, uuid));
                            }
                            ShowSettingsResult::CancelShortcutSetting => {
                                self.shortcut_being_set = None;
                            }
                        }
                    })
                    .header_response
                    .context_menu(|ui| {
                        if ui
                            .button(format!("Reset '{}' settings", ctypename))
                            .clicked()
                        {
                            *settings = d();
                        }
                    });
                }
            }
        });

        ui.collapsing("Languages", |ui| {
            for (idx, l) in self.languages_order.iter().enumerate() {
                let text = if idx == self.selected_language {
                    format!("[{}]", l)
                } else {
                    l.to_string()
                };
                if ui
                    .add(egui::Label::new(text).sense(egui::Sense::click()))
                    .clicked()
                {
                    self.selected_language = idx;
                };
            }

            if ui
                .add_enabled(self.selected_language > 0, egui::Button::new("Up"))
                .clicked()
            {
                self.languages_order
                    .swap(self.selected_language, self.selected_language - 1);
                self.selected_language -= 1;
                self.drawing_context.fluent_bundle =
                    common::fluent::create_fluent_bundle(&self.languages_order).unwrap();
            }

            if ui
                .add_enabled(
                    self.selected_language + 1 < self.languages_order.len(),
                    egui::Button::new("Down"),
                )
                .clicked()
            {
                self.languages_order
                    .swap(self.selected_language, self.selected_language + 1);
                self.selected_language += 1;
                self.drawing_context.fluent_bundle =
                    common::fluent::create_fluent_bundle(&self.languages_order).unwrap();
            }
        });

        let keys_and_shortcuts_response = ui.collapsing("Keys and Shortcuts", |ui| {
            ui.label("Tool palette item height");
            ui.add(egui::Slider::new(
                &mut self.drawing_context.tool_palette_item_height,
                TOOL_PALETTE_MIN_HEIGHT..=TOOL_PALETTE_MAX_HEIGHT,
            ));

            ui.label("Clipboard history item height");
            ui.add(egui::Slider::new(
                &mut self.clipboard_history_item_height,
                TOOL_PALETTE_MIN_HEIGHT..=TOOL_PALETTE_MAX_HEIGHT,
            ));

            ui.label("Modifiers");

            let mut modifier_settings = self.modifier_settings;
            fn delete_kind_name(e: &Option<DeleteKind>) -> &str {
                match e {
                    None => "Ask",
                    Some(DeleteKind::DeleteView) => "Delete View",
                    Some(DeleteKind::DeleteModelIfOnlyView) => "Delete Model If Only View",
                    Some(DeleteKind::DeleteAll) => "Delete All",
                }
            }
            ui.label("Default delete action:");
            egui::ComboBox::from_id_salt("Default delete action")
                .selected_text(delete_kind_name(&modifier_settings.default_delete_kind))
                .show_ui(ui, |ui| {
                    for e in [
                        None,
                        Some(DeleteKind::DeleteView),
                        Some(DeleteKind::DeleteModelIfOnlyView),
                        Some(DeleteKind::DeleteAll),
                    ] {
                        ui.selectable_value(
                            &mut modifier_settings.default_delete_kind,
                            e,
                            delete_kind_name(&e),
                        );
                    }
                });
            fn delete_behavior_name(e: &Option<UnintendedDeleteBehavior>) -> &str {
                match e {
                    None => "Ask",
                    Some(UnintendedDeleteBehavior::Cancel) => "Cancel",
                    Some(UnintendedDeleteBehavior::CancelIfUnintendedModels) => {
                        "Cancel if unintended models would be deleted"
                    }
                    Some(UnintendedDeleteBehavior::DeleteAll) => "Delete All",
                }
            }
            ui.label("Unintended delete behavior:");
            egui::ComboBox::from_id_salt("unintended delete behavior")
                .selected_text(delete_behavior_name(
                    &modifier_settings.unintended_deletes_behavior,
                ))
                .show_ui(ui, |ui| {
                    for e in [
                        None,
                        Some(UnintendedDeleteBehavior::Cancel),
                        Some(UnintendedDeleteBehavior::CancelIfUnintendedModels),
                        Some(UnintendedDeleteBehavior::DeleteAll),
                    ] {
                        ui.selectable_value(
                            &mut modifier_settings.unintended_deletes_behavior,
                            e,
                            delete_behavior_name(&e),
                        );
                    }
                });
            ui.label("Unintended delete on cut behavior:");
            egui::ComboBox::from_id_salt("unintended delete on cut behavior")
                .selected_text(delete_behavior_name(
                    &modifier_settings.unintended_cut_deletes_behavior,
                ))
                .show_ui(ui, |ui| {
                    for e in [
                        None,
                        Some(UnintendedDeleteBehavior::Cancel),
                        Some(UnintendedDeleteBehavior::CancelIfUnintendedModels),
                        Some(UnintendedDeleteBehavior::DeleteAll),
                    ] {
                        ui.selectable_value(
                            &mut modifier_settings.unintended_cut_deletes_behavior,
                            e,
                            delete_behavior_name(&e),
                        );
                    }
                });
            egui::Grid::new("modifiers grid").show(ui, |ui| {
                ui.label("Enable");
                ui.label("Modifiers");
                ui.label("Alt");
                ui.label("Ctrl");
                ui.label("Shift");
                ui.end_row();

                fn row(ui: &mut egui::Ui, name: &str, m: &mut Option<ModifierKeys>) {
                    let mut b = m.is_some();
                    if ui.checkbox(&mut b, "").changed() {
                        *m = match b {
                            true => Some(ModifierKeys::NONE),
                            false => None,
                        };
                    }
                    ui.label(name);

                    if let Some(m) = m {
                        ui.add_enabled(true, egui::Checkbox::without_text(&mut m.alt));
                        ui.add_enabled(true, egui::Checkbox::without_text(&mut m.command));
                        ui.add_enabled(true, egui::Checkbox::without_text(&mut m.shift));
                    } else {
                        ui.add_enabled(false, egui::Checkbox::without_text(&mut false));
                        ui.add_enabled(false, egui::Checkbox::without_text(&mut false));
                        ui.add_enabled(false, egui::Checkbox::without_text(&mut false));
                    }

                    ui.end_row();
                }

                row(
                    ui,
                    "Delete View",
                    &mut modifier_settings.delete_view_modifier,
                );
                row(
                    ui,
                    "Delete Model If Only View",
                    &mut modifier_settings.delete_model_if_modifier,
                );
                row(ui, "Delete All", &mut modifier_settings.delete_all_modifier);

                row(ui, "Hold selection", &mut modifier_settings.hold_selection);
                row(
                    ui,
                    "Alternative Tool Mode",
                    &mut modifier_settings.alternative_tool_mode,
                );
            });
            self.modifier_settings = modifier_settings;
            self.modifier_settings.sort_delete_kinds();
            ui.separator();

            ui.label("Shortcuts");
            egui::Grid::new("shortcut editor grid").show(ui, |ui| {
                for (l, c) in &[
                    (
                        "Swap top languages:",
                        SimpleProjectCommand::SwapTopLanguages,
                    ),
                    (
                        "Cycle shades profiles:",
                        SimpleProjectCommand::CycleShadesProfiles,
                    ),
                    ("Save project:", SimpleProjectCommand::SaveProject),
                    ("Save project as:", SimpleProjectCommand::SaveProjectAs),
                    (
                        "Arrange - Bring to Front:",
                        DiagramCommand::ArrangeSelected(Arrangement::BringToFront).into(),
                    ),
                    (
                        "Arrange - Forward One:",
                        DiagramCommand::ArrangeSelected(Arrangement::ForwardOne).into(),
                    ),
                    (
                        "Arrange - Backward One:",
                        DiagramCommand::ArrangeSelected(Arrangement::BackwardOne).into(),
                    ),
                    (
                        "Arrange - Send to Back:",
                        DiagramCommand::ArrangeSelected(Arrangement::SendToBack).into(),
                    ),
                    ("Zoom 10 %:", DiagramCommand::AddZoomPercent(10).into()),
                    ("Zoom -10 %:", DiagramCommand::AddZoomPercent(-10).into()),
                    ("Reset Diagram Scale:", DiagramCommand::ResetScale.into()),
                    (
                        "Zoom Diagram To Fit:",
                        DiagramCommand::ZoomToFit {
                            selected_only: false,
                        }
                        .into(),
                    ),
                    (
                        "Zoom Diagram To Fit Selected:",
                        DiagramCommand::ZoomToFit {
                            selected_only: true,
                        }
                        .into(),
                    ),
                    (
                        "Reset Diagram Position:",
                        DiagramCommand::ResetPosition.into(),
                    ),
                    ("Pan Camera Left:", DiagramCommand::PanCamera(-1, 0).into()),
                    (
                        "Pan Camera Left (Faster):",
                        DiagramCommand::PanCamera(-5, 0).into(),
                    ),
                    ("Pan Camera Right:", DiagramCommand::PanCamera(1, 0).into()),
                    (
                        "Pan Camera Right (Faster):",
                        DiagramCommand::PanCamera(5, 0).into(),
                    ),
                    ("Pan Camera Up:", DiagramCommand::PanCamera(0, -1).into()),
                    (
                        "Pan Camera Up (Faster):",
                        DiagramCommand::PanCamera(0, -5).into(),
                    ),
                    ("Pan Camera Down:", DiagramCommand::PanCamera(0, 1).into()),
                    (
                        "Pan Camera Down (Faster):",
                        DiagramCommand::PanCamera(0, 5).into(),
                    ),
                ] {
                    ui.label(*l);
                    let sc = self.drawing_context.shortcuts.get(c);
                    ui.horizontal(|ui| {
                        if let Some(sc) = sc {
                            ui.label(ui.ctx().format_shortcut(sc));
                        }
                    });

                    if self
                        .shortcut_being_set
                        .as_ref()
                        .is_none_or(|e| !e.is_global(c))
                    {
                        if ui.button("Set").clicked() {
                            self.shortcut_being_set = Some(SetShortcut::Global(*c));
                        }
                    } else {
                        if ui.button("Cancel").clicked() {
                            self.shortcut_being_set = None;
                        }
                    }

                    if sc.is_some() && ui.button("Delete").clicked() {
                        self.drawing_context.shortcuts.remove(c);
                        self.sort_shortcuts();
                    }
                    ui.end_row();
                }
            });
        });
        keys_and_shortcuts_response
            .header_response
            .context_menu(|ui| {
                if ui.button("Reset 'Keys and Shortcuts' settings").clicked() {
                    self.shortcut_being_set = None;
                    self.drawing_context.tool_palette_item_height = Self::DEFAULT_TOOL_ITEM_HEIGHT;
                    self.clipboard_history_item_height = Self::DEFAULT_TOOL_ITEM_HEIGHT;
                    self.modifier_settings = Self::default_modifier_settings();
                    self.drawing_context.shortcuts = Self::default_shortcuts();
                    self.sort_shortcuts();
                }
            });
    }

    // In general it should draw first and handle input second, right?
    fn show_diagram_tab(&mut self, tab_uuid: &ViewUuid, ui: &mut egui::Ui) {
        let Some(v) = self.diagram_controllers.get(tab_uuid).cloned() else {
            return;
        };
        let mut diagram_controller = v.write();
        let ctype = diagram_controller.controller_type();
        let Some(s) = self.diagram_settings.get(ctype) else {
            return;
        };

        let input_probably_blocked =
            self.confirm_modal_reason.is_some() || self.custom_modal.is_some();
        let ui_scale = match input_probably_blocked {
            true => None,
            false => Some(self.zoom_factor),
        };
        let (mut ui_canvas, response, pos) = diagram_controller.new_ui_canvas(
            tab_uuid,
            &self.drawing_context,
            s.0.as_ref(),
            ui,
            ui_scale,
        );
        diagram_controller.draw_initialize(
            tab_uuid,
            &self.drawing_context,
            s.0.as_ref(),
            ui_canvas.as_mut(),
            true,
            true,
        );

        response.context_menu(|ui| {
            diagram_controller.show_context_menu(
                tab_uuid,
                &self.drawing_context,
                ui,
                &response,
                &mut self.unprocessed_commands,
                &mut self.affected_models,
            );
        });
        if !response.context_menu_opened() {
            diagram_controller.unset_context_menu(tab_uuid);
        }

        diagram_controller.draw_elements(
            tab_uuid,
            &self.drawing_context,
            s.0.as_ref(),
            ui_canvas.as_mut(),
            pos,
        );
        let shade_color = self.shades_profiles[self.selected_shades_profile].get(ctype);
        ui_canvas.draw_rectangle(
            egui::Rect::EVERYTHING,
            egui::CornerRadius::ZERO,
            shade_color,
            common::canvas::Stroke::NONE,
            Highlight::NONE,
        );

        diagram_controller.handle_input(
            tab_uuid,
            ui,
            &response,
            self.modifier_settings,
            s.0.as_ref(),
            &mut self.affected_models,
        );
    }

    fn show_resource_preview_tab(
        &mut self,
        uuid: &ResourceUuid,
        ui: &mut egui::Ui,
    ) -> Option<ResourceTabMode> {
        let img_data = self.drawing_context.get_image_data(uuid).unwrap();

        ui.add(
            egui::Image::from_bytes(img_data.uri.clone(), img_data.bytes.clone())
                .max_width(500.0)
                .max_height(500.0),
        );

        None
    }

    fn show_resource_edit_tab(
        &mut self,
        uuid: &ResourceUuid,
        ui: &mut egui::Ui,
    ) -> Option<ResourceTabMode> {
        let res = self.drawing_context.raw_resources.get_mut(uuid).unwrap();
        let buffer = self
            .document_buffers
            .entry(*uuid)
            .or_insert_with(|| String::from_utf8(res.1.clone()).ok());

        if buffer.is_none() {
            ui.label("This resource is probably not a valid text document. Try a lossy conversion to UTF-8?");
            if ui.button("Force to UTF-8").clicked() {
                *buffer = Some(String::from_utf8_lossy(&res.1).to_string());
            }
            if is_previewable_resource(&res.0) && ui.button("Try previewing").clicked() {
                return Some(ResourceTabMode::Preview);
            }
        }

        if let Some(buffer) = buffer
            && ui
                .add_sized(
                    ui.available_size(),
                    egui::TextEdit::multiline(buffer).code_editor(),
                )
                .changed()
        {
            res.1 = buffer.clone().into_bytes();
            if let Some(img) = self
                .drawing_context
                .image_data
                .write()
                .unwrap()
                .get_mut(uuid)
            {
                img.uri = GlobalDrawingContext::create_resource_uri(uuid, &res.0, &res.1).into();
                img.bytes = egui::load::Bytes::Shared(res.1.clone().into());
                if let Some(e) = img.texture_handle.write().unwrap().as_mut() {
                    e.1 = true;
                }
            }
            self.set_has_unsaved_changes(true);
        }

        None
    }

    fn show_custom_tab(&mut self, tab_uuid: &uuid::Uuid, ui: &mut egui::Ui) {
        let x = self.custom_tabs.get(tab_uuid).cloned().unwrap();
        let mut custom_tab = x.write().unwrap();
        custom_tab.show(&self.drawing_context, ui, &mut self.unprocessed_commands);
    }

    fn last_focused_diagram(&self) -> Option<(ViewUuid, ERef<dyn DiagramController>)> {
        self.last_focused_diagram
            .as_ref()
            .and_then(|e| self.diagram_controllers.get(e).map(|c| (*e, c.clone())))
    }
}

struct DiagramInfo {
    type_indentifier: &'static str,
    pretty_name: &'static str,
    default_settings: &'static DefaultSettingsF,
    settings_deserializer: &'static DeserializeSettingsF,
    diagram_creation_data: DiagramCreationData,
    deserializer: &'static DeserializeControllerF,
    clipboard_visualizer: &'static ShowClipboardF,
}
inventory::collect!(DiagramInfo);

enum DiagramTypeHierarchyNode {
    Folder(usize, String, Vec<DiagramTypeHierarchyNode>),
    DiagramType(usize, String, String),
}
impl DiagramTypeHierarchyNode {
    fn name(&self) -> &str {
        match self {
            DiagramTypeHierarchyNode::Folder(_id, name, _children) => name,
            DiagramTypeHierarchyNode::DiagramType(_id, _type, name) => name,
        }
    }
    fn push_diagram(
        &mut self,
        new_node_id: &mut usize,
        p: &[&str],
        e: (&'static str, &'static str),
    ) -> Result<usize, ()> {
        let DiagramTypeHierarchyNode::Folder(_, _, children) = self else {
            return Err(());
        };

        if p.is_empty() {
            let id = *new_node_id;
            children.push(Self::DiagramType(id, e.0.to_owned(), e.1.to_owned()));
            *new_node_id += 1;
            return Ok(id);
        }

        let c = if let Some(c) = children.iter_mut().find(|e| e.name() == p[0]) {
            c
        } else {
            children.push(Self::Folder(*new_node_id, p[0].to_owned(), Vec::new()));
            *new_node_id += 1;
            children.last_mut().unwrap()
        };

        c.push_diagram(new_node_id, &p[1..], e)
    }
    fn iter_diagrams(&self) -> impl Iterator<Item = (&str, &str)> {
        struct LeafIter<'a> {
            stack: Vec<&'a DiagramTypeHierarchyNode>,
        }

        impl<'a> LeafIter<'a> {
            fn new(root: &'a DiagramTypeHierarchyNode) -> Self {
                Self { stack: vec![root] }
            }
        }

        impl<'a> Iterator for LeafIter<'a> {
            type Item = (&'a str, &'a str);

            fn next(&mut self) -> Option<Self::Item> {
                while let Some(node) = self.stack.pop() {
                    match node {
                        DiagramTypeHierarchyNode::DiagramType(_id, dtype, dname) => {
                            return Some((dtype, dname));
                        }
                        DiagramTypeHierarchyNode::Folder(_id, _name, children) => {
                            for child in children.iter().rev() {
                                self.stack.push(child);
                            }
                        }
                    }
                }
                None
            }
        }

        LeafIter::new(self)
    }
}

struct NhApp {
    context: NhContext,
    tree: DockState<NhTab>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct NhStoredApp {
    zoom_factor: f32,
    shortcuts: HashMap<SimpleProjectCommand, egui::KeyboardShortcut>,
    selected_shades_profile: usize,
    shades_profiles: Vec<ShadesProfile>,

    diagram_specific_settings: HashMap<String, (toml::Value, toml::Value)>,

    tree: DockState<NhTab>,
}

impl NhApp {
    fn load_or_new(cc: &eframe::CreationContext) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);

        if let Some(value) = cc
            .storage
            .and_then(|e| eframe::get_value::<NhStoredApp>(e, eframe::APP_KEY))
        {
            return Self::new(
                value.zoom_factor,
                value.shortcuts,
                value.selected_shades_profile,
                value.shades_profiles,
                value.diagram_specific_settings,
                value.tree,
            );
        }

        let mut tree = DockState::new(vec![
            NhTab::NewDiagram,
            NhTab::Settings,
            NhTab::ProjectSettings,
        ]);
        "Undock".clone_into(&mut tree.translations.tab_context_menu.eject_button);
        let [a, b] = tree.main_surface_mut().split_left(
            NodeIndex::root(),
            0.2,
            vec![
                NhTab::ProjectHierarchy,
                NhTab::ModelHierarchy,
                NhTab::Search,
            ],
        );
        let [_, c] = tree
            .main_surface_mut()
            .split_right(a, 0.7, vec![NhTab::Properties]);
        let [_, _] = tree.main_surface_mut().split_below(
            b,
            0.7,
            vec![NhTab::Toolbar, NhTab::ClipboardHistory],
        );
        let [_, _] = tree
            .main_surface_mut()
            .split_below(c, 0.5, vec![NhTab::Outline]);

        Self::new(
            1.0,
            NhContext::default_shortcuts(),
            0,
            NhContext::default_shades_profiles(),
            HashMap::new(),
            tree,
        )
    }

    fn new(
        zoom_factor: f32,
        shortcuts: HashMap<SimpleProjectCommand, egui::KeyboardShortcut>,
        selected_shades_profile: usize,
        shades_profiles: Vec<ShadesProfile>,
        diagram_specific_settings: HashMap<String, (toml::Value, toml::Value)>,
        mut tree: DockState<NhTab>,
    ) -> Self {
        let mut diagram_infos: Vec<_> = inventory::iter::<DiagramInfo>.into_iter().collect();
        diagram_infos.sort_by_cached_key(|e| {
            format!("{}/{}", e.diagram_creation_data.directory, e.pretty_name)
        });

        let (diagram_type_hierarchy, diagram_type_creation_data) = {
            let mut diagram_type_hierarchy =
                DiagramTypeHierarchyNode::Folder(0, "".to_owned(), Vec::new());
            let mut new_node_id = 1;
            let mut diagram_type_creation_data = HashMap::new();

            for e in &diagram_infos {
                let r = diagram_type_hierarchy.push_diagram(
                    &mut new_node_id,
                    &e.diagram_creation_data
                        .directory
                        .split('/')
                        .filter(|e| !e.is_empty())
                        .collect::<Vec<_>>(),
                    (e.type_indentifier, e.pretty_name),
                );

                match r {
                    Err(err) => println!(
                        "Could not push {:?} to type hierarchy due to {:?}",
                        e.type_indentifier, err
                    ),
                    Ok(id) => {
                        diagram_type_creation_data
                            .insert(id, (e.type_indentifier, e.diagram_creation_data.clone()));
                    }
                }
            }

            (diagram_type_hierarchy, diagram_type_creation_data)
        };

        let diagram_settings = diagram_infos
            .iter()
            .map(|e| {
                let s = diagram_specific_settings.get(e.type_indentifier);
                let s1 = s
                    .and_then(|s| (e.settings_deserializer)(s.0.clone()).ok())
                    .unwrap_or_else(|| (e.default_settings)());
                let s2 = s
                    .and_then(|s| (e.settings_deserializer)(s.1.clone()).ok())
                    .unwrap_or_else(|| (e.default_settings)());

                (
                    e.type_indentifier,
                    (s1, s2, e.default_settings, e.clipboard_visualizer),
                )
            })
            .collect();

        let diagram_deserializers = diagram_infos
            .iter()
            .map(|e| (e.type_indentifier.to_owned(), e.deserializer))
            .collect();

        let languages_order = common::fluent::AVAILABLE_LANGUAGES
            .iter()
            .map(|e| e.0.clone())
            .collect();
        let fluent_bundle = common::fluent::create_fluent_bundle(&languages_order)
            .expect("Could not establish base FluentBundle");

        let mut context = NhContext {
            file_io_channel: std::sync::mpsc::channel(),
            project_path: None,
            diagram_controllers: HashMap::new(),
            project_meta: ProjectMeta {
                name: "New Project".to_owned(),
                version: "".to_owned(),
                description: "".to_owned(),
                author: "".to_owned(),
            },
            project_hierarchy_filter: "".to_owned(),
            project_hierarchy: HierarchyNode::Folder(
                FolderUuid::nil(),
                "New Project".into(),
                vec![],
            ),
            filtered_project_hierarchy: None,
            tree_view_state: TreeViewState::default(),
            diagram_deserializers,
            new_diagram_no: 1,
            document_buffers: HashMap::new(),
            clipboard_empty: true,
            clipboards: Vec::new(),
            clipboard_history_item_height: NhContext::DEFAULT_TOOL_ITEM_HEIGHT,
            custom_tabs: HashMap::new(),
            custom_modal: None,

            style: None,
            zoom_factor,
            zoom_with_keyboard: false,
            diagram_type_hierarchy,
            diagram_settings,
            shades_profiles,
            selected_shades_profile,
            selected_language: 0,
            languages_order,
            modifier_settings: NhContext::default_modifier_settings(),
            drawing_context: GlobalDrawingContext {
                global_colors: ColorBundle::new(),
                fluent_bundle,
                shortcuts,
                tool_palette_item_height: NhContext::DEFAULT_TOOL_ITEM_HEIGHT,
                model_labels: LabelProvider::new(),
                raw_resources: HashMap::new(),
                image_data: HashMap::new().into(),
            },

            new_diagram_data: diagram_type_creation_data,
            new_diagram_selected_kind: 0,
            new_diagram_selected_constructor: 0,
            new_diagram_name: String::new(),
            new_diagram_target_folder: FolderUuid::nil(),

            unprocessed_commands: Vec::new(),
            affected_models: HashSet::new(),
            should_change_title: true,
            has_unsaved_changes: false,

            shortcut_top_order: vec![],

            open_unique_tabs: tree.iter_all_tabs().map(|e| e.1.clone()).collect(),
            last_focused_diagram: None,
            svg_export_menu: None,
            confirm_modal_reason: None,
            unintended_deletes_data: None,
            shortcut_being_set: None,
            selected_global_color: None,

            search_query: "".to_owned(),
            search_error: "".to_owned(),
            model_search_results: Default::default(),
            resource_search_results: Default::default(),

            show_window_close: true,
            show_window_collapse: true,
            show_close_buttons: true,
            show_add_buttons: false,
            draggable_tabs: true,
            show_tab_name_on_hover: false,
            allowed_splits: AllowedSplits::default(),
        };
        context.sort_shortcuts();

        Self::clear_nonstatic_tabs(&mut tree);

        Self { context, tree }
    }
}

// Push to the node of the last diagram or the largest node
macro_rules! push_tab_to_best {
    ($self:expr, $tab:expr) => {
        if let Some(lfd_uuid) = &$self.context.last_focused_diagram
            && let Some(tab_path) = $self.tree.find_tab(&NhTab::Diagram { uuid: *lfd_uuid })
        {
            $self
                .tree
                .set_focused_node_and_surface(tab_path.node_path());
            $self.tree.push_to_focused_leaf($tab);
        } else {
            let mut current_largest_leaf = None;
            let mut current_max_area = None;
            for (_si, ln) in $self.tree.iter_leaves() {
                let leaf_node_area = ln.viewport.area();
                if current_max_area.is_none_or(|e| leaf_node_area > e) {
                    if let Some(tab) = ln.tabs.get(ln.active.0)
                        && let Some(tab_path) = $self.tree.find_tab(tab)
                    {
                        current_largest_leaf = Some(tab_path.node_path());
                        current_max_area = Some(leaf_node_area);
                    }
                }
            }
            if let Some(node_path) = current_largest_leaf {
                $self.tree.set_focused_node_and_surface(node_path);
            }

            $self.tree[SurfaceIndex::main()].push_to_focused_leaf($tab);
        }
    };
}

impl NhApp {
    fn switch_to_tab(&mut self, tab: &NhTab) {
        let Some(t) = self.tree.find_tab(tab) else {
            return;
        };
        let _ = self.tree.set_active_tab(t);
    }

    fn undo_immediate(&mut self) {
        let Some(e) = self.context.last_focused_diagram() else {
            return;
        };
        self.switch_to_tab(&NhTab::Diagram { uuid: e.0 });
        e.1.write().undo_immediate(
            &mut self.context.unprocessed_commands,
            &mut self.context.affected_models,
        );
        self.context.set_has_unsaved_changes(true);
    }
    fn redo_immediate(&mut self) {
        let Some(e) = self.context.last_focused_diagram() else {
            return;
        };
        self.switch_to_tab(&NhTab::Diagram { uuid: e.0 });
        e.1.write().redo_immediate(
            &mut self.context.unprocessed_commands,
            &mut self.context.affected_models,
        );
        self.context.set_has_unsaved_changes(true);
    }

    fn add_diagram(
        &mut self,
        parent: FolderUuid,
        view_uuid: ViewUuid,
        controller: ERef<dyn DiagramController>,
    ) {
        controller
            .write()
            .refresh_all_buffers(&mut self.context.drawing_context.model_labels);

        if let Err(e) = self.context.project_hierarchy.insert(
            &parent.into(),
            egui_ltreeview::DirPosition::Last,
            HierarchyNode::Diagram(view_uuid, controller.clone()),
        ) {
            let HierarchyNode::Folder(.., children) = &mut self.context.project_hierarchy else {
                unreachable!()
            };
            children.push(e);
        }
        self.context
            .diagram_controllers
            .insert(view_uuid, controller);
        self.context.filtered_project_hierarchy = None;
        self.context.set_has_unsaved_changes(true);
    }

    fn delete_elements(&mut self, targets: &HashSet<EntityUuid>) {
        // Collect all elements to be removed
        let mut all_to_delete = HashSet::new();
        collect_implied_nodes(&self.context.project_hierarchy, targets, &mut all_to_delete);
        all_to_delete.remove(&FolderUuid::nil().into());

        // Run removal code
        for t in &all_to_delete {
            match t {
                EntityUuid::Model(_) => unreachable!(),
                EntityUuid::View(t) => {
                    self.context.project_hierarchy.remove(&(*t).into());
                    self.context.diagram_controllers.remove(t);
                    self.context.last_focused_diagram.take_if(|e| e == t);
                    if let Some(snt) = self.tree.find_tab(&NhTab::Diagram { uuid: *t }) {
                        self.tree.remove_tab(snt);
                    }
                }
                EntityUuid::Controller(_) => unreachable!(),
                EntityUuid::Resource(t) => {
                    self.context.project_hierarchy.remove(&(*t).into());
                    self.context.drawing_context.raw_resources.remove(t);
                    self.tree
                        .retain_tabs(|e| !matches!(e, NhTab::Resource { uuid, .. } if uuid == t));
                }
                EntityUuid::Folder(_) => {}
            }
        }

        // Filter out deleted elements
        fn retain(e: &mut HierarchyNode, all_to_delete: &HashSet<EntityUuid>) {
            match e {
                HierarchyNode::Folder(_, _, hierarchy_nodes) => {
                    hierarchy_nodes.retain(|e| !all_to_delete.contains(&e.uuid()));
                    hierarchy_nodes
                        .iter_mut()
                        .for_each(|e| retain(e, all_to_delete));
                }
                HierarchyNode::Diagram(..) | HierarchyNode::Resource(..) => {}
            }
        }
        retain(&mut self.context.project_hierarchy, &all_to_delete);

        // Set modified flag
        if !all_to_delete.is_empty() {
            self.context.filtered_project_hierarchy = None;
            self.context.set_has_unsaved_changes(true);
        }
    }

    pub fn add_custom_tab(&mut self, uuid: uuid::Uuid, tab: Arc<RwLock<dyn CustomTab>>) {
        self.context.custom_tabs.insert(uuid, tab);

        let tab = NhTab::CustomTab { uuid };

        self.tree[SurfaceIndex::main()].push_to_focused_leaf(tab);
    }

    pub fn clear_nonstatic_tabs(tree: &mut DockState<NhTab>) {
        tree.retain_tabs(|e| e.is_persistable());
        for e in tree.iter_leaves_mut() {
            if e.1.active.0 >= e.1.tabs.len() {
                e.1.active.0 = 0;
            }
        }
    }
}

fn new_project() -> Result<(), &'static str> {
    let Ok(executable) = std::env::current_exe() else {
        return Err("Failed to get current executable");
    };

    let Ok(_child) = std::process::Command::new(executable).spawn() else {
        return Err("Failed to start process");
    };

    Ok(())
}

/// TODO: remove when egui/#5138 is fixed
pub const MIN_MENU_WIDTH: f32 = 250.0;

impl eframe::App for NhApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let zoom_factor = self.context.zoom_factor;
        let shortcuts = self.context.drawing_context.shortcuts.clone();
        let selected_shades_profile = self.context.selected_shades_profile;
        let shades_profiles = self.context.shades_profiles.clone();

        let mut diagram_specific_settings = HashMap::new();
        for (k, v) in self.context.diagram_settings.iter() {
            diagram_specific_settings.insert(
                (*k).to_owned(),
                (v.0.serialize().unwrap(), v.1.serialize().unwrap()),
            );
        }

        let tree = self.tree.filter_tabs(|e| e.is_persistable());

        let storable = NhStoredApp {
            zoom_factor,
            shortcuts,
            selected_shades_profile,
            shades_profiles,
            diagram_specific_settings,
            tree,
        };

        eframe::set_value(storage, eframe::APP_KEY, &storable);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        while let Ok(e) = self.context.file_io_channel.1.try_recv() {
            fn get_project_path(fh: &FileHandle) -> PathBuf {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    fh.path().into()
                }
                #[cfg(target_arch = "wasm32")]
                {
                    fh.file_name().into()
                }
            }
            match e {
                FileIOOperation::ProjectOpen(fh) => {
                    if let Err(e) = self.context.import_project(fh) {
                        self.context.custom_modal =
                            Some(ErrorModal::new_box(format!("Error opening: {:?}", e)))
                    }
                }
                FileIOOperation::ProjectOpenContent(fh, r) => match r {
                    Err(e) => {
                        self.context.custom_modal =
                            Some(ErrorModal::new_box(format!("Error opening: {:?}", e)))
                    }
                    Ok(mut r) => match self.context.import_project_nhp(&mut *r) {
                        Err(e) => {
                            self.context.custom_modal =
                                Some(ErrorModal::new_box(format!("Error opening: {:?}", e)))
                        }
                        Ok(_) => {
                            let file_path = get_project_path(&fh);
                            self.context.set_project_path(Some(file_path));
                            Self::clear_nonstatic_tabs(&mut self.tree);
                        }
                    },
                },
                FileIOOperation::FilesUpload(fhs) => {
                    let s = self.context.file_io_channel.0.clone();
                    execute(async move {
                        let mut data = Vec::new();
                        for e in fhs {
                            let content = e.read().await;
                            data.push((e, content));
                        }
                        let _ = s.send(FileIOOperation::FilesUploadContent(data));
                    });
                }
                FileIOOperation::FilesUploadContent(data) => {
                    for e in data {
                        self.context
                            .unprocessed_commands
                            .push(ProjectCommand::AddNewResource {
                                into: FolderUuid::nil(),
                                uuid: ResourceUuid::now_v7(),
                                name: e.0.file_name(),
                                content: e.1,
                            });
                    }
                }
                FileIOOperation::ProjectSave(fh) => {
                    let file_path = get_project_path(&fh);
                    match self.context.export_project(fh) {
                        Err(e) => {
                            self.context.custom_modal =
                                Some(ErrorModal::new_box(format!("Error exporting: {:?}", e)))
                        }
                        Ok(_) => {
                            self.context.set_project_path(Some(file_path));
                            self.context.set_has_unsaved_changes(false);
                        }
                    }
                }
                FileIOOperation::ImageExport(fh, v, c) => {
                    self.context.svg_export_menu =
                        Some((v, c, Some(fh), false, false, Highlight::NONE, 10.0, 10.0));
                }
                FileIOOperation::Error(e) => {
                    self.context.custom_modal =
                        Some(ErrorModal::new_box(format!("Error opening: {:?}", e)));
                }
            }
        }

        // Set context state
        ui.options_mut(|op| {
            op.zoom_factor = self.context.zoom_factor;
            op.zoom_with_keyboard = self.context.zoom_with_keyboard;
        });

        let mut commands = vec![];

        // Check for exit request, cancel if unsaved changes
        if ui.input(|i| i.viewport().close_requested()) && self.context.has_unsaved_changes {
            ui.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            commands.push(SimpleProjectCommand::Exit(false).into());
        }

        // Process ProjectCommands
        for c in self.context.unprocessed_commands.drain(..) {
            macro_rules! push_tab_to_cursor {
                ($self:expr, $tab:expr, $pos:expr) => {
                    if let Some(t) = $self.tree.find_tab(&$tab)
                        && let Ok(egui_dock::Node::Leaf(ln)) = &$self.tree.node(t.node_path())
                        && ln.rect.contains($pos)
                    {
                        $self.tree.set_focused_node_and_surface(t.node_path());
                        let _ = $self.tree.set_active_tab(t);
                    } else {
                        $self.tree.retain_tabs(|e| *e != $tab);
                        let mut it = $self.tree.iter_leaves();
                        while let Some((_si, ln)) = it.next() {
                            if ln.rect.contains($pos)
                                && let Some(tab) = ln.tabs.get(ln.active.0)
                                && let Some(t) = $self.tree.find_tab(tab)
                            {
                                drop(it);
                                $self.tree.set_focused_node_and_surface(t.node_path());
                                $self.tree[t.surface].push_to_focused_leaf($tab);
                                break;
                            }
                        }
                    }
                };
            }

            match c {
                ProjectCommand::OpenAndFocusTab(target_tab, pos) => {
                    if let Some(pos) = pos {
                        push_tab_to_cursor!(self, target_tab, pos);
                    } else {
                        if let Some(t) = self.tree.find_tab(&target_tab) {
                            self.tree.set_focused_node_and_surface(t.node_path());
                            let _ = self.tree.set_active_tab(t);
                        } else {
                            push_tab_to_best!(self, target_tab);
                        }
                    }
                }
                other => commands.push(other),
            }
        }

        // Set self.context.last_focused_diagram
        if let Some((_, NhTab::Diagram { uuid })) = self.tree.find_active_focused() {
            self.context.last_focused_diagram = Some(*uuid);
        }

        // Set window title
        if self.context.should_change_title {
            let mut new_title = "Nihonium".to_owned();
            if self.context.has_unsaved_changes {
                new_title.push('*');
            }
            if let Some(project_path) = &self.context.project_path {
                new_title.push_str(" - ");
                new_title.push_str(&project_path.to_string_lossy());
            }
            ui.send_viewport_cmd(egui::ViewportCommand::Title(new_title));
            self.context.should_change_title = false;
        }

        macro_rules! translate {
            ($msg_name:expr) => {
                self.context.drawing_context.translate_0($msg_name)
            };
        }

        macro_rules! button {
            ($ui:expr, $msg_name:expr, $simple_project_command:expr) => {{
                let mut button = egui::Button::new(translate!($msg_name));
                if let Some(shortcut_text) = self
                    .context
                    .drawing_context
                    .shortcut_text($ui, $simple_project_command)
                {
                    button = button.shortcut_text(shortcut_text);
                }
                if $ui.add(button).clicked() {
                    commands.push($simple_project_command.into());
                    $ui.close();
                }
            }};
        }

        macro_rules! check_cut {
            ($u:expr, $command:expr, $commands:expr) => {
                let u = $u.or(self
                    .context
                    .modifier_settings
                    .unintended_cut_deletes_behavior);

                let Some((_, NhTab::Diagram { uuid })) = self.tree.find_active_focused() else {
                    continue;
                };
                let Some(ac) = self.context.diagram_controllers.get(uuid) else {
                    continue;
                };

                let (m1, m2, v) = ac
                    .read()
                    .calculate_unintended_deletes(uuid, DeleteKind::DeleteAll);
                let v_no = v.iter().map(|e| e.0).sum::<usize>();
                if u.is_none() && (m1.len() > 0 || v_no > 0) {
                    self.context.unintended_deletes_data = Some((m1, m2, v));
                    self.context.confirm_modal_reason = Some(
                        SimpleProjectCommand::from(DiagramCommand::CutSelectedElements(None))
                            .into(),
                    );
                } else if (m1.len() == 0 && v_no == 0)
                    || u.is_some_and(|e| {
                        e == UnintendedDeleteBehavior::CancelIfUnintendedModels && m1.len() == 0
                    })
                    || u.is_some_and(|e| e == UnintendedDeleteBehavior::DeleteAll)
                {
                    $commands.push($command.into())
                }
            };
        }

        // Show ui
        egui::Panel::top("egui_dock::MenuBar").show(ui, |ui| {
            // Check diagram-handled shortcuts
            let interact_pos = ui.ctx().pointer_interact_pos();
            let input_probably_blocked =
                self.context.confirm_modal_reason.is_some() || self.context.custom_modal.is_some();
            ui.input(|is| {
                'outer: for e in is.events.iter() {
                    match e {
                        e @ (egui::Event::Cut | egui::Event::Copy | egui::Event::Paste(..))
                            if !input_probably_blocked =>
                        {
                            if matches!(
                                self.tree.find_active_focused(),
                                Some((_, NhTab::Diagram { .. }))
                            ) {
                                match e {
                                    egui::Event::Cut => {
                                        check_cut!(
                                            None,
                                            SimpleProjectCommand::from(
                                                DiagramCommand::CutSelectedElements(None)
                                            ),
                                            commands
                                        );
                                    }
                                    egui::Event::Copy | egui::Event::Paste(_) => commands.push(
                                        SimpleProjectCommand::from(match e {
                                            egui::Event::Copy => {
                                                DiagramCommand::CopySelectedElements
                                            }
                                            egui::Event::Paste(_) => {
                                                DiagramCommand::PasteClipboardElements(None, None)
                                            }
                                            _ => unreachable!(),
                                        })
                                        .into(),
                                    ),
                                    _ => unreachable!(),
                                }
                            }
                        }
                        egui::Event::Key {
                            key,
                            pressed,
                            modifiers,
                            ..
                        } => {
                            if !pressed {
                                continue;
                            }

                            if let Some(sc) = &self.context.shortcut_being_set {
                                let nsc = egui::KeyboardShortcut {
                                    logical_key: *key,
                                    modifiers: *modifiers,
                                };
                                match sc {
                                    SetShortcut::Global(cmd) => {
                                        self.context.drawing_context.shortcuts.insert(*cmd, nsc);
                                        self.context.sort_shortcuts();
                                    }
                                    SetShortcut::Diagram(t, id) => {
                                        let settings =
                                            self.context.diagram_settings.get_mut(t).unwrap();
                                        settings.0.try_set_shortcut(*id, nsc);
                                    }
                                }
                                self.context.shortcut_being_set = None;
                                continue;
                            }

                            if *key == egui::Key::Escape {
                                if self.context.confirm_modal_reason.is_some() {
                                    self.context.confirm_modal_reason = None;
                                } else if self.context.custom_modal.is_some() {
                                    self.context.custom_modal = None;
                                } else {
                                    if let Some(e) = self
                                        .context
                                        .last_focused_diagram
                                        .and_then(|e| self.context.diagram_controllers.get(&e))
                                    {
                                        e.write().cancel_tool();
                                    }
                                }
                            }

                            'inner: for ksh in &self.context.shortcut_top_order {
                                if !(modifiers.matches_logically(ksh.1.modifiers)
                                    && *key == ksh.1.logical_key)
                                {
                                    continue 'inner;
                                }

                                match ksh.0 {
                                    e @ SimpleProjectCommand::FocusedDiagramCommand(dc)
                                        if !input_probably_blocked =>
                                    {
                                        match dc {
                                            DiagramCommand::DropRedoStackAndLastChangeFlag
                                            | DiagramCommand::SetLastChangeFlag => unreachable!(),
                                            DiagramCommand::CutSelectedElements(u) => {
                                                check_cut!(u, e, commands);
                                            }
                                            DiagramCommand::UndoImmediate
                                            | DiagramCommand::RedoImmediate
                                            | DiagramCommand::DeleteSelectedElements(..)
                                            | DiagramCommand::CopySelectedElements
                                            | DiagramCommand::PasteClipboardElements(..) => {
                                                if matches!(
                                                    self.tree.find_active_focused(),
                                                    Some((_, NhTab::Diagram { .. }))
                                                ) {
                                                    commands.push(e.into())
                                                }
                                            }
                                            _ => commands.push(e.into()),
                                        }
                                    }
                                    other
                                        if !input_probably_blocked
                                            || other == SimpleProjectCommand::SwapTopLanguages =>
                                    {
                                        commands.push(other.into())
                                    }
                                    _ => {}
                                }

                                break 'outer;
                            }

                            if *pressed
                                && !input_probably_blocked
                                && let Some(d) = self.context.last_focused_diagram()
                            {
                                let mut w = d.1.write();
                                let t = w.controller_type();
                                let Some(s) = self.context.diagram_settings.get(t) else {
                                    break;
                                };
                                w.try_handle_custom_shortcut(&d.0, s.0.as_ref(), *modifiers, *key);
                            }
                        }
                        egui::Event::MouseWheel {
                            unit,
                            delta,
                            modifiers,
                            ..
                        } if !input_probably_blocked
                            && modifiers.matches_logically(egui::Modifiers::COMMAND) =>
                        {
                            let delta: f32 = match unit {
                                egui::MouseWheelUnit::Point => delta.y,
                                egui::MouseWheelUnit::Line => delta.y * 5.0,
                                egui::MouseWheelUnit::Page => delta.y * 20.0,
                            }
                            .clamp(-20.0, 20.0);

                            if let Some(pos) = &interact_pos
                                && let Some(t) = self.tree.find_tab(&NhTab::Toolbar)
                                && let Ok(ln) = self.tree.leaf(t.node_path())
                                && ln.active == t.tab
                                && ln.viewport.contains(*pos)
                            {
                                self.context.drawing_context.tool_palette_item_height =
                                    (self.context.drawing_context.tool_palette_item_height as f32
                                        + delta)
                                        .clamp(
                                            TOOL_PALETTE_MIN_HEIGHT as f32,
                                            TOOL_PALETTE_MAX_HEIGHT as f32,
                                        ) as u32;
                            }

                            if let Some(pos) = &interact_pos
                                && let Some(t) = self.tree.find_tab(&NhTab::ClipboardHistory)
                                && let Ok(ln) = self.tree.leaf(t.node_path())
                                && ln.active == t.tab
                                && ln.viewport.contains(*pos)
                            {
                                self.context.clipboard_history_item_height =
                                    (self.context.clipboard_history_item_height as f32 + delta)
                                        .clamp(
                                            TOOL_PALETTE_MIN_HEIGHT as f32,
                                            TOOL_PALETTE_MAX_HEIGHT as f32,
                                        ) as u32;
                            }
                        }
                        _ => {}
                    }
                }
            });

            // Menubar UI
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button(translate!("nh-project"), |ui| {
                    ui.set_min_width(MIN_MENU_WIDTH);

                    if ui.button(translate!("nh-project-newproject")).clicked() {
                        let _ = new_project();
                    }

                    button!(
                        ui,
                        "nh-project-openproject",
                        SimpleProjectCommand::OpenProject(false)
                    );
                    ui.separator();

                    add_project_element_block(
                        &self.context.drawing_context,
                        ui,
                        &mut commands,
                        &FolderUuid::nil(),
                    );

                    #[cfg(not(target_arch = "wasm32"))]
                    button!(ui, "nh-project-save", SimpleProjectCommand::SaveProject);
                    button!(ui, "nh-project-saveas", SimpleProjectCommand::SaveProjectAs);
                    ui.separator();
                    button!(
                        ui,
                        "nh-project-closeproject",
                        SimpleProjectCommand::CloseProject(false)
                    );
                    #[cfg(not(target_arch = "wasm32"))]
                    button!(ui, "nh-project-exit", SimpleProjectCommand::Exit(false));
                });

                ui.menu_button(translate!("nh-edit"), |ui| {
                    ui.set_min_width(MIN_MENU_WIDTH);

                    ui.menu_button(translate!("nh-edit-undo"), |ui| {
                        ui.set_min_width(MIN_MENU_WIDTH);

                        if let Some(e) = self.context.last_focused_diagram() {
                            e.1.read().show_undo_stack(
                                &self.context.drawing_context,
                                ui,
                                &mut commands,
                            );
                        }
                    });

                    ui.menu_button(translate!("nh-edit-redo"), |ui| {
                        ui.set_min_width(MIN_MENU_WIDTH);

                        if let Some(e) = self.context.last_focused_diagram() {
                            e.1.read().show_redo_stack(
                                &self.context.drawing_context,
                                ui,
                                &mut commands,
                            );
                        }
                    });
                    ui.separator();

                    button!(
                        ui,
                        "nh-edit-cut",
                        SimpleProjectCommand::from(DiagramCommand::CutSelectedElements(None))
                    );
                    button!(
                        ui,
                        "nh-edit-copy",
                        SimpleProjectCommand::from(DiagramCommand::CopySelectedElements)
                    );
                    button!(
                        ui,
                        "nh-edit-paste",
                        SimpleProjectCommand::from(DiagramCommand::PasteClipboardElements(
                            None, None
                        ))
                    );
                    ui.separator();

                    ui.menu_button(translate!("nh-edit-delete"), |ui| {
                        ui.set_min_width(MIN_MENU_WIDTH);
                        button!(
                            ui,
                            "nh-generic-deletemodel-view",
                            SimpleProjectCommand::from(DiagramCommand::DeleteSelectedElements(
                                Some(DeleteKind::DeleteView),
                                None,
                            ))
                        );
                        button!(
                            ui,
                            "nh-generic-deletemodel-modelif",
                            SimpleProjectCommand::from(DiagramCommand::DeleteSelectedElements(
                                Some(DeleteKind::DeleteModelIfOnlyView),
                                None,
                            ))
                        );
                        button!(
                            ui,
                            "nh-generic-deletemodel-all",
                            SimpleProjectCommand::from(DiagramCommand::DeleteSelectedElements(
                                Some(DeleteKind::DeleteAll),
                                None,
                            ))
                        );
                    });
                    ui.separator();

                    if let Some((v, c)) = self.context.last_focused_diagram() {
                        c.write().show_menubar_edit_options(
                            &v,
                            &self.context.drawing_context,
                            ui,
                            &mut commands,
                        );
                    }

                    ui.menu_button(translate!("nh-edit-arrange"), |ui| {
                        ui.set_min_width(MIN_MENU_WIDTH);
                        button!(
                            ui,
                            "nh-edit-arrange-bringtofront",
                            SimpleProjectCommand::from(DiagramCommand::ArrangeSelected(
                                Arrangement::BringToFront
                            ))
                        );
                        button!(
                            ui,
                            "nh-edit-arrange-forwardone",
                            SimpleProjectCommand::from(DiagramCommand::ArrangeSelected(
                                Arrangement::ForwardOne
                            ))
                        );
                        button!(
                            ui,
                            "nh-edit-arrange-backwardone",
                            SimpleProjectCommand::from(DiagramCommand::ArrangeSelected(
                                Arrangement::BackwardOne
                            ))
                        );
                        button!(
                            ui,
                            "nh-edit-arrange-sendtoback",
                            SimpleProjectCommand::from(DiagramCommand::ArrangeSelected(
                                Arrangement::SendToBack
                            ))
                        );
                    });
                });

                ui.menu_button(translate!("nh-view"), |ui| {
                    ui.set_min_width(MIN_MENU_WIDTH);

                    let Some((v, c)) = self.context.last_focused_diagram() else {
                        return;
                    };
                    let ctype = c.read().controller_type();
                    let Some(s) = self.context.diagram_settings.get(ctype) else {
                        return;
                    };
                    let mut c = c.write();

                    c.show_menubar_view_options(
                        &v,
                        &self.context.drawing_context,
                        s.0.as_ref(),
                        ui,
                        &mut commands,
                    );
                });

                ui.menu_button(translate!("nh-diagram").to_string(), |ui| {
                    ui.set_min_width(MIN_MENU_WIDTH);

                    let Some((v, c)) = self.context.last_focused_diagram() else {
                        return;
                    };
                    let mut c2 = c.write();

                    c2.show_menubar_diagram_options(
                        &v,
                        &self.context.drawing_context,
                        ui,
                        &mut commands,
                        &mut self.context.affected_models,
                    );

                    let export_label = {
                        let name = c2.view_name(&v);
                        let b = &self.context.drawing_context.fluent_bundle;
                        let mut args = fluent_bundle::FluentArgs::new();
                        args.set("name", &*name);
                        b.format_pattern(
                            b.get_message("nh-diagram-exportto")
                                .unwrap()
                                .value()
                                .unwrap(),
                            Some(&args),
                            &mut vec![],
                        )
                    };

                    ui.menu_button(export_label, |ui| {
                        ui.set_min_width(MIN_MENU_WIDTH);

                        if ui.button("SVG").clicked() {
                            let d = rfd::AsyncFileDialog::new()
                                .set_file_name(format!("{}.svg", c2.view_name(&v)))
                                .add_filter("SVG files", &["svg"])
                                .add_filter("All files", &["*"])
                                .save_file();
                            let s = self.context.file_io_channel.0.clone();
                            let c = c.clone();
                            execute(async move {
                                if let Some(fh) = d.await {
                                    let _ = s.send(FileIOOperation::ImageExport(fh, v, c));
                                }
                            });

                            ui.close();
                        }
                    });
                });

                ui.menu_button(translate!("nh-windows"), |ui| {
                    ui.set_min_width(MIN_MENU_WIDTH);

                    // allow certain tabs to be toggled
                    for tab in &[
                        NhTab::NewDiagram,
                        NhTab::Settings,
                        NhTab::ProjectHierarchy,
                        NhTab::ModelHierarchy,
                        NhTab::Search,
                        NhTab::Toolbar,
                        NhTab::ClipboardHistory,
                        NhTab::Properties,
                        NhTab::ProjectSettings,
                        NhTab::Outline,
                    ] {
                        if ui
                            .selectable_label(
                                self.context.open_unique_tabs.contains(tab),
                                tab.name(&self.context.drawing_context),
                            )
                            .clicked()
                        {
                            if let Some(index) = self.tree.find_tab(tab) {
                                self.tree.remove_tab(index);
                                self.context.open_unique_tabs.remove(tab);
                            } else {
                                self.tree[SurfaceIndex::main()].push_to_focused_leaf(tab.clone());
                                self.context.open_unique_tabs.insert(tab.clone());
                            }

                            ui.close();
                        }
                    }
                });

                ui.menu_button(translate!("nh-about"), |ui| {
                    ui.add(
                        egui::Hyperlink::from_label_and_url(
                            translate!("nh-about-mainpage"),
                            "https://github.com/dolezvo1/nihonium",
                        )
                        .open_in_new_tab(true),
                    );
                    ui.add(
                        egui::Hyperlink::from_label_and_url(
                            translate!("nh-about-bugtracker"),
                            "https://github.com/dolezvo1/nihonium/issues",
                        )
                        .open_in_new_tab(true),
                    );
                    ui.label(format!("Code version: {}", env!("COMMIT_IDENTIFIER")));
                });
            })
        });

        // SVG export options modal
        let mut hide_svg_export_modal = false;
        if let Some((v, c, fh, background, gridlines, highlight, padding_x, padding_y)) =
            self.context.svg_export_menu.as_mut()
        {
            let ctype = c.read().controller_type();
            let Some((s_full, s_reduced, _, _)) = self.context.diagram_settings.get_mut(ctype)
            else {
                return;
            };
            let mut controller = c.write();

            egui::containers::Window::new(
                self.context
                    .drawing_context
                    .translate_0("nh-window-svgexport"),
            )
            .id(egui::Id::unique("SVG Export Options"))
            .show(ui.ctx(), |ui| {
                // Change options
                ui.horizontal(|ui| {
                    ui.label(
                        self.context
                            .drawing_context
                            .translate_0("nh-window-svgexport-background"),
                    );
                    ui.checkbox(
                        background,
                        self.context
                            .drawing_context
                            .translate_0("nh-window-svgexport-solidbackground"),
                    );
                    ui.checkbox(
                        gridlines,
                        self.context
                            .drawing_context
                            .translate_0("nh-window-svgexport-gridlines"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label(
                        self.context
                            .drawing_context
                            .translate_0("nh-window-svgexport-highlightfilters"),
                    );
                    ui.checkbox(
                        &mut highlight.selected,
                        self.context
                            .drawing_context
                            .translate_0("nh-window-svgexport-select"),
                    );
                    ui.checkbox(
                        &mut highlight.valid,
                        self.context
                            .drawing_context
                            .translate_0("nh-window-svgexport-valid"),
                    );
                    ui.checkbox(
                        &mut highlight.warning,
                        self.context
                            .drawing_context
                            .translate_0("nh-window-svgexport-warning"),
                    );
                    ui.checkbox(
                        &mut highlight.invalid,
                        self.context
                            .drawing_context
                            .translate_0("nh-window-svgexport-invalid"),
                    );
                });

                ui.horizontal(|ui| {
                    ui.label(
                        self.context
                            .drawing_context
                            .translate_0("nh-window-svgexport-horizontalpadding"),
                    );
                    ui.add(
                        egui::DragValue::new(padding_x)
                            .range(0.0..=500.0)
                            .speed(1.0),
                    );
                    ui.label(
                        self.context
                            .drawing_context
                            .translate_0("nh-window-svgexport-verticalpadding"),
                    );
                    ui.add(
                        egui::DragValue::new(padding_y)
                            .range(0.0..=500.0)
                            .speed(1.0),
                    );
                });

                egui::CollapsingHeader::new(
                    self.context
                        .drawing_context
                        .translate_0("nh-window-svgexport-diagramspecificsettings"),
                )
                .id_salt("nh-window-svgexport-diagramspecificsettings")
                .show(ui, |ui| {
                    s_reduced.show_reduced(&self.context.drawing_context, ui);
                })
                .header_response
                .context_menu(|ui| {
                    if ui
                        .button(
                            self.context
                                .drawing_context
                                .translate_0("nh-window-svgexport-resetdiagramspecificsettings"),
                        )
                        .clicked()
                    {
                        *s_reduced = s_full.clone_reduced();
                    }
                });

                ui.separator();

                // Show preview
                {
                    // Measure the diagram
                    let mut measuring_canvas = MeasuringCanvas::new(ui.painter());
                    controller.draw_elements(
                        v,
                        &self.context.drawing_context,
                        s_reduced.as_ref(),
                        &mut measuring_canvas,
                        None,
                    );
                    let diagram_bounds = measuring_canvas.bounds();

                    let preview_width = ui.available_width();
                    let camera_scale = preview_width / (diagram_bounds.width() + 2.0 * *padding_x);
                    let preview_height = preview_width
                        * (diagram_bounds.height() + 2.0 * *padding_y)
                        / (diagram_bounds.width() + 2.0 * *padding_x);
                    let preview_size = egui::Vec2::new(preview_width, preview_height);

                    // Draw the diagram
                    let canvas_pos = ui.next_widget_position();
                    let canvas_rect = egui::Rect::from_min_size(canvas_pos, preview_size);

                    let (_painter_response, painter) =
                        ui.allocate_painter(preview_size, egui::Sense::focusable_noninteractive());
                    if !*background {
                        const RECT_SIDE: f32 = 20.0;
                        for ii in 0..((preview_width / RECT_SIDE) as u32 + 1) {
                            for jj in 0..=((preview_height / RECT_SIDE) as u32 + 1) {
                                painter.rect(
                                    egui::Rect::from_min_size(
                                        egui::Pos2::new(
                                            ii as f32 * RECT_SIDE,
                                            jj as f32 * RECT_SIDE,
                                        ) + canvas_rect.min.to_vec2(),
                                        egui::Vec2::splat(RECT_SIDE),
                                    ),
                                    egui::CornerRadius::ZERO,
                                    if (ii + jj) % 2 == 0 {
                                        egui::Color32::GRAY
                                    } else {
                                        egui::Color32::from_rgb(50, 50, 50)
                                    },
                                    egui::Stroke::NONE,
                                    egui::StrokeKind::Middle,
                                );
                            }
                        }
                    }
                    let mut ui_canvas = UiCanvas::new(
                        painter,
                        canvas_rect,
                        diagram_bounds.min * -camera_scale
                            + egui::Vec2::new(*padding_x, *padding_y) * camera_scale,
                        camera_scale,
                        None,
                        None,
                        *highlight,
                        (HeaderMode::Expanding(0), HeaderMode::Expanding(0)),
                    );
                    controller.draw_initialize(
                        v,
                        &self.context.drawing_context,
                        s_reduced.as_ref(),
                        &mut ui_canvas,
                        *background,
                        *gridlines,
                    );
                    controller.draw_elements(
                        v,
                        &self.context.drawing_context,
                        s_reduced.as_ref(),
                        &mut ui_canvas,
                        None,
                    );
                }

                ui.separator();

                // Confirm export or cancel
                ui.horizontal(|ui| {
                    if ui
                        .button(self.context.drawing_context.translate_0("nh-generic-ok"))
                        .clicked()
                    {
                        let mut measuring_canvas = MeasuringCanvas::new(ui.painter());
                        controller.draw_elements(
                            v,
                            &self.context.drawing_context,
                            s_reduced.as_ref(),
                            &mut measuring_canvas,
                            None,
                        );

                        let canvas_offset = -1.0 * measuring_canvas.bounds().min
                            + egui::Vec2::new(*padding_x, *padding_y);
                        let canvas_size = measuring_canvas.bounds().size()
                            + egui::Vec2::new(2.0 * *padding_x, 2.0 * *padding_y);
                        let mut svg_canvas =
                            SvgCanvas::new(canvas_offset, canvas_size, *highlight, ui.painter());
                        controller.draw_initialize(
                            v,
                            &self.context.drawing_context,
                            s_reduced.as_ref(),
                            &mut svg_canvas,
                            *background,
                            *gridlines,
                        );
                        controller.draw_elements(
                            v,
                            &self.context.drawing_context,
                            s_reduced.as_ref(),
                            &mut svg_canvas,
                            None,
                        );

                        let fh = fh.take().unwrap();
                        if let Ok(bytes) = svg_canvas.into_bytes() {
                            execute(async move {
                                let _ = fh.write(&bytes).await;
                            });
                            hide_svg_export_modal = true;
                        }
                    }
                    if ui
                        .button(
                            self.context
                                .drawing_context
                                .translate_0("nh-generic-cancel"),
                        )
                        .clicked()
                    {
                        hide_svg_export_modal = true;
                    }
                });
            });
        }
        if hide_svg_export_modal {
            self.context.svg_export_menu = None;
        }

        if let Some(custom_modal) = self.context.custom_modal.as_mut() {
            let result = egui::Modal::new(egui::Id::unique("Custom Modal"))
                .show(ui.ctx(), |ui| {
                    custom_modal.show(&mut self.context.drawing_context, ui, &mut commands)
                })
                .inner;

            match result {
                CustomModalResult::KeepOpen => {}
                CustomModalResult::CloseUnmodified => {
                    self.context.custom_modal = None;
                }
                CustomModalResult::CloseModified(model_uuid) => {
                    self.context.custom_modal = None;
                    self.context.affected_models.insert(model_uuid);
                }
            }
        }

        let mut confirm_modal_change: Option<Option<ProjectCommand>> = None;
        if let Some(confirm_reason) = &self.context.confirm_modal_reason {
            macro_rules! unselected_deletes {
                ($ui:expr, $u:expr, $m1:expr, $m2:expr, $v:expr, $cmd:expr, $dont_ask_again_default:expr, $dont_ask_again_target:expr) => {
                    const SPACING: f32 = 5.0;
                    $ui.label(format!("This operation would also delete other (unselected) elements (and their children) (see below). How would you like to continue?"));
                    $ui.add_space(SPACING);
                    $ui.collapsing(
                        format!("Unselected model elements ({})", $m1.len()),
                        |ui| {
                            for e in $m1 {
                                ui.label(&*self.context.drawing_context.model_labels.get(e));
                            }
                        },
                    );
                    $ui.collapsing(
                        format!("Other model elements ({})", $m2.len()),
                        |ui| {
                            for e in $m2 {
                                ui.label(&*self.context.drawing_context.model_labels.get(e));
                            }
                        },
                    );
                    $ui.collapsing(
                        format!("Views elements ({})", $v.iter().map(|e| e.0).sum::<usize>()),
                        |ui| {
                            for e in $v {
                                ui.label(format!("{} in {}", e.0, self.context.diagram_controllers.get(&e.1).map(|c| c.read().view_name(&e.1)).unwrap()));
                            }
                        },
                    );
                    $ui.add_space(SPACING);

                    let mut dont_ask_again = $u.is_some();
                    if $ui
                        .checkbox(&mut dont_ask_again, translate!("nh-generic-dontaskagain"))
                        .changed()
                    {
                        confirm_modal_change = Some(Some($dont_ask_again_default(dont_ask_again)));
                    }

                    $ui.horizontal(|ui| {
                        if ui.button("Delete All").clicked() {
                            commands.push(
                                SimpleProjectCommand::from($cmd).into(),
                            );
                            if $u.is_some() {
                                $dont_ask_again_target = Some(UnintendedDeleteBehavior::DeleteAll);
                            }
                            confirm_modal_change = Some(None);
                            self.context.unintended_deletes_data = None;
                        }
                        if ui.button(translate!("nh-generic-cancel")).clicked() {
                            confirm_modal_change = Some(None);
                            self.context.unintended_deletes_data = None;
                        }
                    });
                };
            }

            egui::Modal::new(egui::Id::unique("Confirm Modal Window")).show(ui.ctx(), |ui| {
                if let ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::FocusedDiagramCommand(
                    DiagramCommand::DeleteSelectedElements(k, u),
                )) = confirm_reason
                {
                    match &self.context.unintended_deletes_data {
                        None => {
                            ui.label(translate!("nh-generic-deletemodel-title"));

                            let mut dont_ask_again = k.is_some();
                            if ui
                                .checkbox(
                                    &mut dont_ask_again,
                                    translate!("nh-generic-dontaskagain"),
                                )
                                .changed()
                            {
                                confirm_modal_change = Some(Some(
                                    SimpleProjectCommand::from(
                                    DiagramCommand::DeleteSelectedElements(
                                        match dont_ask_again {
                                            true => Some(Default::default()),
                                            false => None,
                                        },
                                        *u,
                                    ))
                                    .into(),
                                ));
                            }

                            ui.horizontal(|ui| {
                                if ui
                                    .button(translate!("nh-generic-deletemodel-view"))
                                    .clicked()
                                {
                                    commands.push(
                                        SimpleProjectCommand::from(
                                            DiagramCommand::DeleteSelectedElements(
                                                Some(DeleteKind::DeleteView),
                                                *u,
                                            ),
                                        )
                                        .into(),
                                    );
                                    if k.is_some() {
                                        self.context.modifier_settings.default_delete_kind =
                                            Some(DeleteKind::DeleteView);
                                    }
                                    confirm_modal_change = Some(None);
                                }
                                if ui
                                    .button(translate!("nh-generic-deletemodel-modelif"))
                                    .clicked()
                                {
                                    commands.push(
                                        SimpleProjectCommand::from(
                                            DiagramCommand::DeleteSelectedElements(
                                                Some(DeleteKind::DeleteModelIfOnlyView),
                                                *u,
                                            ),
                                        )
                                        .into(),
                                    );
                                    if k.is_some() {
                                        self.context.modifier_settings.default_delete_kind =
                                            Some(DeleteKind::DeleteModelIfOnlyView);
                                    }
                                    confirm_modal_change = Some(None);
                                }
                                if ui
                                    .button(translate!("nh-generic-deletemodel-all"))
                                    .clicked()
                                {
                                    commands.push(
                                        SimpleProjectCommand::from(
                                            DiagramCommand::DeleteSelectedElements(
                                                Some(DeleteKind::DeleteAll),
                                                *u,
                                            ),
                                        )
                                        .into(),
                                    );
                                    if k.is_some() {
                                        self.context.modifier_settings.default_delete_kind =
                                            Some(DeleteKind::DeleteAll);
                                    }
                                    confirm_modal_change = Some(None);
                                }
                                if ui.button(translate!("nh-generic-cancel")).clicked() {
                                    confirm_modal_change = Some(None);
                                }
                            });
                        }
                        Some((m1, m2, v)) => {
                            let daad = |daa| {
                                SimpleProjectCommand::from(
                                DiagramCommand::DeleteSelectedElements(
                                    *k,
                                    match daa {
                                        true => Some(Default::default()),
                                        false => None,
                                    },
                                ))
                                .into()
                            };
                            unselected_deletes!(
                                ui,
                                u,
                                m1,
                                m2,
                                v,
                                DiagramCommand::DeleteSelectedElements(
                                    *k,
                                    Some(UnintendedDeleteBehavior::DeleteAll),
                                ),
                                daad,
                                self.context.modifier_settings.unintended_deletes_behavior
                            );
                        }
                    }
                } else if let ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::FocusedDiagramCommand(
                    DiagramCommand::CutSelectedElements(u),
                )) = confirm_reason
                    && let Some((m1, m2, v)) = &self.context.unintended_deletes_data
                {
                    let daad = |daa| {
                        SimpleProjectCommand::from(
                        DiagramCommand::CutSelectedElements(match daa {
                            true => Some(Default::default()),
                            false => None,
                        }))
                        .into()
                    };
                    unselected_deletes!(
                        ui,
                        u,
                        m1,
                        m2,
                        v,
                        DiagramCommand::CutSelectedElements(Some(
                            UnintendedDeleteBehavior::DeleteAll,
                        )),
                        daad,
                        self.context
                            .modifier_settings
                            .unintended_cut_deletes_behavior
                    );
                } else if let ProjectCommand::DeleteProjectElements { targets, total_elements: total_deleted_elements } = confirm_reason {
                    ui.label(format!("Are you sure you want to delete {} specified elements? This will result in {} total deletions. Note that this operation cannot be undone.", targets.len(), total_deleted_elements));

                    ui.horizontal(|ui| {
                        if ui.button(translate!("nh-generic-yes")).clicked() {
                            commands.push(confirm_reason.clone());
                            confirm_modal_change = Some(None);
                        }

                        if ui.button(translate!("nh-generic-cancel")).clicked() {
                            confirm_modal_change = Some(None);
                        }
                    });
                } else {
                    ui.label(translate!("nh-generic-unsavedchanges-warning"));

                    match confirm_reason {
                        ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::OpenProject(_)) => {
                            ui.label(translate!("nh-project-openproject-confirm"));
                        }
                        ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::CloseProject(_)) => {
                            ui.label(translate!("nh-project-closeproject-confirm"));
                        }
                        ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::Exit(_)) => {
                            ui.label(translate!("nh-project-exit-confirm"));
                        }
                        _ => unreachable!("Unexpected confirm modal reason"),
                    }

                    ui.horizontal(|ui| {
                        match confirm_reason {
                            ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::OpenProject(_)) => {
                                if ui.button(translate!("nh-generic-unsavedchanges-discardandproceed")).clicked() {
                                    commands.push(SimpleProjectCommand::OpenProject(true).into());
                                    confirm_modal_change = Some(None);
                                }
                            }
                            ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::CloseProject(_)) => {
                                if ui.button(translate!("nh-generic-unsavedchanges-discardandproceed")).clicked() {
                                    commands.push(SimpleProjectCommand::CloseProject(true).into());
                                    confirm_modal_change = Some(None);
                                }
                            }
                            ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::Exit(_)) => {
                                if ui.button(translate!("nh-generic-unsavedchanges-discardandproceed")).clicked() {
                                    commands.push(SimpleProjectCommand::Exit(true).into());
                                    confirm_modal_change = Some(None);
                                }
                            }
                            _ => unreachable!("Unexpected confirm modal reason"),
                        }

                        if ui
                            .button(translate!("nh-generic-unsavedchanges-saveandproceed"))
                            .clicked()
                        {
                            commands.push(SimpleProjectCommand::SaveProject.into());
                            match confirm_reason {
                                ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::OpenProject(_)) => {
                                    commands.push(SimpleProjectCommand::OpenProject(false).into());
                                }
                                ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::CloseProject(_)) => {
                                    commands.push(SimpleProjectCommand::CloseProject(false).into());
                                }
                                ProjectCommand::SimpleProjectCommand(SimpleProjectCommand::Exit(_)) => {
                                    commands.push(SimpleProjectCommand::Exit(false).into());
                                }
                                _ => unreachable!("Unexpected confirm modal reason"),
                            }
                            confirm_modal_change = Some(None);
                        }
                        if ui.button(translate!("nh-generic-cancel")).clicked() {
                            confirm_modal_change = Some(None);
                        }
                    });
                }
            });
        }
        if let Some(new_reason) = confirm_modal_change {
            self.context.confirm_modal_reason = new_reason;
        }

        macro_rules! send_to_diagram {
            ($uuid:expr, $command:expr) => {
                if let Some(ac) = self.context.diagram_controllers.get($uuid) {
                    ac.write().apply_diagram_command(
                        $uuid,
                        $command,
                        match self.context.clipboard_empty {
                            true => None,
                            false => self.context.clipboards.last().map(|e| &*e.3),
                        }
                        .unwrap_or(&Vec::new()),
                        &mut self.context.unprocessed_commands,
                        &mut self.context.affected_models,
                    );
                }
            };
        }

        macro_rules! send_to_focused_diagram {
            ($command:expr) => {
                if let Some((_, NhTab::Diagram { uuid })) = self.tree.find_active_focused() {
                    send_to_diagram!(uuid, $command);
                }
            };
        }

        for c in commands {
            match c {
                ProjectCommand::SimpleProjectCommand(spc) => {
                    match spc {
                        SimpleProjectCommand::FocusedDiagramCommand(dc) => match dc {
                            DiagramCommand::UndoImmediate => self.undo_immediate(),
                            DiagramCommand::RedoImmediate => self.redo_immediate(),
                            DiagramCommand::DeleteSelectedElements(k, u) => {
                                match (
                                    k.or(self.context.modifier_settings.default_delete_kind),
                                    u.or(self
                                        .context
                                        .modifier_settings
                                        .unintended_deletes_behavior),
                                ) {
                                    (None, u) => {
                                        self.context.confirm_modal_reason = Some(
                                            SimpleProjectCommand::from(
                                                DiagramCommand::DeleteSelectedElements(None, u),
                                            )
                                            .into(),
                                        );
                                    }
                                    (otherwise, u) => {
                                        let Some((_, NhTab::Diagram { uuid })) =
                                            self.tree.find_active_focused()
                                        else {
                                            continue;
                                        };
                                        let Some(ac) = self.context.diagram_controllers.get(uuid)
                                        else {
                                            continue;
                                        };

                                        let (m1, m2, v) = ac.read().calculate_unintended_deletes(
                                            uuid,
                                            otherwise.unwrap_or_default(),
                                        );
                                        let v_no = v.iter().map(|e| e.0).sum::<usize>();
                                        if u.is_none() && (!m1.is_empty() || v_no > 0) {
                                            self.context.unintended_deletes_data = Some((m1, m2, v));
                                            self.context.confirm_modal_reason =
                                                Some(
                                                SimpleProjectCommand::from(DiagramCommand::DeleteSelectedElements(otherwise, None)).into());
                                        } else if (m1.is_empty() && v_no == 0)
                                            || u.is_some_and(|e| e == UnintendedDeleteBehavior::CancelIfUnintendedModels && m1.is_empty())
                                            || u.is_some_and(|e| e == UnintendedDeleteBehavior::DeleteAll) {
                                            ac.write().apply_diagram_command(
                                                uuid,
                                                DiagramCommand::DeleteSelectedElements(otherwise, u),
                                                match self.context.clipboard_empty {
                                                    true => None,
                                                    false => self.context.clipboards.last().map(|e| &*e.3),
                                                }.unwrap_or(&Vec::new()),
                                                &mut self.context.unprocessed_commands,
                                                &mut self.context.affected_models,
                                            );
                                        }
                                    }
                                }
                            }
                            dc => send_to_focused_diagram!(dc),
                        },
                        SimpleProjectCommand::SpecificDiagramCommand(v, dc) => {
                            send_to_diagram!(&v, dc);
                        }
                        SimpleProjectCommand::SwapTopLanguages => {
                            if self.context.languages_order.len() > 1 {
                                self.context.languages_order.swap(0, 1);
                            }
                            self.context.drawing_context.fluent_bundle =
                                common::fluent::create_fluent_bundle(&self.context.languages_order)
                                    .unwrap();
                        }
                        SimpleProjectCommand::CycleShadesProfiles => {
                            self.context.selected_shades_profile =
                                (self.context.selected_shades_profile + 1)
                                    % self.context.shades_profiles.len();
                        }
                        SimpleProjectCommand::OpenProject(b) => {
                            if !self.context.has_unsaved_changes || b {
                                let mut dialog = rfd::AsyncFileDialog::new();
                                #[cfg(not(target_arch = "wasm32"))]
                                {
                                    dialog = dialog.add_filter("Nihonium Project files", &["nhp"]);
                                }
                                dialog = dialog
                                    .add_filter("Nihonium Project Zip files", &["nhpz"])
                                    .add_filter("All files", &["*"]);

                                let s = self.context.file_io_channel.0.clone();

                                execute(async move {
                                    let file = dialog.pick_file().await;
                                    if let Some(file) = file {
                                        let _ = s.send(FileIOOperation::ProjectOpen(file));
                                    }
                                });
                            } else {
                                self.context.confirm_modal_reason =
                                    Some(SimpleProjectCommand::OpenProject(b).into());
                            }
                        }
                        SimpleProjectCommand::UploadNewResource => {
                            let dialog = rfd::AsyncFileDialog::new();
                            let s = self.context.file_io_channel.0.clone();
                            execute(async move {
                                let files = dialog.pick_files().await;
                                if let Some(file) = files {
                                    let _ = s.send(FileIOOperation::FilesUpload(file));
                                }
                            });
                        }
                        SimpleProjectCommand::SaveProject | SimpleProjectCommand::SaveProjectAs => {
                            let mut dialog = rfd::AsyncFileDialog::new();
                            #[cfg(target_arch = "wasm32")]
                            {
                                let HierarchyNode::Folder(_, name, _) =
                                    &self.context.project_hierarchy
                                else {
                                    continue;
                                };
                                dialog = dialog.set_file_name(format!("{}.nhpz", name));
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                dialog = dialog.add_filter("Nihonium Project files", &["nhp"]);
                            }
                            dialog = dialog
                                .add_filter("Nihonium Project Zip files", &["nhpz"])
                                .add_filter("All files", &["*"]);

                            #[cfg(not(target_arch = "wasm32"))]
                            if let Some(current_path) = self.context.project_path.clone()
                                && spc == SimpleProjectCommand::SaveProject
                            {
                                match self.context.export_project(current_path.into()) {
                                    Err(e) => {
                                        self.context.custom_modal = Some(ErrorModal::new_box(
                                            format!("Error exporting: {:?}", e),
                                        ))
                                    }
                                    Ok(_) => {
                                        self.context.set_has_unsaved_changes(false);
                                    }
                                }
                                continue;
                            }

                            let s = self.context.file_io_channel.0.clone();
                            execute(async move {
                                let file = dialog.save_file().await;
                                if let Some(file) = file {
                                    let _ = s.send(FileIOOperation::ProjectSave(file));
                                }
                            });
                        }
                        SimpleProjectCommand::CloseProject(b) => {
                            if !self.context.has_unsaved_changes || b {
                                self.context.clear_project_data();
                                Self::clear_nonstatic_tabs(&mut self.tree);
                            } else {
                                self.context.confirm_modal_reason =
                                    Some(SimpleProjectCommand::CloseProject(b).into());
                            }
                        }
                        SimpleProjectCommand::Exit(b) => {
                            if !self.context.has_unsaved_changes || b {
                                self.context.has_unsaved_changes = false;
                                ui.send_viewport_cmd(egui::ViewportCommand::Close);
                            } else {
                                self.context.confirm_modal_reason =
                                    Some(SimpleProjectCommand::Exit(b).into());
                            }
                        }
                    }
                }
                ProjectCommand::RenameProjectElements { targets, new_name } => {
                    fn h(
                        e: &mut HierarchyNode,
                        targets: &HashSet<EntityUuid>,
                        new_name: &str,
                        resources: &mut HashMap<ResourceUuid, (String, Vec<u8>)>,
                    ) -> bool {
                        match e {
                            HierarchyNode::Folder(uuid, name, children) => {
                                let mut any_changed = false;

                                if targets.contains(&(*uuid).into()) {
                                    *name = new_name.to_owned().into();
                                    any_changed = true;
                                }

                                for e in children.iter_mut() {
                                    any_changed |= h(e, targets, new_name, resources);
                                }

                                any_changed
                            }
                            HierarchyNode::Diagram(uuid, inner) => {
                                if targets.contains(&(*uuid).into()) {
                                    inner
                                        .write()
                                        .set_view_name(uuid, new_name.to_owned().into());
                                    true
                                } else {
                                    false
                                }
                            }
                            HierarchyNode::Resource(uuid) => {
                                if targets.contains(&(*uuid).into())
                                    && let Some(e) = resources.get_mut(uuid)
                                {
                                    e.0 = new_name.to_owned();
                                    true
                                } else {
                                    false
                                }
                            }
                        }
                    }

                    if h(
                        &mut self.context.project_hierarchy,
                        &targets,
                        &new_name,
                        &mut self.context.drawing_context.raw_resources,
                    ) {
                        if targets.contains(&FolderUuid::nil().into()) {
                            self.context.project_meta.name = new_name;
                        }
                        self.context.set_has_unsaved_changes(true);
                    }
                }
                ProjectCommand::SetInsertionTargetFolder(uuid) => {
                    self.context.new_diagram_target_folder = uuid;
                }
                ProjectCommand::SetClipboard {
                    diagram_type,
                    source_view,
                    total_elements,
                    contents,
                } => {
                    if total_elements == 0 {
                        self.context.clipboard_empty = true;
                    } else {
                        self.context.clipboard_empty = false;
                        self.context.clipboards.push((
                            diagram_type,
                            source_view,
                            total_elements,
                            contents,
                        ));
                    }
                }
                ProjectCommand::OpenAndFocusTab(..) => {
                    unreachable!("this really should not happen")
                }
                ProjectCommand::AddCustomTab(uuid, tab) => self.add_custom_tab(uuid, tab),
                ProjectCommand::SetNewDiagramNumber(no) => {
                    self.context.new_diagram_no = no;
                    self.context.new_diagram_name = self.context.new_diagram_name();
                }
                ProjectCommand::AddNewDiagram {
                    parent,
                    view_uuid,
                    diagram: controller,
                } => {
                    self.add_diagram(parent, view_uuid, controller);
                }
                ProjectCommand::DeleteProjectElements {
                    targets,
                    total_elements: _,
                } => {
                    self.delete_elements(&targets);
                }
                ProjectCommand::AddNewResource {
                    into,
                    uuid,
                    name,
                    content,
                } => {
                    self.context
                        .drawing_context
                        .raw_resources
                        .insert(uuid, (name, content));
                    let _ = self.context.project_hierarchy.insert(
                        &into.into(),
                        egui_ltreeview::DirPosition::Last,
                        HierarchyNode::Resource(uuid),
                    );
                    self.context.filtered_project_hierarchy = None;
                    push_tab_to_best!(
                        self,
                        NhTab::Resource {
                            uuid,
                            mode: ResourceTabMode::Edit
                        }
                    );
                    self.context.set_has_unsaved_changes(true);
                }
                ProjectCommand::DuplicateResource(old_uuid) => {
                    let Some((name, content)) = self
                        .context
                        .drawing_context
                        .raw_resources
                        .get(&old_uuid)
                        .cloned()
                    else {
                        continue;
                    };
                    let Some(parent) = self
                        .context
                        .project_hierarchy
                        .get(&old_uuid.into())
                        .map(|e| e.1.uuid())
                    else {
                        continue;
                    };
                    let new_uuid = ResourceUuid::now_v7();
                    self.context
                        .drawing_context
                        .raw_resources
                        .insert(new_uuid, (name, content));
                    let _ = self.context.project_hierarchy.insert(
                        &parent,
                        egui_ltreeview::DirPosition::After(old_uuid.into()),
                        HierarchyNode::Resource(new_uuid),
                    );
                    self.context.filtered_project_hierarchy = None;
                    push_tab_to_best!(
                        self,
                        NhTab::Resource {
                            uuid: new_uuid,
                            mode: ResourceTabMode::Edit
                        }
                    );
                    self.context.set_has_unsaved_changes(true);
                }
            }
        }

        if !self.context.affected_models.is_empty() {
            self.context.set_has_unsaved_changes(true);
            for c in self.context.diagram_controllers.values() {
                c.write().refresh_buffers(
                    &self.context.affected_models,
                    &mut self.context.drawing_context.model_labels,
                );
            }
            self.context.affected_models.clear();
        }

        CentralPanel::default()
            // When displaying a DockArea in another UI, it looks better
            // to set inner margins to 0.
            .frame(Frame::central_panel(ui.style()).inner_margin(0.))
            .show(ui, |ui| {
                let style = self
                    .context
                    .style
                    .get_or_insert(Style::from_egui(ui.style()))
                    .clone();

                DockArea::new(&mut self.tree)
                    .style(style)
                    .show_close_buttons(self.context.show_close_buttons)
                    .show_add_buttons(self.context.show_add_buttons)
                    .draggable_tabs(self.context.draggable_tabs)
                    .show_tab_name_on_hover(self.context.show_tab_name_on_hover)
                    .allowed_splits(self.context.allowed_splits)
                    .show_leaf_close_all_buttons(self.context.show_window_close)
                    .show_leaf_collapse_buttons(self.context.show_window_collapse)
                    .show_inside(ui, &mut self.context);
            });
    }
}

fn corner_radius_ui(ui: &mut egui::Ui, corner_radius: &mut egui::CornerRadius) {
    labeled_widget!(ui, Slider::new(&mut corner_radius.nw, 0..=15), "North-West");
    labeled_widget!(ui, Slider::new(&mut corner_radius.ne, 0..=15), "North-East");
    labeled_widget!(ui, Slider::new(&mut corner_radius.sw, 0..=15), "South-West");
    labeled_widget!(ui, Slider::new(&mut corner_radius.se, 0..=15), "South-East");
}
