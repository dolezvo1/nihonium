use crate::common::canvas::{self, NhCanvas, NhShape};
use crate::common::controller::{
    ColorBundle, ColorChangeData, ControllerAdapter, DiagramAdapter, DiagramController,
    DiagramControllerGen2, Domain, ElementController, ElementControllerGen2, EventHandlingContext,
    EventHandlingStatus, GenericQueryable, GlobalDrawingContext, InputEvent, InsensitiveCommand,
    LabelProvider, MGlobalColor, MultiDiagramController, ProjectCommand, PropertiesStatus,
    Queryable, SelectionStatus, TargettingStatus, Tool, TryMerge, View, draw_clipboard_elements,
};
use crate::common::diagram_settings::{
    DiagramSettings, DiagramSettings2, GroupDisplayStyle, PaletteEditBuffer, ShortCutStatus,
    ShowSettingsResult, ToolPalette,
};
use crate::common::entity::{Entity, EntityUuid};
use crate::common::eref::ERef;
use crate::common::model::{BucketNoT, ContainerModel, Model, PositionNoT};
use crate::common::project_serde::{NhDeserializeError, NhDeserializeInstantiator, NhDeserializer};
use crate::common::string_ext::StringExt;
use crate::common::ufoption::UFOption;
use crate::common::ui_ext::UiExt;
use crate::common::uuid::{ControllerUuid, ModelUuid, ResourceUuid, ViewUuid};
use crate::common::views::multiconnection_view::{
    self, ArrowData, Ending, FlipMulticonnection, MulticonnectionAdapter, MulticonnectionView,
    VertexInformation,
};
use crate::common::views::package_view::{PackageAdapter, PackageView};
use crate::domains::network::network_models::{
    NetworkAssociation, NetworkAssociationArrowheadType, NetworkAssociationLineType,
    NetworkContainer, NetworkDiagram, NetworkElement, NetworkFile, NetworkFileKind,
    NetworkLocation, NetworkLocationKind, NetworkNode, NetworkNodeKind, NetworkNodeOsFamily,
    NetworkNote, NetworkUser, NetworkUserKind,
};
use crate::{
    DefaultNameF, DefaultSettingsF, DeserializeControllerF, DeserializeSettingsF,
    DiagramConstructorF, DiagramCreationData, DiagramInfo, SetShortcut, ShowClipboardF,
};
use eframe::egui;
use std::collections::HashSet;
use std::{
    collections::HashMap,
    fmt::{Debug, Formatter},
    sync::{Arc, RwLock},
};

pub struct NetworkDomain;
impl Domain for NetworkDomain {
    type SettingsT = NetworkSettings;
    type CommonElementT = NetworkElement;
    type DiagramModelT = NetworkDiagram;
    type CommonElementViewT = NetworkElementView;
    type ViewTargettingSectionT = NetworkElement;
    type QueryableT<'a> = GenericQueryable<'a, Self>;
    type ToolT = NaiveNetworkTool;
    type OrdinalMovementT = NetworkOrdinalMovement;
    type AddCommandElementT = NetworkElementOrVertex;
    type PropChangeT = NetworkPropChange;
}

type PackageViewT = PackageView<NetworkDomain, NetworkContainerAdapter>;
type LinkViewT = MulticonnectionView<NetworkDomain, NetworkAssociationAdapter>;

#[derive(Clone, Copy, Debug)]
pub struct NetworkOrdinalMovement {}

#[derive(Clone)]
pub enum NetworkPropChange {
    NameChange(Arc<str>),

    NodeKindChange(NetworkNodeKind),
    NodeOsChange(NetworkNodeOsFamily),
    UserKindChange(NetworkUserKind),
    FileKindChange(NetworkFileKind),
    LocationKindChange(NetworkLocationKind),

    AssociationLineTypeChange(NetworkAssociationLineType),
    AssociationArrowheadTypeChange(/*target?*/ bool, NetworkAssociationArrowheadType),
    AssociationMultiplicityChange(/*target?*/ bool, Arc<str>),
    AssociationRoleChange(/*target?*/ bool, Arc<str>),
    AssociationReadingChange(/*target?*/ bool, Arc<str>),
    FlipMulticonnection(FlipMulticonnection),

    ColorChange(ColorChangeData),
    CustomImageChange(UFOption<ResourceUuid>),
    CommentChange(Arc<str>),
    NoteAlignChange(Option<egui::Align>, Option<egui::Align>),
}

impl Debug for NetworkPropChange {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result<(), std::fmt::Error> {
        write!(f, "NetworkPropChange::???(..)",)
    }
}

impl TryFrom<&NetworkPropChange> for FlipMulticonnection {
    type Error = ();

    fn try_from(value: &NetworkPropChange) -> Result<Self, Self::Error> {
        match value {
            NetworkPropChange::FlipMulticonnection(v) => Ok(*v),
            _ => Err(()),
        }
    }
}

impl From<ColorChangeData> for NetworkPropChange {
    fn from(value: ColorChangeData) -> Self {
        NetworkPropChange::ColorChange(value)
    }
}
impl TryFrom<NetworkPropChange> for ColorChangeData {
    type Error = ();

    fn try_from(value: NetworkPropChange) -> Result<Self, Self::Error> {
        match value {
            NetworkPropChange::ColorChange(v) => Ok(v),
            _ => Err(()),
        }
    }
}

impl TryMerge for NetworkPropChange {
    fn try_merge(&self, newer: &Self) -> Option<Self>
    where
        Self: Sized,
    {
        match (self, newer) {
            (Self::NameChange(_), newer @ Self::NameChange(_))
            | (Self::CommentChange(_), newer @ Self::CommentChange(_)) => Some(newer.clone()),
            (
                Self::AssociationMultiplicityChange(b1, _),
                newer @ Self::AssociationMultiplicityChange(b2, _),
            )
            | (Self::AssociationRoleChange(b1, _), newer @ Self::AssociationRoleChange(b2, _))
            | (
                Self::AssociationReadingChange(b1, _),
                newer @ Self::AssociationReadingChange(b2, _),
            ) if b1 == b2 => Some(newer.clone()),
            _ => None,
        }
    }
}

#[derive(Clone, derive_more::From, derive_more::TryInto)]
pub enum NetworkElementOrVertex {
    Element(NetworkElementView),
    Vertex(VertexInformation),
}

impl Debug for NetworkElementOrVertex {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result<(), std::fmt::Error> {
        write!(f, "NetworkElementOrVertex::???")
    }
}

#[derive(Clone, derive_more::From, nh_derive::View, nh_derive::NhContextSerDeTag)]
#[view(default_passthrough = "eref", domain = "NetworkDomain")]
#[nh_context_serde(uuid_type = ViewUuid)]
pub enum NetworkElementView {
    Container(ERef<PackageViewT>),
    Node(ERef<NetworkNodeView>),
    User(ERef<NetworkUserView>),
    File(ERef<NetworkFileView>),
    Location(ERef<NetworkLocationView>),
    Association(ERef<LinkViewT>),
    Note(ERef<NetworkNoteView>),
}

#[derive(serde::Serialize, nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
pub struct NetworkControllerAdapter {
    #[nh_context_serde(entity)]
    model: ERef<NetworkDiagram>,
}

impl ControllerAdapter<NetworkDomain> for NetworkControllerAdapter {
    type DiagramViewT = DiagramControllerGen2<NetworkDomain, NetworkDiagramAdapter>;

    fn model(&self) -> ERef<NetworkDiagram> {
        self.model.clone()
    }
    fn clone_with_model(&self, new_model: ERef<NetworkDiagram>) -> Self {
        Self { model: new_model }
    }
    fn controller_type(&self) -> &'static str {
        "network"
    }

    fn model_transitive_closure(&self, when_deleting: HashSet<ModelUuid>) -> HashSet<ModelUuid> {
        super::network_models::transitive_closure(&self.model.read(), when_deleting)
    }

    fn delete_elements(
        &mut self,
        uuids: &HashSet<ModelUuid>,
        undo: &mut Vec<(ModelUuid, NetworkElement, BucketNoT, PositionNoT)>,
    ) {
        self.model.write().delete_elements(uuids, undo)
    }

    fn show_add_shared_diagram_menu(
        &self,
        _gdc: &GlobalDrawingContext,
        ui: &mut egui::Ui,
    ) -> Option<ERef<Self::DiagramViewT>> {
        if ui.button("Network Diagram").clicked() {
            return Some(Self::DiagramViewT::new(
                ViewUuid::now_v7().into(),
                "New Network Diagram".to_owned().into(),
                NetworkDiagramAdapter::new(self.model.clone()),
                vec![],
            ));
        }
        None
    }
}

#[derive(
    Clone, serde::Serialize, nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize,
)]
pub struct NetworkDiagramAdapter {
    #[nh_context_serde(entity)]
    model: ERef<NetworkDiagram>,
    background_color: MGlobalColor,
    #[serde(skip)]
    #[nh_context_serde(skip_and_default)]
    buffer: NetworkDiagramBuffer,
}

#[derive(Clone, Default)]
struct NetworkDiagramBuffer {
    name: String,
    comment: String,
}

impl NetworkDiagramAdapter {
    fn new(model: ERef<NetworkDiagram>) -> Self {
        let m = model.read();
        Self {
            model: model.clone(),
            background_color: MGlobalColor::None,
            buffer: NetworkDiagramBuffer {
                name: m.name.to_string(),
                comment: m.comment.to_string(),
            },
        }
    }
}

impl DiagramAdapter<NetworkDomain> for NetworkDiagramAdapter {
    fn diagram_type(&self) -> &'static str {
        "network"
    }
    fn model(&self) -> ERef<NetworkDiagram> {
        self.model.clone()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid()
    }
    fn model_name(&self) -> Arc<str> {
        self.model.read().name.clone()
    }

    fn get_element_pos_in(
        &self,
        parent: &ModelUuid,
        model_uuid: &ModelUuid,
    ) -> Option<(BucketNoT, PositionNoT)> {
        self.model.read().get_element_pos_in(parent, model_uuid)
    }

    fn create_new_view_for(
        &self,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        element: NetworkElement,
    ) -> Result<NetworkElementView, HashSet<ModelUuid>> {
        let v = match element {
            NetworkElement::Container(inner) => new_network_container_view(
                inner,
                egui::Rect {
                    min: egui::Pos2::ZERO,
                    max: egui::Pos2::new(100.0, 100.0),
                },
                false,
            )
            .into(),
            NetworkElement::Node(inner) => {
                new_network_node_view(inner, egui::Pos2::ZERO, MGlobalColor::None, false).into()
            }
            NetworkElement::User(inner) => {
                new_network_user_view(inner, egui::Pos2::ZERO, MGlobalColor::None, false).into()
            }
            NetworkElement::File(inner) => {
                new_network_file_view(inner, egui::Pos2::ZERO, MGlobalColor::None, false).into()
            }
            NetworkElement::Location(inner) => {
                new_network_location_view(inner, egui::Pos2::ZERO, false).into()
            }
            NetworkElement::Association(inner) => {
                let m = inner.read();
                let (sid, tid) = (*m.source.uuid(), *m.target.uuid());
                let (source_view, target_view) = match (q.get_view_for(&sid), q.get_view_for(&tid))
                {
                    (Some(sv), Some(tv)) => (sv, tv),
                    _ => return Err(HashSet::from([sid, tid])),
                };
                new_network_association_view(
                    inner.clone(),
                    source_view,
                    target_view,
                    MGlobalColor::None,
                )
                .into()
            }
            NetworkElement::Note(inner) => new_network_note_view(
                inner,
                egui::Pos2::ZERO,
                egui::Align2::CENTER_CENTER,
                MGlobalColor::None,
                false,
            )
            .into(),
        };

        Ok(v)
    }
    fn label_for(&self, e: &NetworkElement) -> Arc<str> {
        match e {
            NetworkElement::Container(inner) => format!(
                "Container ({})",
                LabelProvider::sanitize(&inner.read().name)
            )
            .into(),
            NetworkElement::Node(inner) => {
                format!("Node ({})", LabelProvider::sanitize(&inner.read().name)).into()
            }
            NetworkElement::User(inner) => {
                format!("User ({})", LabelProvider::sanitize(&inner.read().name)).into()
            }
            NetworkElement::File(inner) => {
                format!("File ({})", LabelProvider::sanitize(&inner.read().name)).into()
            }
            NetworkElement::Location(inner) => {
                format!("Location ({})", LabelProvider::sanitize(&inner.read().name)).into()
            }
            NetworkElement::Association(_inner) => "Association".to_owned().into(),
            NetworkElement::Note(inner) => {
                let r = inner.read();
                if r.text.is_empty() {
                    "Note".into()
                } else {
                    format!("Note ({})", LabelProvider::sanitize(&r.text)).into()
                }
            }
        }
    }

    fn background_color(&self, global_colors: &ColorBundle) -> egui::Color32 {
        global_colors
            .get(&self.background_color)
            .unwrap_or(egui::Color32::WHITE)
    }
    fn gridlines_color(&self, _global_colors: &ColorBundle) -> egui::Color32 {
        egui::Color32::from_rgb(220, 220, 220)
    }
    fn show_view_props_fun(
        &mut self,
        view_uuid: &ViewUuid,
        drawing_context: &GlobalDrawingContext,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) {
        ui.label("Background color:");
        if let Some(new_color) = crate::common::controller::mglobalcolor_edit_button(
            drawing_context,
            ui,
            &self.background_color,
        ) {
            commands.push(InsensitiveCommand::PropertyChange(
                std::iter::once(*view_uuid).collect(),
                NetworkPropChange::ColorChange((0, new_color).into()),
            ));
        }
    }
    fn show_model_props_fun(
        &mut self,
        view_uuid: &ViewUuid,
        _drawing_context: &GlobalDrawingContext,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) {
        if ui
            .labeled_text_edit_singleline("Name:", &mut self.buffer.name)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                std::iter::once(*view_uuid).collect(),
                NetworkPropChange::NameChange(self.buffer.name.clone().into()),
            ));
        };

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.buffer.comment)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                std::iter::once(*view_uuid).collect(),
                NetworkPropChange::CommentChange(self.buffer.comment.clone().into()),
            ));
        }
    }

    fn apply_property_change_fun(
        &mut self,
        view_uuid: &ViewUuid,
        command: &InsensitiveCommand<
            NetworkOrdinalMovement,
            NetworkElementOrVertex,
            NetworkPropChange,
        >,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) {
        if let InsensitiveCommand::PropertyChange(_, property) = command {
            let mut model = self.model.write();
            match property {
                NetworkPropChange::NameChange(name) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::NameChange(model.name.clone()),
                    ));
                    model.name = name.clone();
                }
                NetworkPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::ColorChange(ColorChangeData {
                            slot: 0,
                            color: self.background_color,
                        }),
                    ));
                    self.background_color = *color;
                }
                NetworkPropChange::CommentChange(comment) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::CommentChange(model.comment.clone()),
                    ));
                    model.comment = comment.clone();
                }
                _ => {}
            }
        }
    }
    fn refresh_buffers(&mut self) {
        let model = self.model.read();
        self.buffer.name = model.name.to_string();
        self.buffer.comment = model.comment.to_string();
    }

    fn menubar_options_fun(
        &self,
        _view_uuid: &ViewUuid,
        _drawing_context: &GlobalDrawingContext,
        _q: &<NetworkDomain as Domain>::QueryableT<'_>,
        _ui: &mut egui::Ui,
        _local_commands: &mut Vec<
            InsensitiveCommand<
                <NetworkDomain as Domain>::OrdinalMovementT,
                <NetworkDomain as Domain>::AddCommandElementT,
                <NetworkDomain as Domain>::PropChangeT,
            >,
        >,
        _project_commands: &mut Vec<ProjectCommand>,
    ) {
    }
    fn try_handle_custom_shortcut(
        &mut self,
        settings: &NetworkSettings,
        modifiers: egui::Modifiers,
        key: egui::Key,
    ) -> PropertiesStatus<NetworkDomain> {
        if let Some((uuid, ts)) = settings
            .palette
            .read()
            .unwrap()
            .find_matching_tool_stage(modifiers, key)
        {
            PropertiesStatus::ToolRequest(Some(NaiveNetworkTool {
                uuid,
                initial_stage: ts.clone(),
                current_stage: ts,
                result: PartialNetworkElement::None,
                event_lock: false,
                is_spent: None,
            }))
        } else {
            PropertiesStatus::Shown
        }
    }

    fn deep_copy(&self) -> (Self, HashMap<ModelUuid, NetworkElement>) {
        let (new_model, models) = super::network_models::deep_copy_diagram(&self.model.read());
        (
            Self {
                model: new_model,
                ..self.clone()
            },
            models,
        )
    }
    fn enumerate_models(&self) -> (Self, HashMap<ModelUuid, NetworkElement>) {
        let models = super::network_models::enumerate_diagram(&self.model.read());
        (self.clone(), models)
    }
    fn top_sort_info(
        &self,
        m: &<NetworkDomain as Domain>::CommonElementT,
    ) -> crate::common::model::ModelTopSortInfo {
        super::network_models::top_sort_info(m)
    }
}

fn new_controlller(
    model: ERef<NetworkDiagram>,
    name: String,
    elements: Vec<NetworkElementView>,
) -> (ViewUuid, ERef<dyn DiagramController>) {
    let uuid = ViewUuid::now_v7();
    (
        uuid,
        ERef::new(MultiDiagramController::new(
            ControllerUuid::now_v7(),
            NetworkControllerAdapter {
                model: model.clone(),
            },
            vec![DiagramControllerGen2::new(
                uuid.into(),
                name.into(),
                NetworkDiagramAdapter::new(model),
                elements,
            )],
        )),
    )
}

pub fn new(name: &str) -> (ViewUuid, ERef<dyn DiagramController>) {
    let diagram = ERef::new(NetworkDiagram::new(
        ModelUuid::now_v7(),
        name.to_arc(),
        vec![],
    ));
    new_controlller(diagram, name.to_owned(), vec![])
}

pub fn demo(name: &str) -> (ViewUuid, ERef<dyn DiagramController>) {
    let (internet, internet_view) = new_network_node(
        "Cloud".to_arc(),
        NetworkNodeKind::Cloud,
        NetworkNodeOsFamily::Unspecified,
        egui::Pos2::new(200.0, 200.0),
        MGlobalColor::None,
        false,
    );
    let (router, router_view) = new_network_node(
        "Router".to_arc(),
        NetworkNodeKind::Router,
        NetworkNodeOsFamily::Unspecified,
        egui::Pos2::new(300.0, 400.0),
        MGlobalColor::None,
        false,
    );
    let (swtch, swtch_view) = new_network_node(
        "Switch".to_arc(),
        NetworkNodeKind::Switch,
        NetworkNodeOsFamily::Unspecified,
        egui::Pos2::new(400.0, 200.0),
        MGlobalColor::None,
        false,
    );
    let (workstation, workstation_view) = new_network_node(
        "Workstation".to_arc(),
        NetworkNodeKind::Workstation,
        NetworkNodeOsFamily::Unspecified,
        egui::Pos2::new(500.0, 400.0),
        MGlobalColor::None,
        false,
    );
    let (user, user_view) = new_network_user(
        "User".to_arc(),
        NetworkUserKind::Normal,
        egui::Pos2::new(600.0, 200.0),
        MGlobalColor::None,
        false,
    );
    let (file, file_view) = new_network_file(
        "File".to_arc(),
        NetworkFileKind::Certificate,
        egui::Pos2::new(700.0, 400.0),
        MGlobalColor::None,
        false,
    );

    let (e1, e1_view) = new_network_association(
        NetworkAssociationLineType::Solid,
        (internet.clone().into(), internet_view.clone().into()),
        NetworkAssociationArrowheadType::None,
        (router.clone().into(), router_view.clone().into()),
        NetworkAssociationArrowheadType::OpenTriangle,
        MGlobalColor::None,
    );
    let (e2, e2_view) = new_network_association(
        NetworkAssociationLineType::Solid,
        (router.clone().into(), router_view.clone().into()),
        NetworkAssociationArrowheadType::None,
        (swtch.clone().into(), swtch_view.clone().into()),
        NetworkAssociationArrowheadType::OpenTriangle,
        MGlobalColor::None,
    );
    let (e3, e3_view) = new_network_association(
        NetworkAssociationLineType::Solid,
        (swtch.clone().into(), swtch_view.clone().into()),
        NetworkAssociationArrowheadType::None,
        (workstation.clone().into(), workstation_view.clone().into()),
        NetworkAssociationArrowheadType::OpenTriangle,
        MGlobalColor::None,
    );
    let (e4, e4_view) = new_network_association(
        NetworkAssociationLineType::Solid,
        (workstation.clone().into(), workstation_view.clone().into()),
        NetworkAssociationArrowheadType::None,
        (file.clone().into(), file_view.clone().into()),
        NetworkAssociationArrowheadType::OpenTriangle,
        MGlobalColor::None,
    );
    let (e5, e5_view) = new_network_association(
        NetworkAssociationLineType::Dashed,
        (user.clone().into(), user_view.clone().into()),
        NetworkAssociationArrowheadType::None,
        (file.clone().into(), file_view.clone().into()),
        NetworkAssociationArrowheadType::OpenTriangle,
        MGlobalColor::None,
    );

    let diagram = ERef::new(NetworkDiagram::new(
        ModelUuid::now_v7(),
        name.to_arc(),
        vec![
            internet.into(),
            router.into(),
            swtch.into(),
            workstation.into(),
            user.into(),
            file.into(),
            e1.into(),
            e2.into(),
            e3.into(),
            e4.into(),
            e5.into(),
        ],
    ));
    new_controlller(
        diagram,
        name.to_owned(),
        vec![
            internet_view.into(),
            router_view.into(),
            swtch_view.into(),
            workstation_view.into(),
            user_view.into(),
            file_view.into(),
            e1_view.into(),
            e2_view.into(),
            e3_view.into(),
            e4_view.into(),
            e5_view.into(),
        ],
    )
}

pub fn deserializer(
    uuid: ControllerUuid,
    d: &mut NhDeserializer,
) -> Result<ERef<dyn DiagramController>, NhDeserializeError> {
    Ok(d.get_entity::<MultiDiagramController<
        NetworkDomain,
        NetworkControllerAdapter,
        DiagramControllerGen2<NetworkDomain, NetworkDiagramAdapter>,
    >>(&uuid)?)
}

pub struct NetworkSettings {
    palette: RwLock<ToolPalette<NetworkToolStage, NetworkDomain>>,
    palette_edit_buffer: RwLock<PaletteEditBuffer<NetworkToolStage, NetworkElementView>>,
    element_buttons: Vec<(usize, usize, &'static str, &'static ElementButtonF)>,
}
impl DiagramSettings for NetworkSettings {
    fn show(
        &mut self,
        gdc: &mut GlobalDrawingContext,
        ui: &mut egui::Ui,
        shortcut_being_set: &Option<SetShortcut>,
    ) -> ShowSettingsResult {
        let mut ret = ShowSettingsResult::None;
        {
            let mut w = self.palette.write().unwrap();
            let mut buffer = self.palette_edit_buffer.write().unwrap();
            ui.columns(2, |columns| {
                w.show_treeview(gdc, &mut columns[0]);

                let selected = w.get_selected();
                if selected.uuid() != buffer.uuid() {
                    *buffer = w.get_buffer(selected.uuid().cloned());
                }
                match &mut *buffer {
                    PaletteEditBuffer::None => {}
                    PaletteEditBuffer::Group(_uuid, name, display_style) => {
                        let mut modified = false;

                        modified |= columns[1]
                            .labeled_text_edit_singleline("Label", name)
                            .changed();

                        columns[1].label("Display style");
                        egui::ComboBox::from_id_salt("group display style")
                            .selected_text(display_style.as_str())
                            .show_ui(&mut columns[1], |ui| {
                                for e in GroupDisplayStyle::VARIANTS {
                                    modified |=
                                        ui.selectable_value(display_style, e, e.as_str()).clicked();
                                }
                            });

                        if modified {
                            w.set_from_buffer(buffer.clone());
                        }
                    }
                    PaletteEditBuffer::Tool(uuid, name, tool, view, ksc) => {
                        let mut modified = false;
                        modified |= columns[1]
                            .labeled_text_edit_singleline("Label", name)
                            .changed();

                        match crate::common::diagram_settings::show_shortcut(
                            &mut columns[1],
                            ksc,
                            shortcut_being_set
                                .as_ref()
                                .is_some_and(|e| e.is_diagram(uuid)),
                        ) {
                            ShortCutStatus::NoChange => {}
                            ShortCutStatus::Cleared => modified = true,
                            ShortCutStatus::Set => {
                                ret = ShowSettingsResult::SetShortcut(*uuid);
                            }
                            ShortCutStatus::CancelSet => {
                                ret = ShowSettingsResult::CancelShortcutSetting;
                            }
                        }

                        match tool {
                            NetworkToolStage::Node {
                                name,
                                kind,
                                operating_system,
                                background_color,
                                with_edge_from: _,
                            } => {
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("Name", name)
                                    .changed();

                                columns[1].label("Kind");
                                egui::ComboBox::from_id_salt("node kind")
                                    .selected_text(kind.as_str())
                                    .show_ui(&mut columns[1], |ui| {
                                        for e in NetworkNodeKind::VARIANTS {
                                            modified |=
                                                ui.selectable_value(kind, e, e.as_str()).clicked();
                                        }
                                    });

                                columns[1].label("Operating system");
                                egui::ComboBox::from_id_salt("node operating system")
                                    .selected_text(operating_system.as_str())
                                    .show_ui(&mut columns[1], |ui| {
                                        for e in NetworkNodeOsFamily::VARIANTS {
                                            modified |= ui
                                                .selectable_value(operating_system, e, e.as_str())
                                                .clicked();
                                        }
                                    });

                                if let Some(new_color) =
                                    crate::common::controller::mglobalcolor_edit_button(
                                        gdc,
                                        &mut columns[1],
                                        background_color,
                                    )
                                {
                                    *background_color = new_color;
                                    modified = true;
                                }
                            }
                            NetworkToolStage::User {
                                name,
                                kind,
                                background_color,
                                with_edge_from: _,
                            } => {
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("Name", name)
                                    .changed();

                                columns[1].label("Kind");
                                egui::ComboBox::from_id_salt("user kind")
                                    .selected_text(kind.as_str())
                                    .show_ui(&mut columns[1], |ui| {
                                        for e in NetworkUserKind::VARIANTS {
                                            modified |=
                                                ui.selectable_value(kind, e, e.as_str()).clicked();
                                        }
                                    });

                                if let Some(new_color) =
                                    crate::common::controller::mglobalcolor_edit_button(
                                        gdc,
                                        &mut columns[1],
                                        background_color,
                                    )
                                {
                                    *background_color = new_color;
                                    modified = true;
                                }
                            }
                            NetworkToolStage::File {
                                name,
                                kind,
                                background_color,
                                with_edge_from: _,
                            } => {
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("Name", name)
                                    .changed();

                                columns[1].label("Kind");
                                egui::ComboBox::from_id_salt("file kind")
                                    .selected_text(kind.as_str())
                                    .show_ui(&mut columns[1], |ui| {
                                        for e in NetworkFileKind::VARIANTS {
                                            modified |=
                                                ui.selectable_value(kind, e, e.as_str()).clicked();
                                        }
                                    });

                                if let Some(new_color) =
                                    crate::common::controller::mglobalcolor_edit_button(
                                        gdc,
                                        &mut columns[1],
                                        background_color,
                                    )
                                {
                                    *background_color = new_color;
                                    modified = true;
                                }
                            }
                            NetworkToolStage::Location {
                                name,
                                kind,
                                with_edge_from: _,
                            } => {
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("Name", name)
                                    .changed();

                                columns[1].label("Kind");
                                egui::ComboBox::from_id_salt("location kind")
                                    .selected_text(kind.as_str())
                                    .show_ui(&mut columns[1], |ui| {
                                        for e in NetworkLocationKind::VARIANTS {
                                            modified |=
                                                ui.selectable_value(kind, e, e.as_str()).clicked();
                                        }
                                    });
                            }
                            NetworkToolStage::AssociationStart {
                                line_type,
                                source_arrowhead,
                                target_arrowhead,
                                color,
                            } => {
                                columns[1].label("Line type");
                                egui::ComboBox::from_id_salt("line type")
                                    .selected_text(line_type.as_str())
                                    .show_ui(&mut columns[1], |ui| {
                                        for e in NetworkAssociationLineType::VARIANTS {
                                            modified |= ui
                                                .selectable_value(line_type, e, e.as_str())
                                                .clicked();
                                        }
                                    });

                                columns[1].label("Source arrowhead");
                                egui::ComboBox::from_id_salt("source arrowhead")
                                    .selected_text(source_arrowhead.as_str())
                                    .show_ui(&mut columns[1], |ui| {
                                        for e in NetworkAssociationArrowheadType::VARIANTS {
                                            modified |= ui
                                                .selectable_value(source_arrowhead, e, e.as_str())
                                                .clicked();
                                        }
                                    });

                                columns[1].label("Target arrowhead");
                                egui::ComboBox::from_id_salt("target arrowhead")
                                    .selected_text(target_arrowhead.as_str())
                                    .show_ui(&mut columns[1], |ui| {
                                        for e in NetworkAssociationArrowheadType::VARIANTS {
                                            modified |= ui
                                                .selectable_value(target_arrowhead, e, e.as_str())
                                                .clicked();
                                        }
                                    });

                                if let Some(new_color) =
                                    crate::common::controller::mglobalcolor_edit_button(
                                        gdc,
                                        &mut columns[1],
                                        color,
                                    )
                                {
                                    *color = new_color;
                                    modified = true;
                                }
                            }
                            NetworkToolStage::ContainerStart { name } => {
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("Name", name)
                                    .changed();
                            }
                            NetworkToolStage::Note {
                                text,
                                align,
                                background_color,
                                with_edge_from: _,
                            } => {
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("Text", text)
                                    .changed();

                                egui::ComboBox::new("horizontal align", "Horizontal align")
                                    .selected_text(format!("{:?}", align.x()))
                                    .show_ui(&mut columns[1], |ui| {
                                        for e in [
                                            egui::Align::Min,
                                            egui::Align::Center,
                                            egui::Align::Max,
                                        ] {
                                            modified |= ui
                                                .selectable_value(
                                                    &mut align.0[0],
                                                    e,
                                                    format!("{:?}", e),
                                                )
                                                .changed();
                                        }
                                    });
                                egui::ComboBox::new("vertical align", "Vertical align")
                                    .selected_text(format!("{:?}", align.y()))
                                    .show_ui(&mut columns[1], |ui| {
                                        for e in [
                                            egui::Align::Min,
                                            egui::Align::Center,
                                            egui::Align::Max,
                                        ] {
                                            modified |= ui
                                                .selectable_value(
                                                    &mut align.0[1],
                                                    e,
                                                    format!("{:?}", e),
                                                )
                                                .changed();
                                        }
                                    });

                                columns[1].label("Background color:");
                                if let Some(new_color) =
                                    crate::common::controller::mglobalcolor_edit_button(
                                        gdc,
                                        &mut columns[1],
                                        background_color,
                                    )
                                {
                                    *background_color = new_color;
                                    modified = true;
                                }
                            }
                            NetworkToolStage::AssociationEnd | NetworkToolStage::ContainerEnd => {
                                unreachable!()
                            }
                        }

                        if modified {
                            *view = view_for_stage(tool);
                            w.set_from_buffer(buffer.clone());
                        }
                    }
                }
            });
        }

        self.show_reduced(gdc, ui);

        ret
    }
    fn show_reduced(&mut self, _gdc: &GlobalDrawingContext, _ui: &mut egui::Ui) {}
    fn clone_reduced(&self) -> Box<dyn DiagramSettings> {
        Box::new(Self {
            palette: ToolPalette::new(Vec::new()).into(),
            palette_edit_buffer: PaletteEditBuffer::None.into(),
            element_buttons: Vec::new(),
        })
    }

    fn try_set_shortcut(&mut self, tool: uuid::Uuid, shortcut: egui::KeyboardShortcut) {
        let mut wp = self.palette.write().unwrap();
        wp.set_shortcut(tool, Some(shortcut));
        let mut wb = self.palette_edit_buffer.write().unwrap();
        *wb = wp.get_buffer(wb.uuid().cloned());
    }

    fn serialize(&self) -> Result<toml::Value, ()> {
        let mut table = toml::Table::new();
        table.insert(
            "palette".to_owned(),
            self.palette.read().unwrap().serialize()?,
        );
        Ok(table.into())
    }
}
impl DiagramSettings2<NetworkDomain> for NetworkSettings {
    fn palette_for_each_mut<F>(&self, f: F)
    where
        F: FnMut(
            &mut (
                uuid::Uuid,
                String,
                GroupDisplayStyle,
                Vec<(
                    uuid::Uuid,
                    NetworkToolStage,
                    String,
                    NetworkElementView,
                    Option<egui::KeyboardShortcut>,
                )>,
            ),
        ),
    {
        self.palette.write().unwrap().for_each_mut(f);
    }
}

type ElementButtonF = dyn Fn(
    NetworkElement,
) -> (
    NetworkToolStage,
    NetworkToolStage,
    PartialNetworkElement,
    bool,
);
mod buttons {
    use super::*;
    use std::sync::LazyLock;

    fn element_association_none(
        m: NetworkElement,
    ) -> (
        NetworkToolStage,
        NetworkToolStage,
        PartialNetworkElement,
        bool,
    ) {
        (
            NetworkToolStage::AssociationStart {
                line_type: NetworkAssociationLineType::Solid,
                source_arrowhead: NetworkAssociationArrowheadType::None,
                target_arrowhead: NetworkAssociationArrowheadType::None,
                color: MGlobalColor::None,
            },
            NetworkToolStage::AssociationEnd,
            PartialNetworkElement::Association {
                source: m,
                dest: None,
            },
            true,
        )
    }
    fn element_association_open(
        m: NetworkElement,
    ) -> (
        NetworkToolStage,
        NetworkToolStage,
        PartialNetworkElement,
        bool,
    ) {
        (
            NetworkToolStage::AssociationStart {
                line_type: NetworkAssociationLineType::Solid,
                source_arrowhead: NetworkAssociationArrowheadType::None,
                target_arrowhead: NetworkAssociationArrowheadType::OpenTriangle,
                color: MGlobalColor::None,
            },
            NetworkToolStage::AssociationEnd,
            PartialNetworkElement::Association {
                source: m,
                dest: None,
            },
            true,
        )
    }

    fn element_node(
        m: NetworkElement,
    ) -> (
        NetworkToolStage,
        NetworkToolStage,
        PartialNetworkElement,
        bool,
    ) {
        let stage = NetworkToolStage::Node {
            name: "Node".to_owned(),
            kind: NetworkNodeKind::Server,
            operating_system: NetworkNodeOsFamily::Unspecified,
            background_color: MGlobalColor::None,
            with_edge_from: Some(*m.uuid()),
        };
        (stage.clone(), stage, PartialNetworkElement::None, true)
    }
    fn element_user(
        m: NetworkElement,
    ) -> (
        NetworkToolStage,
        NetworkToolStage,
        PartialNetworkElement,
        bool,
    ) {
        let stage = NetworkToolStage::User {
            name: "User".to_owned(),
            kind: NetworkUserKind::Normal,
            background_color: MGlobalColor::None,
            with_edge_from: Some(*m.uuid()),
        };
        (stage.clone(), stage, PartialNetworkElement::None, true)
    }
    fn element_file(
        m: NetworkElement,
    ) -> (
        NetworkToolStage,
        NetworkToolStage,
        PartialNetworkElement,
        bool,
    ) {
        let stage = NetworkToolStage::File {
            name: "File".to_owned(),
            kind: NetworkFileKind::Unspecified,
            background_color: MGlobalColor::None,
            with_edge_from: Some(*m.uuid()),
        };
        (stage.clone(), stage, PartialNetworkElement::None, true)
    }
    fn element_location(
        m: NetworkElement,
    ) -> (
        NetworkToolStage,
        NetworkToolStage,
        PartialNetworkElement,
        bool,
    ) {
        let stage = NetworkToolStage::Location {
            name: "Home".to_owned(),
            kind: NetworkLocationKind::Home,
            with_edge_from: Some(*m.uuid()),
        };
        (stage.clone(), stage, PartialNetworkElement::None, true)
    }
    fn element_note(
        m: NetworkElement,
    ) -> (
        NetworkToolStage,
        NetworkToolStage,
        PartialNetworkElement,
        bool,
    ) {
        let stage = NetworkToolStage::Note {
            text: "a note".to_owned(),
            align: egui::Align2::CENTER_CENTER,
            background_color: MGlobalColor::None,
            with_edge_from: Some(*m.uuid()),
        };
        (stage.clone(), stage, PartialNetworkElement::None, true)
    }

    pub const ELEMENT_BUTTONS: LazyLock<
        Vec<(usize, usize, &'static str, &'static ElementButtonF)>,
    > = LazyLock::new(|| {
        vec![
            (0, 0, "\\", &element_association_none as &ElementButtonF),
            (0, 1, "↘", &element_association_open as &ElementButtonF),
            (1, 0, "N", &element_node as &ElementButtonF),
            (1, 1, "U", &element_user as &ElementButtonF),
            (1, 2, "F", &element_file as &ElementButtonF),
            (1, 3, "L", &element_location as &ElementButtonF),
            (2, 0, "📝", &element_note as &ElementButtonF),
        ]
    });
}

pub fn default_settings() -> Box<dyn DiagramSettings> {
    let palette_items = vec![
        (
            "Nodes",
            vec![
                (
                    NetworkToolStage::Node {
                        name: "Workstation".to_owned(),
                        kind: NetworkNodeKind::Workstation,
                        operating_system: NetworkNodeOsFamily::Unspecified,
                        background_color: MGlobalColor::None,
                        with_edge_from: None,
                    },
                    "Workstation",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num1,
                    )),
                ),
                (
                    NetworkToolStage::Node {
                        name: "Laptop".to_owned(),
                        kind: NetworkNodeKind::Laptop,
                        operating_system: NetworkNodeOsFamily::Unspecified,
                        background_color: MGlobalColor::None,
                        with_edge_from: None,
                    },
                    "Laptop",
                    None,
                ),
                (
                    NetworkToolStage::Node {
                        name: "Router".to_owned(),
                        kind: NetworkNodeKind::Router,
                        operating_system: NetworkNodeOsFamily::Unspecified,
                        background_color: MGlobalColor::None,
                        with_edge_from: None,
                    },
                    "Router",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num2,
                    )),
                ),
                (
                    NetworkToolStage::Node {
                        name: "Switch".to_owned(),
                        kind: NetworkNodeKind::Switch,
                        operating_system: NetworkNodeOsFamily::Unspecified,
                        background_color: MGlobalColor::None,
                        with_edge_from: None,
                    },
                    "Switch",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num3,
                    )),
                ),
            ],
        ),
        (
            "Users",
            vec![
                (
                    NetworkToolStage::User {
                        name: "User".to_owned(),
                        kind: NetworkUserKind::Normal,
                        background_color: MGlobalColor::None,
                        with_edge_from: None,
                    },
                    "User",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num4,
                    )),
                ),
                (
                    NetworkToolStage::User {
                        name: "Developer".to_owned(),
                        kind: NetworkUserKind::Developer,
                        background_color: MGlobalColor::None,
                        with_edge_from: None,
                    },
                    "Developer",
                    None,
                ),
                (
                    NetworkToolStage::User {
                        name: "Audit".to_owned(),
                        kind: NetworkUserKind::Audit,
                        background_color: MGlobalColor::None,
                        with_edge_from: None,
                    },
                    "Audit",
                    None,
                ),
                (
                    NetworkToolStage::User {
                        name: "Black Hat".to_owned(),
                        kind: NetworkUserKind::BlackHat,
                        background_color: MGlobalColor::None,
                        with_edge_from: None,
                    },
                    "Black Hat",
                    None,
                ),
            ],
        ),
        (
            "Files & Locations",
            vec![
                (
                    NetworkToolStage::File {
                        name: "File".to_owned(),
                        kind: NetworkFileKind::Unspecified,
                        background_color: MGlobalColor::None,
                        with_edge_from: None,
                    },
                    "File",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num5,
                    )),
                ),
                (
                    NetworkToolStage::Location {
                        name: "Home".to_owned(),
                        kind: NetworkLocationKind::Home,
                        with_edge_from: None,
                    },
                    "Location",
                    None,
                ),
            ],
        ),
        (
            "Relationships",
            vec![
                (
                    NetworkToolStage::AssociationStart {
                        line_type: NetworkAssociationLineType::Solid,
                        source_arrowhead: NetworkAssociationArrowheadType::None,
                        target_arrowhead: NetworkAssociationArrowheadType::None,
                        color: MGlobalColor::None,
                    },
                    "Association (solid)",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num6,
                    )),
                ),
                (
                    NetworkToolStage::AssociationStart {
                        line_type: NetworkAssociationLineType::Solid,
                        source_arrowhead: NetworkAssociationArrowheadType::None,
                        target_arrowhead: NetworkAssociationArrowheadType::OpenTriangle,
                        color: MGlobalColor::None,
                    },
                    "Association (solid, arrow)",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num7,
                    )),
                ),
                (
                    NetworkToolStage::AssociationStart {
                        line_type: NetworkAssociationLineType::Dashed,
                        source_arrowhead: NetworkAssociationArrowheadType::None,
                        target_arrowhead: NetworkAssociationArrowheadType::None,
                        color: MGlobalColor::None,
                    },
                    "Association (dashed)",
                    None,
                ),
            ],
        ),
        (
            "Other",
            vec![
                (
                    NetworkToolStage::ContainerStart {
                        name: "Subnet".to_owned(),
                    },
                    "Container",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num8,
                    )),
                ),
                (
                    NetworkToolStage::Note {
                        text: "a note".to_owned(),
                        align: egui::Align2::CENTER_CENTER,
                        background_color: MGlobalColor::None,
                        with_edge_from: None,
                    },
                    "Note",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num9,
                    )),
                ),
            ],
        ),
    ]
    .into_iter()
    .map(|e| {
        (
            e.0,
            GroupDisplayStyle::List,
            e.1.into_iter()
                .map(|e| {
                    let v = view_for_stage(&e.0);
                    (e.0, e.1, v, e.2)
                })
                .collect(),
        )
    })
    .collect();

    Box::new(NetworkSettings {
        palette: RwLock::new(ToolPalette::new(palette_items)),
        palette_edit_buffer: RwLock::new(PaletteEditBuffer::None),
        element_buttons: buttons::ELEMENT_BUTTONS.clone(),
    })
}

fn view_for_stage(s: &NetworkToolStage) -> NetworkElementView {
    match s {
        NetworkToolStage::Node {
            name,
            kind,
            operating_system,
            background_color,
            with_edge_from: _,
        } => {
            let node_view = new_network_node(
                name.to_arc(),
                *kind,
                *operating_system,
                egui::Pos2::ZERO,
                *background_color,
                false,
            )
            .1;
            node_view.into()
        }
        NetworkToolStage::User {
            name,
            kind,
            background_color,
            with_edge_from: _,
        } => {
            let user_view = new_network_user(
                name.to_arc(),
                *kind,
                egui::Pos2::ZERO,
                *background_color,
                false,
            )
            .1;
            user_view.into()
        }
        NetworkToolStage::File {
            name,
            kind,
            background_color,
            with_edge_from: _,
        } => {
            let file_view = new_network_file(
                name.to_arc(),
                *kind,
                egui::Pos2::ZERO,
                *background_color,
                false,
            )
            .1;
            file_view.into()
        }
        NetworkToolStage::Location {
            name,
            kind,
            with_edge_from: _,
        } => {
            let view = new_network_location(name.to_arc(), *kind, egui::Pos2::ZERO, false).1;
            view.into()
        }
        NetworkToolStage::AssociationStart {
            line_type,
            source_arrowhead,
            target_arrowhead,
            color,
        } => {
            let d1 = new_network_user(
                "dummy".to_arc(),
                NetworkUserKind::Normal,
                egui::Pos2::ZERO,
                MGlobalColor::None,
                false,
            );
            let d2 = new_network_node(
                "dummy".to_arc(),
                NetworkNodeKind::Workstation,
                NetworkNodeOsFamily::Unspecified,
                egui::Pos2::new(100.0, 75.0),
                MGlobalColor::None,
                false,
            );

            let association_view = new_network_association(
                *line_type,
                (d1.0.into(), d1.1.into()),
                *source_arrowhead,
                (d2.0.into(), d2.1.into()),
                *target_arrowhead,
                *color,
            )
            .1;
            association_view.into()
        }
        NetworkToolStage::ContainerStart { name } => {
            let container_view = new_network_container(
                name.to_arc(),
                egui::Rect {
                    min: egui::Pos2::ZERO,
                    max: egui::Pos2::new(100.0, 50.0),
                },
                false,
            )
            .1;
            container_view.into()
        }
        NetworkToolStage::Note {
            text,
            align,
            background_color,
            with_edge_from: _,
        } => new_network_note(
            text.to_arc(),
            egui::Pos2::ZERO,
            *align,
            *background_color,
            false,
        )
        .1
        .into(),
        NetworkToolStage::AssociationEnd | NetworkToolStage::ContainerEnd => unreachable!(),
    }
}

pub fn settings_deserializer(value: toml::Value) -> Result<Box<dyn DiagramSettings>, ()> {
    let toml::Value::Table(value) = value else {
        return Err(());
    };
    Ok(Box::new(NetworkSettings {
        palette: ToolPalette::deserialize(value.get("palette").unwrap().clone(), view_for_stage)?
            .into(),
        palette_edit_buffer: PaletteEditBuffer::None.into(),
        element_buttons: buttons::ELEMENT_BUTTONS.clone(),
    }))
}

inventory::submit! {DiagramInfo {
    type_indentifier: "network",
    pretty_name: "Network diagram",
    default_settings: &(default_settings as DefaultSettingsF),
    settings_deserializer: &(settings_deserializer as DeserializeSettingsF),
    diagram_creation_data: DiagramCreationData {
        directory: "",
        description: "Network diagram (network nodes, users, etc.)",
        constructors: &[
            ("empty", &((|no| format!("New Network diagram {}", no)) as DefaultNameF), &(new as DiagramConstructorF)),
            ("demo", &((|no| format!("Demo Network diagram {}", no)) as DefaultNameF), &(demo as DiagramConstructorF)),
        ],
    },
    deserializer: &(deserializer as DeserializeControllerF),
    clipboard_visualizer: &(draw_clipboard_elements::<NetworkDomain> as ShowClipboardF),
}}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum NetworkToolStage {
    Node {
        name: String,
        kind: NetworkNodeKind,
        operating_system: NetworkNodeOsFamily,
        background_color: MGlobalColor,
        with_edge_from: Option<ModelUuid>,
    },
    User {
        name: String,
        kind: NetworkUserKind,
        background_color: MGlobalColor,
        with_edge_from: Option<ModelUuid>,
    },
    File {
        name: String,
        kind: NetworkFileKind,
        background_color: MGlobalColor,
        with_edge_from: Option<ModelUuid>,
    },
    Location {
        name: String,
        kind: NetworkLocationKind,
        with_edge_from: Option<ModelUuid>,
    },
    AssociationStart {
        line_type: NetworkAssociationLineType,
        source_arrowhead: NetworkAssociationArrowheadType,
        target_arrowhead: NetworkAssociationArrowheadType,
        color: MGlobalColor,
    },
    AssociationEnd,
    ContainerStart {
        name: String,
    },
    ContainerEnd,
    Note {
        text: String,
        align: egui::Align2,
        background_color: MGlobalColor,
        with_edge_from: Option<ModelUuid>,
    },
}

enum PartialNetworkElement {
    None,
    Some(NetworkElementView),
    Association {
        source: NetworkElement,
        dest: Option<NetworkElement>,
    },
    Container {
        a: egui::Pos2,
        b: Option<egui::Pos2>,
    },
}

pub struct NaiveNetworkTool {
    uuid: uuid::Uuid,
    initial_stage: NetworkToolStage,
    current_stage: NetworkToolStage,
    result: PartialNetworkElement,
    event_lock: bool,
    is_spent: Option<bool>,
}

impl NaiveNetworkTool {
    fn try_spend(&mut self) {
        self.result = PartialNetworkElement::None;
        self.is_spent = self.is_spent.map(|_| true);
    }
}

const TARGETTABLE_COLOR: egui::Color32 = egui::Color32::from_rgba_premultiplied(0, 255, 0, 31);
const NON_TARGETTABLE_COLOR: egui::Color32 = egui::Color32::from_rgba_premultiplied(255, 0, 0, 31);

impl Tool<NetworkDomain> for NaiveNetworkTool {
    type Stage = NetworkToolStage;

    fn new(uuid: uuid::Uuid, initial_stage: NetworkToolStage, repeat: bool) -> Self {
        Self {
            uuid,
            current_stage: initial_stage.clone(),
            initial_stage,
            result: PartialNetworkElement::None,
            event_lock: false,
            is_spent: if repeat { None } else { Some(false) },
        }
    }
    fn initial_stage_uuid(&self) -> &uuid::Uuid {
        &self.uuid
    }
    fn repeats(&self) -> bool {
        self.is_spent.is_none()
    }
    fn is_spent(&self) -> bool {
        self.is_spent.is_some_and(|e| e)
    }

    fn targetting_for_section(
        &self,
        element: Result<NetworkElement, ERef<NetworkDiagram>>,
    ) -> egui::Color32 {
        match element {
            Err(_) | Ok(NetworkElement::Container(_)) => match self.current_stage {
                NetworkToolStage::Node { .. }
                | NetworkToolStage::User { .. }
                | NetworkToolStage::File { .. }
                | NetworkToolStage::Location { .. }
                | NetworkToolStage::ContainerStart { .. }
                | NetworkToolStage::ContainerEnd
                | NetworkToolStage::Note { .. } => TARGETTABLE_COLOR,
                NetworkToolStage::AssociationStart { .. } | NetworkToolStage::AssociationEnd => {
                    match element {
                        Err(_) => NON_TARGETTABLE_COLOR,
                        Ok(NetworkElement::Container(_)) => TARGETTABLE_COLOR,
                        _ => unreachable!(),
                    }
                }
            },
            Ok(
                NetworkElement::Node(_)
                | NetworkElement::User(_)
                | NetworkElement::File(_)
                | NetworkElement::Location(_)
                | NetworkElement::Note(_),
            ) => match self.current_stage {
                NetworkToolStage::AssociationStart { .. } | NetworkToolStage::AssociationEnd => {
                    TARGETTABLE_COLOR
                }
                NetworkToolStage::Node { .. }
                | NetworkToolStage::User { .. }
                | NetworkToolStage::File { .. }
                | NetworkToolStage::Location { .. }
                | NetworkToolStage::ContainerStart { .. }
                | NetworkToolStage::ContainerEnd
                | NetworkToolStage::Note { .. } => NON_TARGETTABLE_COLOR,
            },
            Ok(NetworkElement::Association(_)) => unreachable!(),
        }
    }
    fn draw_status_hint(
        &self,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        canvas: &mut dyn NhCanvas,
        pos: egui::Pos2,
    ) {
        match (&self.result, &self.initial_stage) {
            (PartialNetworkElement::Association { source, .. }, _) => {
                if let Some(source_view) = q.get_view_for(&source.uuid()) {
                    canvas.draw_line(
                        [source_view.position(), pos],
                        canvas::Stroke::new_dashed(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
            }
            (PartialNetworkElement::Container { a, .. }, _) => {
                canvas.draw_rectangle(
                    egui::Rect::from_two_pos(*a, pos),
                    egui::CornerRadius::ZERO,
                    egui::Color32::TRANSPARENT,
                    canvas::Stroke::new_dashed(1.0, egui::Color32::BLACK),
                    canvas::Highlight::NONE,
                );
            }
            (
                _,
                NetworkToolStage::Node {
                    with_edge_from: Some(source_uuid),
                    ..
                }
                | NetworkToolStage::User {
                    with_edge_from: Some(source_uuid),
                    ..
                }
                | NetworkToolStage::File {
                    with_edge_from: Some(source_uuid),
                    ..
                }
                | NetworkToolStage::Location {
                    with_edge_from: Some(source_uuid),
                    ..
                }
                | NetworkToolStage::Note {
                    with_edge_from: Some(source_uuid),
                    ..
                },
            ) => {
                if let Some(source_view) = q.get_view_for(source_uuid) {
                    canvas.draw_line(
                        [source_view.position(), pos],
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
            }
            _ => {}
        }
    }

    fn add_click(
        &mut self,
        element: Result<NetworkElement, ERef<NetworkDiagram>>,
        pos: egui::Pos2,
    ) {
        if self.event_lock {
            return;
        }

        macro_rules! standard_container {
            () => {
                Err(_) | Ok(NetworkElement::Container(_))
            };
        }

        match (element, &self.current_stage, &mut self.result) {
            (
                standard_container!(),
                NetworkToolStage::Node {
                    name,
                    kind,
                    operating_system,
                    background_color,
                    with_edge_from: _,
                },
                _,
            ) => {
                let (_, node_view) = new_network_node(
                    name.to_arc(),
                    *kind,
                    *operating_system,
                    pos,
                    *background_color,
                    true,
                );
                self.result = PartialNetworkElement::Some(node_view.into());
                self.event_lock = true;
            }
            (
                standard_container!(),
                NetworkToolStage::User {
                    name,
                    kind,
                    background_color,
                    with_edge_from: _,
                },
                _,
            ) => {
                let (_, user_view) =
                    new_network_user(name.to_arc(), *kind, pos, *background_color, true);
                self.result = PartialNetworkElement::Some(user_view.into());
                self.event_lock = true;
            }
            (
                standard_container!(),
                NetworkToolStage::File {
                    name,
                    kind,
                    background_color,
                    with_edge_from: _,
                },
                _,
            ) => {
                let (_, file_view) =
                    new_network_file(name.to_arc(), *kind, pos, *background_color, true);
                self.result = PartialNetworkElement::Some(file_view.into());
                self.event_lock = true;
            }
            (
                standard_container!(),
                NetworkToolStage::Location {
                    name,
                    kind,
                    with_edge_from: _,
                },
                _,
            ) => {
                let (_, view) = new_network_location(name.to_arc(), *kind, pos, true);
                self.result = PartialNetworkElement::Some(view.into());
                self.event_lock = true;
            }
            (standard_container!(), NetworkToolStage::ContainerStart { .. }, _) => {
                self.result = PartialNetworkElement::Container { a: pos, b: None };
                self.current_stage = NetworkToolStage::ContainerEnd;
                self.event_lock = true;
            }
            (
                standard_container!(),
                NetworkToolStage::ContainerEnd,
                PartialNetworkElement::Container { b, .. },
            ) => *b = Some(pos),
            (
                standard_container!(),
                NetworkToolStage::Note {
                    text,
                    align,
                    background_color,
                    with_edge_from: _,
                },
                _,
            ) => {
                let view = new_network_note(text.to_arc(), pos, *align, *background_color, true).1;
                self.result = PartialNetworkElement::Some(view.into());
                self.event_lock = true;
            }
            (
                Ok(
                    e @ (NetworkElement::Container(_)
                    | NetworkElement::Node(_)
                    | NetworkElement::User(_)
                    | NetworkElement::File(_)
                    | NetworkElement::Location(_)
                    | NetworkElement::Note(_)),
                ),
                cs,
                r,
            ) => match (cs, r) {
                (NetworkToolStage::AssociationStart { .. }, PartialNetworkElement::None) => {
                    self.result = PartialNetworkElement::Association {
                        source: e,
                        dest: None,
                    };
                    self.current_stage = NetworkToolStage::AssociationEnd;
                    self.event_lock = true;
                }
                (
                    NetworkToolStage::AssociationEnd,
                    PartialNetworkElement::Association { dest, .. },
                ) => {
                    *dest = Some(e);
                    self.event_lock = true;
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn try_flush(
        &mut self,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        preferred_container: &ViewUuid,
        preferred_bucket: BucketNoT,
        preferred_position: Option<PositionNoT>,
        commands: &mut Vec<
            InsensitiveCommand<
                <NetworkDomain as Domain>::OrdinalMovementT,
                <NetworkDomain as Domain>::AddCommandElementT,
                <NetworkDomain as Domain>::PropChangeT,
            >,
        >,
    ) -> Result<(), ()> {
        match &self.result {
            PartialNetworkElement::Some(element) => {
                let element = element.clone();
                let additional_edge = match &self.initial_stage {
                    NetworkToolStage::Node {
                        with_edge_from: Some(source_uuid),
                        ..
                    }
                    | NetworkToolStage::User {
                        with_edge_from: Some(source_uuid),
                        ..
                    }
                    | NetworkToolStage::File {
                        with_edge_from: Some(source_uuid),
                        ..
                    }
                    | NetworkToolStage::Location {
                        with_edge_from: Some(source_uuid),
                        ..
                    }
                    | NetworkToolStage::Note {
                        with_edge_from: Some(source_uuid),
                        ..
                    } if let Some(source) = q.get_view_for(source_uuid)
                        && let nearest_common_container = q
                            .find_container(&source.uuid(), |uuid, _| {
                                uuid == preferred_container
                                    || q.is_contained(preferred_container, uuid)
                            })
                            .map(|e| e.0)
                            .unwrap_or_else(|| q.get_root()) =>
                    {
                        let edge_view = new_network_association(
                            NetworkAssociationLineType::Solid,
                            (source.model(), source.clone()),
                            NetworkAssociationArrowheadType::None,
                            (element.model(), element.clone()),
                            NetworkAssociationArrowheadType::None,
                            MGlobalColor::None,
                        )
                        .1;
                        Some((nearest_common_container, edge_view))
                    }
                    _ => None,
                };

                self.try_spend();

                commands.push(InsensitiveCommand::HighlightAll(
                    false,
                    canvas::Highlight::SELECTED,
                ));
                commands.push(InsensitiveCommand::AddDependency {
                    target: *preferred_container,
                    bucket: preferred_bucket,
                    position: preferred_position,
                    element: element.into(),
                    into_model: true,
                });
                if let Some((parent, e)) = additional_edge {
                    commands.push(InsensitiveCommand::AddDependency {
                        target: parent,
                        bucket: 0,
                        position: None,
                        element: NetworkElementView::from(e).into(),
                        into_model: true,
                    });
                }
                Ok(())
            }
            PartialNetworkElement::Association {
                source,
                dest: Some(dest),
                ..
            } if let NetworkToolStage::AssociationStart {
                line_type,
                source_arrowhead,
                target_arrowhead,
                color,
            } = &self.initial_stage =>
            {
                let (source_uuid, target_uuid) = (*source.uuid(), *dest.uuid());
                if let Some(source_view_uuid) = q.get_viewuuid_for(&source_uuid)
                    && q.is_contained(&source_view_uuid, preferred_container)
                    && let Some(target_view_uuid) = q.get_viewuuid_for(&target_uuid)
                    && q.is_contained(&target_view_uuid, preferred_container)
                    && let Some(source_view) = q.get_view(&source_view_uuid)
                    && let Some(target_view) = q.get_view(&target_view_uuid)
                {
                    self.current_stage = self.initial_stage.clone();

                    let association_view = new_network_association(
                        *line_type,
                        (source.clone(), source_view),
                        *source_arrowhead,
                        (dest.clone(), target_view),
                        *target_arrowhead,
                        *color,
                    )
                    .1;

                    self.try_spend();
                    commands.push(InsensitiveCommand::HighlightAll(
                        false,
                        canvas::Highlight::SELECTED,
                    ));
                    commands.push(InsensitiveCommand::AddDependency {
                        target: *preferred_container,
                        bucket: preferred_bucket,
                        position: preferred_position,
                        element: NetworkElementView::from(association_view).into(),
                        into_model: true,
                    });
                    Ok(())
                } else {
                    Err(())
                }
            }
            PartialNetworkElement::Container { a, b: Some(b) }
                if let NetworkToolStage::ContainerStart { name } = &self.initial_stage =>
            {
                self.current_stage = self.initial_stage.clone();

                let container_view =
                    new_network_container(name.to_arc(), egui::Rect::from_two_pos(*a, *b), true).1;

                self.try_spend();
                commands.push(InsensitiveCommand::HighlightAll(
                    false,
                    canvas::Highlight::SELECTED,
                ));
                commands.push(InsensitiveCommand::AddDependency {
                    target: *preferred_container,
                    bucket: preferred_bucket,
                    position: preferred_position,
                    element: NetworkElementView::from(container_view).into(),
                    into_model: true,
                });
                Ok(())
            }
            _ => Err(()),
        }
    }

    fn reset_event_lock(&mut self) {
        self.event_lock = false;
    }
}

fn new_network_container(
    name: Arc<str>,
    bounds_rect: egui::Rect,
    request_focus: bool,
) -> (ERef<NetworkContainer>, ERef<PackageViewT>) {
    let container_model = ERef::new(NetworkContainer::new(ModelUuid::now_v7(), name, Vec::new()));
    let container_view =
        new_network_container_view(container_model.clone(), bounds_rect, request_focus);

    (container_model, container_view)
}
fn new_network_container_view(
    model: ERef<NetworkContainer>,
    bounds_rect: egui::Rect,
    request_focus: bool,
) -> ERef<PackageViewT> {
    let m = model.read();
    PackageView::new(
        ViewUuid::now_v7().into(),
        NetworkContainerAdapter {
            model: model.clone(),
            background_color: MGlobalColor::None,
            custom_image: UFOption::None,
            temporaries: NetworkContainerAdapterTemporaries {
                request_focus,
                name_buffer: m.name.to_string(),
                comment_buffer: m.comment.to_string(),
            },
        },
        Vec::new(),
        canvas::Highlight::from_selected(request_focus),
        bounds_rect,
    )
}

#[derive(
    Clone, serde::Serialize, nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize,
)]
pub struct NetworkContainerAdapter {
    #[nh_context_serde(entity)]
    model: ERef<NetworkContainer>,
    background_color: MGlobalColor,
    custom_image: UFOption<ResourceUuid>,

    #[serde(skip)]
    #[nh_context_serde(skip_and_default)]
    temporaries: NetworkContainerAdapterTemporaries,
}

#[derive(Clone, Default)]
struct NetworkContainerAdapterTemporaries {
    request_focus: bool,
    name_buffer: String,
    comment_buffer: String,
}

impl PackageAdapter<NetworkDomain> for NetworkContainerAdapter {
    fn model_section(&self) -> NetworkElement {
        self.model.clone().into()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }
    fn model_name(&self) -> Arc<str> {
        self.model.read().name.clone()
    }

    fn get_element_pos(&self, uuid: &ModelUuid) -> Option<(BucketNoT, PositionNoT)> {
        self.model.read().get_element_pos(uuid)
    }

    fn draw_area_or_get_props(
        &self,
        bounds_rect: egui::Rect,
        highlight: canvas::Highlight,
        _q: &<NetworkDomain as Domain>::QueryableT<'_>,
        gdc: &GlobalDrawingContext,
        _settings: &<NetworkDomain as Domain>::SettingsT,
        canvas: &mut dyn canvas::NhCanvas,
        _tool: &Option<(egui::Pos2, &<NetworkDomain as Domain>::ToolT)>,
    ) -> Result<(), (egui::Color32, canvas::Stroke)> {
        match &self.custom_image {
            UFOption::None => Err((
                gdc.global_colors
                    .get(&self.background_color)
                    .unwrap_or(egui::Color32::WHITE),
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            )),
            UFOption::Some(r) => {
                if let Some(img) = gdc.get_image_data(r) {
                    canvas.draw_image(bounds_rect, &img);
                }
                canvas.draw_rectangle(
                    bounds_rect,
                    egui::CornerRadius::ZERO,
                    egui::Color32::TRANSPARENT,
                    canvas::Stroke::new_solid(1.0, egui::Color32::TRANSPARENT),
                    highlight,
                );
                Ok(())
            }
        }
    }

    fn show_model_properties(
        &mut self,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) {
        if ui
            .labeled_text_edit_singleline2(
                "Name:",
                &mut self.temporaries.name_buffer,
                self.temporaries.request_focus,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::NameChange(self.temporaries.name_buffer.clone().into()),
            ));
        }
        self.temporaries.request_focus = false;

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.temporaries.comment_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CommentChange(self.temporaries.comment_buffer.clone().into()),
            ));
        }
    }
    fn show_view_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> Option<ColorChangeData> {
        ui.label("Background color:");
        let ccd =
            crate::common::controller::mglobalcolor_edit_button(gdc, ui, &self.background_color)
                .map(|e| (0, e).into());

        ui.label("Background image:");
        if let Some(e) = pick_custom_image(gdc, ui, &self.custom_image) {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CustomImageChange(e),
            ));
        }

        ccd
    }
    fn apply_change(
        &mut self,
        view_uuid: &ViewUuid,
        command: &InsensitiveCommand<
            NetworkOrdinalMovement,
            NetworkElementOrVertex,
            NetworkPropChange,
        >,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) {
        if let InsensitiveCommand::PropertyChange(_, property) = command {
            let mut model = self.model.write();
            match property {
                NetworkPropChange::NameChange(name) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::NameChange(model.name.clone()),
                    ));
                    model.name = name.clone();
                }
                NetworkPropChange::CommentChange(comment) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::CommentChange(model.comment.clone()),
                    ));
                    model.comment = comment.clone();
                }
                NetworkPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::ColorChange(ColorChangeData {
                            slot: 0,
                            color: self.background_color,
                        }),
                    ));
                    self.background_color = *color;
                }
                NetworkPropChange::CustomImageChange(ci) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::CustomImageChange(self.custom_image),
                    ));
                    self.custom_image = *ci;
                }
                _ => {}
            }
        }
    }
    fn refresh_buffers(&mut self) {
        let model = self.model.read();
        self.temporaries.name_buffer = model.name.to_string();
        self.temporaries.comment_buffer = model.comment.to_string();
    }

    fn deep_copy_init(
        &self,
        new_uuid: ModelUuid,
        m: &mut HashMap<ModelUuid, NetworkElement>,
    ) -> Self
    where
        Self: Sized,
    {
        let old_model = self.model.read();

        let model = if let Some(NetworkElement::Container(m)) = m.get(&old_model.uuid) {
            m.clone()
        } else {
            old_model.deep_copy_clone_inner(new_uuid, m)
        };
        Self {
            model,
            background_color: self.background_color,
            custom_image: self.custom_image,
            temporaries: self.temporaries.clone(),
        }
    }

    fn deep_copy_finish(&mut self, _m: &HashMap<ModelUuid, NetworkElement>) {}
}

fn element_button_rect(
    origin: egui::Pos2,
    ui_scale: f32,
    row_index: usize,
    column_index: usize,
) -> egui::Rect {
    const BUTTON_RADIUS: f32 = 8.0;
    let b_center = origin
        + egui::Vec2::new(
            (1.0 + 2.0 * column_index as f32) * BUTTON_RADIUS / ui_scale,
            (1.0 + 2.0 * row_index as f32) * BUTTON_RADIUS / ui_scale,
        );
    egui::Rect::from_center_size(b_center, egui::Vec2::splat(2.0 * BUTTON_RADIUS / ui_scale))
}
fn draw_element_button_rects(
    settings: &<NetworkDomain as Domain>::SettingsT,
    canvas: &mut dyn NhCanvas,
    origin: egui::Pos2,
    ui_scale: f32,
) {
    for (row_idx, col_idx, l, _f) in settings.element_buttons.iter() {
        let r = element_button_rect(origin, ui_scale, *row_idx, *col_idx);
        canvas.draw_rectangle(
            r,
            egui::CornerRadius::ZERO,
            egui::Color32::WHITE,
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            canvas::Highlight::NONE,
        );
        canvas.draw_text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            l,
            14.0 / ui_scale,
            egui::Color32::BLACK,
        );
    }
}
fn handle_element_button_click(
    settings: &<NetworkDomain as Domain>::SettingsT,
    origin: egui::Pos2,
    ui_scale: f32,
    click_pos: egui::Pos2,
) -> Option<&ElementButtonF> {
    for (row_idx, col_idx, _l, f) in settings.element_buttons.iter() {
        let r = element_button_rect(origin, ui_scale, *row_idx, *col_idx);
        if r.contains(click_pos) {
            return Some(f);
        }
    }
    None
}

fn pick_custom_image(
    gdc: &GlobalDrawingContext,
    ui: &mut egui::Ui,
    current_image: &UFOption<ResourceUuid>,
) -> Option<UFOption<ResourceUuid>> {
    let mut result = None;
    egui::ComboBox::from_id_salt("custom image")
        .selected_text(
            current_image
                .as_ref()
                .and_then(|e| gdc.raw_resources.get(e))
                .map(|e| e.0.clone())
                .unwrap_or_else(|| "None".to_owned()),
        )
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(!current_image.is_some(), "None")
                .clicked()
            {
                result = Some(UFOption::None);
            }
            for (k, img) in gdc.iter_images() {
                if ui
                    .selectable_label(*current_image == UFOption::Some(*k), img.0.clone())
                    .clicked()
                {
                    result = Some(UFOption::Some(*k));
                };
            }
        });
    result
}

fn new_network_node(
    name: Arc<str>,
    kind: NetworkNodeKind,
    operating_system: NetworkNodeOsFamily,
    position: egui::Pos2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> (ERef<NetworkNode>, ERef<NetworkNodeView>) {
    let model = ERef::new(NetworkNode::new(
        ModelUuid::now_v7(),
        name,
        kind,
        operating_system,
    ));
    let view = new_network_node_view(model.clone(), position, background_color, request_focus);
    (model, view)
}
fn new_network_node_view(
    model: ERef<NetworkNode>,
    position: egui::Pos2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> ERef<NetworkNodeView> {
    let m = model.read();
    ERef::new(NetworkNodeView {
        uuid: ViewUuid::now_v7().into(),
        model: model.clone(),

        temporaries: NetworkNodeViewTemporaries {
            request_focus,
            name_buffer: (*m.name).to_owned(),
            kind_buffer: m.kind,
            operating_system_buffer: m.operating_system,
            comment_buffer: (*m.comment).to_owned(),
            dragged_shape: None,
            highlight: canvas::Highlight::from_selected(request_focus),
        },
        position,
        bounds_rect: egui::Rect::from_pos(position),
        background_color,
        custom_image: UFOption::None,
    })
}

#[derive(nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
#[nh_context_serde(is_entity)]
pub struct NetworkNodeView {
    uuid: Arc<ViewUuid>,
    #[nh_context_serde(entity)]
    pub model: ERef<NetworkNode>,

    #[nh_context_serde(skip_and_default)]
    temporaries: NetworkNodeViewTemporaries,
    pub position: egui::Pos2,
    pub bounds_rect: egui::Rect,
    background_color: MGlobalColor,
    custom_image: UFOption<ResourceUuid>,
}

#[derive(Clone, Default)]
struct NetworkNodeViewTemporaries {
    request_focus: bool,
    name_buffer: String,
    kind_buffer: NetworkNodeKind,
    operating_system_buffer: NetworkNodeOsFamily,
    comment_buffer: String,

    dragged_shape: Option<NhShape>,
    highlight: canvas::Highlight,
}

impl Entity for NetworkNodeView {
    fn tagged_uuid(&self) -> EntityUuid {
        (*self.uuid).into()
    }
}

impl View for NetworkNodeView {
    fn uuid(&self) -> Arc<ViewUuid> {
        self.uuid.clone()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }
}

impl ElementController<NetworkElement> for NetworkNodeView {
    fn model(&self) -> NetworkElement {
        self.model.clone().into()
    }

    fn min_shape(&self) -> NhShape {
        NhShape::Rect {
            inner: self.bounds_rect,
        }
    }

    fn position(&self) -> egui::Pos2 {
        self.position
    }
}

impl ElementControllerGen2<NetworkDomain> for NetworkNodeView {
    fn show_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> PropertiesStatus<NetworkDomain> {
        if !self.temporaries.highlight.selected {
            return PropertiesStatus::NotShown;
        }

        ui.label("Model properties");

        if ui
            .labeled_text_edit_multiline2(
                "Name:",
                &mut self.temporaries.name_buffer,
                self.temporaries.request_focus,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::NameChange(self.temporaries.name_buffer.clone().into()),
            ));
        }
        self.temporaries.request_focus = false;

        ui.label("Kind:");
        egui::ComboBox::from_id_salt("node kind")
            .selected_text(self.temporaries.kind_buffer.as_str())
            .show_ui(ui, |ui| {
                for e in NetworkNodeKind::VARIANTS {
                    if ui
                        .selectable_value(&mut self.temporaries.kind_buffer, e, e.as_str())
                        .changed()
                    {
                        commands.push(InsensitiveCommand::PropertyChange(
                            q.selected_views(),
                            NetworkPropChange::NodeKindChange(self.temporaries.kind_buffer),
                        ));
                    }
                }
            });

        ui.label("Operating system:");
        egui::ComboBox::from_id_salt("node operating system")
            .selected_text(self.temporaries.operating_system_buffer.as_str())
            .show_ui(ui, |ui| {
                for e in NetworkNodeOsFamily::VARIANTS {
                    if ui
                        .selectable_value(
                            &mut self.temporaries.operating_system_buffer,
                            e,
                            e.as_str(),
                        )
                        .changed()
                    {
                        commands.push(InsensitiveCommand::PropertyChange(
                            q.selected_views(),
                            NetworkPropChange::NodeOsChange(
                                self.temporaries.operating_system_buffer,
                            ),
                        ));
                    }
                }
            });

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.temporaries.comment_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CommentChange(self.temporaries.comment_buffer.clone().into()),
            ));
        }

        ui.label("View properties");

        ui.horizontal(|ui| {
            let egui::Pos2 { mut x, mut y } = self.position;

            ui.label("x");
            if ui.add(egui::DragValue::new(&mut x).speed(1.0)).changed() {
                commands.push(InsensitiveCommand::MovePositional(
                    q.selected_views(),
                    egui::Vec2::new(x - self.position.x, 0.0),
                ));
            }
            ui.label("y");
            if ui.add(egui::DragValue::new(&mut y).speed(1.0)).changed() {
                commands.push(InsensitiveCommand::MovePositional(
                    q.selected_views(),
                    egui::Vec2::new(0.0, y - self.position.y),
                ));
            }
        });

        ui.label("Background color:");
        if let Some(new_color) =
            crate::common::controller::mglobalcolor_edit_button(gdc, ui, &self.background_color)
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::ColorChange((0, new_color).into()),
            ));
        }
        ui.label("Custom image:");
        if let Some(e) = pick_custom_image(gdc, ui, &self.custom_image) {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CustomImageChange(e),
            ));
        }

        PropertiesStatus::Shown
    }

    fn draw_in(
        &mut self,
        _q: &<NetworkDomain as Domain>::QueryableT<'_>,
        gdc: &GlobalDrawingContext,
        settings: &NetworkSettings,
        canvas: &mut dyn NhCanvas,
        tool: &Option<(egui::Pos2, &NaiveNetworkTool)>,
    ) -> TargettingStatus {
        const INNER_SIZE: egui::Vec2 = egui::Vec2::new(40.0, 40.0);
        const OUTER_SIZE: egui::Vec2 = egui::Vec2::new(50.0, 50.0);
        // Draw shape and text
        let inner_rect = egui::Rect::from_center_size(self.position, INNER_SIZE);
        canvas.draw_rectangle(
            inner_rect,
            egui::CornerRadius::ZERO,
            egui::Color32::TRANSPARENT,
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            self.temporaries.highlight,
        );
        canvas.draw_text(
            self.position + egui::Vec2::new(0.0, OUTER_SIZE.y / 2.0),
            egui::Align2::CENTER_TOP,
            &self.temporaries.name_buffer,
            canvas::CLASS_MIDDLE_FONT_SIZE,
            egui::Color32::BLACK,
        );
        self.bounds_rect = egui::Rect::from_center_size(self.position, OUTER_SIZE);
        let color = gdc.global_colors.get(&self.background_color);

        if let Some(e) = self
            .custom_image
            .as_ref()
            .and_then(|e| gdc.get_image_data(e))
        {
            canvas.draw_image(inner_rect, &e);
        } else {
            // draw icons based on kind
            match self.temporaries.kind_buffer {
                NetworkNodeKind::Cloud => {
                    const SIZE: egui::Vec2 = egui::Vec2::new(15.0, 8.0);
                    let color = color.unwrap_or(egui::Color32::from_rgb(0xD0, 0xED, 0xEB));
                    let stroke = canvas::Stroke::new_solid(1.0, egui::Color32::TRANSPARENT);
                    canvas.draw_rectangle(
                        inner_rect,
                        egui::CornerRadius::ZERO,
                        egui::Color32::WHITE.gamma_multiply(0.5),
                        stroke,
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_ellipse(
                        self.position + egui::Vec2::new(-5.0, -5.0),
                        egui::Vec2::new(10.0, 10.0),
                        color,
                        stroke,
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_ellipse(
                        self.position + egui::Vec2::new(5.0, -5.0),
                        egui::Vec2::new(5.0, 5.0),
                        color,
                        stroke,
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_ellipse(
                        self.position + egui::Vec2::new(5.0, 5.0),
                        SIZE,
                        color,
                        stroke,
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_ellipse(
                        self.position + egui::Vec2::new(-5.0, 5.0),
                        SIZE,
                        color,
                        stroke,
                        canvas::Highlight::NONE,
                    );
                }
                NetworkNodeKind::Firewall => {
                    let color = color.unwrap_or(egui::Color32::RED);
                    for e in 0..7 {
                        let r = egui::Rect::from_center_size(
                            inner_rect.center_top() + egui::Vec2::new(0.0, 5.0 + e as f32 * 5.0),
                            egui::Vec2::new(20.0, 5.0),
                        );
                        canvas.draw_rectangle(
                            r,
                            egui::CornerRadius::ZERO,
                            color,
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                        let modifier = if e % 2 == 0 {
                            egui::Vec2::new(-5.0, 0.0)
                        } else {
                            egui::Vec2::new(5.0, 0.0)
                        };
                        canvas.draw_line(
                            [r.center_top() + modifier, r.center_bottom() + modifier],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                }
                k @ (NetworkNodeKind::IntrusionPreventionSystem
                | NetworkNodeKind::LoadBalancer
                | NetworkNodeKind::Hub
                | NetworkNodeKind::Switch) => {
                    let color = color.unwrap_or(egui::Color32::from_rgb(0x08, 0xb8, 0xdb));
                    let inner_rect =
                        egui::Rect::from_center_size(self.position, egui::Vec2::splat(38.0));
                    canvas.draw_rectangle(
                        inner_rect,
                        egui::CornerRadius::ZERO,
                        color,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    match k {
                        NetworkNodeKind::IntrusionPreventionSystem => {
                            // two way arrows through a circle
                            let arrows_rect = inner_rect.shrink2((2.5, 15.0).into());
                            let s = canvas::Stroke::new_solid(1.0, egui::Color32::WHITE);
                            let h = canvas::Highlight::NONE;
                            canvas.draw_ellipse(
                                self.position,
                                egui::Vec2::splat(arrows_rect.width() * 0.3),
                                egui::Color32::WHITE,
                                s,
                                h,
                            );
                            canvas.draw_ellipse(
                                self.position,
                                egui::Vec2::splat(arrows_rect.width() * 0.3 - 2.0),
                                color,
                                s,
                                h,
                            );
                            for (p1, p2) in [
                                (arrows_rect.left_top(), arrows_rect.right_top()),
                                (arrows_rect.right_bottom(), arrows_rect.left_bottom()),
                            ] {
                                canvas.draw_rectangle(
                                    egui::Rect::from_two_pos(p1, p2).expand2((-2.0, 1.0).into()),
                                    egui::CornerRadius::ZERO,
                                    egui::Color32::WHITE,
                                    s,
                                    h,
                                );
                                let outward_angle = (p1.y - p2.y).atan2(p1.x - p2.x);
                                let [p3, p4] = [-35.0_f32, 35.0]
                                    .map(|e| e.to_radians() + outward_angle)
                                    .map(|a| p2 + egui::Vec2::new(a.cos(), a.sin()) * 5.0);
                                canvas.draw_polygon(vec![p2, p3, p4], egui::Color32::WHITE, s, h);
                            }
                        }
                        NetworkNodeKind::LoadBalancer => {
                            // full circle to empty circle to three arrows
                            const IN_ELLIPSE_RADIUS: egui::Vec2 = egui::Vec2::splat(3.0);
                            const ELLIPSE_RADIUS: egui::Vec2 = egui::Vec2::splat(4.0);
                            let s = canvas::Stroke::new_solid(2.0, egui::Color32::WHITE);
                            let h = canvas::Highlight::NONE;
                            let in_ellipse =
                                self.position - 3.0 * egui::Vec2::new(ELLIPSE_RADIUS.x, 0.0);
                            canvas.draw_ellipse(
                                in_ellipse,
                                IN_ELLIPSE_RADIUS,
                                egui::Color32::WHITE,
                                s,
                                h,
                            );
                            canvas.draw_ellipse(
                                self.position,
                                ELLIPSE_RADIUS,
                                egui::Color32::TRANSPARENT,
                                s,
                                h,
                            );
                            canvas.draw_line(
                                [in_ellipse, self.position + (-ELLIPSE_RADIUS.x, 0.0).into()],
                                s,
                                h,
                            );
                            const ARROW_RADIUS: f32 = 15.0;
                            for angle in [45.0_f32, 0.0_f32, -45.0_f32] {
                                let (sin, cos) =
                                    (angle.to_radians().sin(), angle.to_radians().cos());
                                let p1 = self.position
                                    + egui::Vec2::new(
                                        ELLIPSE_RADIUS.x * cos,
                                        ELLIPSE_RADIUS.y * sin,
                                    );
                                let p2 = self.position
                                    + egui::Vec2::new(ARROW_RADIUS * cos, ARROW_RADIUS * sin);
                                canvas.draw_line([p1, p2], s, h);
                                let outward_angle =
                                    (self.position.y - p2.y).atan2(self.position.x - p2.x);
                                let [p3, p4] = [-35.0_f32, 35.0]
                                    .map(|e| e.to_radians() + outward_angle)
                                    .map(|a| p2 + egui::Vec2::new(a.cos(), a.sin()) * 5.0);
                                canvas.draw_line([p2, p3], s, h);
                                canvas.draw_line([p2, p4], s, h);
                            }
                        }
                        NetworkNodeKind::Hub => {
                            // full circle with 8 arrows
                            const ELLIPSE_RADIUS: egui::Vec2 = egui::Vec2::splat(4.0);
                            const ARROW_RADIUS: f32 = 15.0;
                            let s = canvas::Stroke::new_solid(2.0, egui::Color32::WHITE);
                            let h = canvas::Highlight::NONE;
                            canvas.draw_ellipse(
                                self.position,
                                ELLIPSE_RADIUS,
                                egui::Color32::WHITE,
                                s,
                                h,
                            );
                            for angle in (0..360).step_by(45) {
                                let angle = angle as f32;
                                let (sin, cos) =
                                    (angle.to_radians().sin(), angle.to_radians().cos());
                                canvas.draw_line(
                                    [
                                        self.position,
                                        self.position
                                            + egui::Vec2::new(
                                                ARROW_RADIUS * cos,
                                                ARROW_RADIUS * sin,
                                            ),
                                    ],
                                    s,
                                    h,
                                );
                            }
                        }
                        NetworkNodeKind::Switch => {
                            // arrows in two rows
                            canvas.draw_text(
                                self.position,
                                egui::Align2::CENTER_BOTTOM,
                                "↗↗",
                                canvas::CLASS_MIDDLE_FONT_SIZE,
                                egui::Color32::WHITE,
                            );
                            canvas.draw_text(
                                self.position,
                                egui::Align2::CENTER_TOP,
                                "↙↙",
                                canvas::CLASS_MIDDLE_FONT_SIZE,
                                egui::Color32::WHITE,
                            );
                        }
                        _ => unreachable!(),
                    }
                }
                k @ (NetworkNodeKind::Router | NetworkNodeKind::WirelessRouter) => {
                    let color = color.unwrap_or(egui::Color32::from_rgb(0x08, 0xb8, 0xdb));
                    const RADIUS: f32 = 17.0;
                    canvas.draw_ellipse(
                        self.position,
                        egui::Vec2::splat(RADIUS),
                        color,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_text(
                        self.position,
                        egui::Align2::CENTER_BOTTOM,
                        "↘↗",
                        canvas::CLASS_MIDDLE_FONT_SIZE,
                        egui::Color32::WHITE,
                    );
                    canvas.draw_text(
                        self.position,
                        egui::Align2::CENTER_TOP,
                        "↙↖",
                        canvas::CLASS_MIDDLE_FONT_SIZE,
                        egui::Color32::WHITE,
                    );
                    match k {
                        NetworkNodeKind::Router => {}
                        NetworkNodeKind::WirelessRouter => {
                            let b = egui::Color32::BLACK;
                            let s = canvas::Stroke::new_solid(1.0, b);
                            let h = canvas::Highlight::NONE;
                            for e in [-RADIUS, RADIUS] {
                                let p = self.position + (e, 0.0).into();
                                let r1 = egui::Rect::from_two_pos(
                                    p,
                                    p - egui::Vec2::new(0.0, RADIUS / 2.0),
                                )
                                .expand(1.0);
                                canvas.draw_rectangle(r1, egui::CornerRadius::ZERO, b, s, h);
                                let p = r1.center_top();
                                let r2 = egui::Rect::from_two_pos(
                                    p,
                                    p - egui::Vec2::new(0.0, RADIUS / 3.0),
                                )
                                .expand(0.5);
                                canvas.draw_rectangle(r2, egui::CornerRadius::ZERO, b, s, h);
                                canvas.draw_ellipse(
                                    r2.center_top(),
                                    egui::Vec2::splat(1.0),
                                    b,
                                    s,
                                    h,
                                );
                            }
                        }
                        _ => unreachable!(),
                    }
                }
                NetworkNodeKind::Server => {
                    let color = color.unwrap_or(egui::Color32::WHITE);
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(18.0, -18.0),
                            self.position + egui::Vec2::new(-10.0, -18.0),
                            self.position + egui::Vec2::new(-18.0, -8.0),
                            self.position + egui::Vec2::new(10.0, -8.0),
                        ]
                        .to_vec(),
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(10.0, -8.0),
                            self.position + egui::Vec2::new(-18.0, -8.0),
                            self.position + egui::Vec2::new(-18.0, 18.0),
                            self.position + egui::Vec2::new(10.0, 18.0),
                        ]
                        .to_vec(),
                        color,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(10.0, -8.0),
                            self.position + egui::Vec2::new(10.0, 18.0),
                            self.position + egui::Vec2::new(18.0, 8.0),
                            self.position + egui::Vec2::new(18.0, -18.0),
                        ]
                        .to_vec(),
                        egui::Color32::GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(-7.0, -5.0),
                            self.position + egui::Vec2::new(-15.0, -5.0),
                            self.position + egui::Vec2::new(-15.0, 0.0),
                            self.position + egui::Vec2::new(-7.0, 0.0),
                        ]
                        .to_vec(),
                        egui::Color32::GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    for e in [3.0, 14.0] {
                        canvas.draw_line(
                            [
                                self.position + (-18.0, e).into(),
                                self.position + (10.0, e).into(),
                            ],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                }
                k @ (NetworkNodeKind::VirtualMachine | NetworkNodeKind::Workstation) => {
                    let color = color.unwrap_or(egui::Color32::LIGHT_BLUE);
                    let screen_rect =
                        egui::Rect::from_center_size(self.position, egui::Vec2::new(32.0, 18.0));
                    canvas.draw_rectangle(
                        screen_rect.expand(2.0),
                        egui::CornerRadius::ZERO,
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_rectangle(
                        screen_rect,
                        egui::CornerRadius::ZERO,
                        color,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_polygon(
                        [
                            screen_rect.center_bottom() + egui::Vec2::new(-8.0, 10.0),
                            screen_rect.center_bottom() + egui::Vec2::new(-4.0, 2.0),
                            screen_rect.center_bottom() + egui::Vec2::new(4.0, 2.0),
                            screen_rect.center_bottom() + egui::Vec2::new(8.0, 10.0),
                        ]
                        .to_vec(),
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    match k {
                        NetworkNodeKind::VirtualMachine => {
                            let c = screen_rect.center();
                            const S: f32 = 5.0;
                            const R: f32 = 0.6;
                            canvas.draw_polygon(
                                [
                                    c + (0.0, -S).into(),
                                    c + (S, -R * S).into(),
                                    c + (S, R * S).into(),
                                    c + (0.0, S).into(),
                                    c + (-S, R * S).into(),
                                    c + (-S, -R * S).into(),
                                ]
                                .to_vec(),
                                egui::Color32::TRANSPARENT,
                                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                                canvas::Highlight::NONE,
                            );
                            let c2 = egui::Pos2::new(c.x, c.y + S - 2.0 * R * S);
                            for e in [(S, -R * S), (0.0, S), (-S, -R * S)] {
                                canvas.draw_line(
                                    [c2, c + e.into()],
                                    canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                                    canvas::Highlight::NONE,
                                );
                            }
                        }
                        NetworkNodeKind::Workstation => {}
                        _ => unreachable!(),
                    }
                }
                NetworkNodeKind::IpPhone => {
                    let color = color.unwrap_or(egui::Color32::LIGHT_BLUE);
                    let box_rect =
                        egui::Rect::from_center_size(self.position, egui::Vec2::new(32.0, 18.0));
                    canvas.draw_rectangle(
                        box_rect,
                        egui::CornerRadius::ZERO,
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    let handset_rect =
                        egui::Rect::from_center_size(self.position, egui::Vec2::new(8.0, 16.0))
                            .translate((-10.0, 0.0).into());
                    canvas.draw_rectangle(
                        handset_rect,
                        egui::CornerRadius::ZERO,
                        egui::Color32::GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    let screen_rect =
                        egui::Rect::from_center_size(self.position, egui::Vec2::new(16.0, 6.0))
                            .translate((6.0, -5.0).into());
                    canvas.draw_rectangle(
                        screen_rect,
                        egui::CornerRadius::ZERO,
                        color,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    let keyboard_rect =
                        egui::Rect::from_center_size(self.position, egui::Vec2::new(16.0, 8.0))
                            .translate((6.0, 4.0).into());
                    canvas.draw_rectangle(
                        keyboard_rect,
                        egui::CornerRadius::ZERO,
                        egui::Color32::GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    for e in ((keyboard_rect.min.x as i32)..(keyboard_rect.max.x as i32)).step_by(2)
                    {
                        canvas.draw_line(
                            [
                                egui::Pos2::new(e as f32, keyboard_rect.min.y),
                                egui::Pos2::new(e as f32, keyboard_rect.max.y),
                            ],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                    for e in ((keyboard_rect.min.y as i32)..(keyboard_rect.max.y as i32)).step_by(2)
                    {
                        canvas.draw_line(
                            [
                                egui::Pos2::new(keyboard_rect.min.x, e as f32),
                                egui::Pos2::new(keyboard_rect.max.x, e as f32),
                            ],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                }
                NetworkNodeKind::Printer => {
                    let color = color.unwrap_or(egui::Color32::LIGHT_GRAY);
                    let s = canvas::Stroke::new_solid(1.0, egui::Color32::BLACK);
                    let h = canvas::Highlight::NONE;
                    const WIDTH_A2: f32 = 12.0;
                    const WIDTH_B2: f32 = 16.0;
                    const WIDTH_C2: f32 = 16.0;
                    const HEIGHT_A: f32 = 9.0;
                    const HEIGHT_B: f32 = 11.0;
                    // Box
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(WIDTH_A2, -HEIGHT_A),
                            self.position + egui::Vec2::new(WIDTH_B2, 0.0),
                            self.position + egui::Vec2::new(-WIDTH_B2, 0.0),
                            self.position + egui::Vec2::new(-WIDTH_A2, -HEIGHT_A),
                        ]
                        .to_vec(),
                        color,
                        s,
                        h,
                    );
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(WIDTH_B2, 0.0),
                            self.position + egui::Vec2::new(WIDTH_C2, HEIGHT_B),
                            self.position + egui::Vec2::new(-WIDTH_C2, HEIGHT_B),
                            self.position + egui::Vec2::new(-WIDTH_B2, 0.0),
                        ]
                        .to_vec(),
                        color,
                        s,
                        h,
                    );
                    // Paper
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(WIDTH_A2 / 2.0, -2.0 * HEIGHT_A),
                            self.position + egui::Vec2::new(WIDTH_A2 / 2.0, -HEIGHT_A / 2.0),
                            self.position + egui::Vec2::new(-WIDTH_A2 / 2.0, -HEIGHT_A / 2.0),
                            self.position + egui::Vec2::new(-WIDTH_A2 / 2.0, -2.0 * HEIGHT_A),
                        ]
                        .to_vec(),
                        egui::Color32::WHITE,
                        s,
                        h,
                    );
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(WIDTH_C2 * 0.4, HEIGHT_B / 2.0),
                            self.position + egui::Vec2::new(WIDTH_C2 * 0.6, 1.5 * HEIGHT_B),
                            self.position + egui::Vec2::new(-WIDTH_C2 * 0.6, 1.5 * HEIGHT_B),
                            self.position + egui::Vec2::new(-WIDTH_C2 * 0.4, HEIGHT_B / 2.0),
                        ]
                        .to_vec(),
                        egui::Color32::WHITE,
                        s,
                        h,
                    );
                }
                NetworkNodeKind::Laptop => {
                    let color = color.unwrap_or(egui::Color32::LIGHT_BLUE);
                    let screen_rect = egui::Rect::from_two_pos(
                        self.position + egui::Vec2::new(-13.0, -15.0),
                        self.position + egui::Vec2::new(13.0, -2.0),
                    );
                    canvas.draw_rectangle(
                        screen_rect.expand(2.0),
                        egui::CornerRadius::ZERO,
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_rectangle(
                        screen_rect,
                        egui::CornerRadius::ZERO,
                        color,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    let keyboard_top_left = screen_rect.left_bottom() + egui::Vec2::new(-2.0, 2.0);
                    let keyboard_top_right = screen_rect.right_bottom() + egui::Vec2::new(2.0, 2.0);
                    let keyboard_bottom_right =
                        inner_rect.right_bottom() + egui::Vec2::new(-2.0, -2.0);
                    let keyboard_bottom_left =
                        inner_rect.left_bottom() + egui::Vec2::new(2.0, -2.0);
                    canvas.draw_polygon(
                        [
                            keyboard_bottom_left,
                            keyboard_top_left,
                            keyboard_top_right,
                            keyboard_bottom_right,
                        ]
                        .to_vec(),
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    let keyboard_top_left = keyboard_top_left + egui::Vec2::new(2.0, 2.0);
                    let keyboard_top_right = keyboard_top_right + egui::Vec2::new(-2.0, 2.0);
                    let keyboard_bottom_right = keyboard_bottom_right + egui::Vec2::new(-2.5, -2.0);
                    let keyboard_bottom_left = keyboard_bottom_left + egui::Vec2::new(2.5, -2.0);
                    canvas.draw_polygon(
                        [
                            keyboard_bottom_left,
                            keyboard_top_left,
                            keyboard_top_right,
                            keyboard_bottom_right,
                        ]
                        .to_vec(),
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    const KEYS_X: usize = 10;
                    let sliver_x_top = (keyboard_top_right.x - keyboard_top_left.x) / KEYS_X as f32;
                    let sliver_x_bottom =
                        (keyboard_bottom_right.x - keyboard_bottom_left.x) / KEYS_X as f32;
                    for e in (1..KEYS_X).map(|e| e as f32) {
                        canvas.draw_line(
                            [
                                (keyboard_top_left.x + e * sliver_x_top, keyboard_top_left.y)
                                    .into(),
                                (
                                    keyboard_bottom_left.x + e * sliver_x_bottom,
                                    keyboard_bottom_left.y,
                                )
                                    .into(),
                            ],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                }
                NetworkNodeKind::CellularPhone => {
                    let color = color.unwrap_or(egui::Color32::LIGHT_BLUE);
                    let body_rect =
                        egui::Rect::from_center_size(self.position, (22.0, 36.0).into());
                    let screen_rect = egui::Rect::from_center_size(
                        self.position + (0.0, -8.0).into(),
                        (16.0, 14.0).into(),
                    );
                    let keyboard_rect = egui::Rect::from_center_size(
                        self.position + (0.0, 8.0).into(),
                        (16.0, 14.0).into(),
                    );
                    canvas.draw_rectangle(
                        body_rect,
                        egui::CornerRadius::ZERO,
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_rectangle(
                        screen_rect,
                        egui::CornerRadius::ZERO,
                        color,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_rectangle(
                        keyboard_rect,
                        egui::CornerRadius::ZERO,
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    let sliver_x = keyboard_rect.width() / 3.0;
                    for e in [1.0, 2.0] {
                        canvas.draw_line(
                            [
                                (keyboard_rect.left() + e * sliver_x, keyboard_rect.top()).into(),
                                (keyboard_rect.left() + e * sliver_x, keyboard_rect.bottom())
                                    .into(),
                            ],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                    let sliver_y = keyboard_rect.height() / 4.0;
                    for e in [1.0, 2.0, 3.0] {
                        canvas.draw_line(
                            [
                                (keyboard_rect.left(), keyboard_rect.top() + e * sliver_y).into(),
                                (keyboard_rect.right(), keyboard_rect.top() + e * sliver_y).into(),
                            ],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                }
                NetworkNodeKind::Smartphone => {
                    let color = color.unwrap_or(egui::Color32::LIGHT_BLUE);
                    let screen_rect =
                        egui::Rect::from_center_size(self.position, egui::Vec2::new(18.0, 32.0));
                    canvas.draw_rectangle(
                        screen_rect.expand(2.0),
                        egui::CornerRadius::ZERO,
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_rectangle(
                        screen_rect,
                        egui::CornerRadius::ZERO,
                        color,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
                NetworkNodeKind::UsbDrive => {
                    let color = color.unwrap_or(egui::Color32::LIGHT_BLUE);
                    let body_rect = egui::Rect::from_two_pos(
                        self.position + egui::Vec2::new(-8.0, 18.0),
                        self.position + egui::Vec2::new(8.0, -8.0),
                    );
                    canvas.draw_rectangle(
                        body_rect,
                        egui::CornerRadius::ZERO,
                        color,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_rectangle(
                        egui::Rect::from_two_pos(
                            self.position + egui::Vec2::new(-5.0, -8.0),
                            self.position + egui::Vec2::new(5.0, -18.0),
                        ),
                        egui::CornerRadius::ZERO,
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    for e in [-1.0, 1.0] {
                        canvas.draw_rectangle(
                            egui::Rect::from_two_pos(
                                self.position + egui::Vec2::new(e * 3.0, -12.0),
                                self.position + egui::Vec2::new(e * 1.0, -14.0),
                            ),
                            egui::CornerRadius::ZERO,
                            egui::Color32::BLACK,
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                    let logo1 = body_rect.center() + (0.0, 6.0).into();
                    let logo2 = body_rect.center() + (-3.0, -0.0).into();
                    let logo3 = body_rect.center() + (0.0, -7.0).into();
                    let logo4 = body_rect.center() + (3.0, -3.0).into();
                    canvas.draw_ellipse(
                        logo1,
                        egui::Vec2::splat(2.0),
                        egui::Color32::BLACK,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_ellipse(
                        logo2,
                        egui::Vec2::splat(1.0),
                        egui::Color32::BLACK,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_polygon(
                        [logo3, logo3 + (1.0, 1.5).into(), logo3 + (-1.0, 1.5).into()].to_vec(),
                        egui::Color32::BLACK,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_rectangle(
                        egui::Rect::from_center_size(logo4, egui::Vec2::splat(2.0)),
                        egui::CornerRadius::ZERO,
                        egui::Color32::BLACK,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    for p2 in [logo2, logo3, logo4] {
                        canvas.draw_line(
                            [logo1, p2],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                }
                NetworkNodeKind::OpticalMedia => {
                    let color = color.unwrap_or(egui::Color32::LIGHT_YELLOW);
                    let outer_radius: f32 = inner_rect.width() / 2.0;
                    let middle_radius: f32 = inner_rect.width() / 4.0;
                    let inner_radius: f32 = inner_rect.width() / 8.0;
                    const SAMPLES: usize = 20;

                    let dtheta = std::f32::consts::TAU / SAMPLES as f32;
                    for (outer_r, inner_r, color) in [
                        (outer_radius, middle_radius, color),
                        (middle_radius, inner_radius, egui::Color32::LIGHT_GRAY),
                    ] {
                        for i in 0..SAMPLES {
                            let t0 = i as f32 * dtheta;
                            let t1 = (i + 1) as f32 * dtheta;

                            canvas.draw_polygon(
                                [(outer_r, t0), (outer_r, t1), (inner_r, t1), (inner_r, t0)]
                                    .iter()
                                    .map(|(r, t)| self.position + (r * t.cos(), r * t.sin()).into())
                                    .collect(),
                                color,
                                canvas::Stroke::new_solid(0.0, egui::Color32::TRANSPARENT),
                                canvas::Highlight::NONE,
                            );
                        }
                    }
                    for e in [outer_radius, middle_radius, inner_radius] {
                        canvas.draw_ellipse(
                            self.position,
                            egui::Vec2::splat(e),
                            egui::Color32::TRANSPARENT,
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                }
            }
        }

        // Draw buttons
        if let Some(ui_scale) = canvas
            .ui_scale()
            .filter(|_| self.temporaries.highlight.selected)
        {
            draw_element_button_rects(settings, canvas, self.bounds_rect.right_top(), ui_scale);
        }

        // Draw targetting rectangle
        if canvas.ui_scale().is_some()
            && let Some(t) = tool
                .as_ref()
                .filter(|e| self.min_shape().contains(e.0))
                .map(|e| e.1)
        {
            canvas.draw_rectangle(
                egui::Rect::from_center_size(self.position, INNER_SIZE),
                egui::CornerRadius::ZERO,
                t.targetting_for_section(Ok(self.model())),
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            TargettingStatus::Drawn
        } else {
            TargettingStatus::NotDrawn
        }
    }

    fn handle_event(
        &mut self,
        event: InputEvent,
        ehc: &EventHandlingContext,
        settings: &<NetworkDomain as Domain>::SettingsT,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        tool: &mut Option<NaiveNetworkTool>,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> EventHandlingStatus {
        match event {
            InputEvent::MouseDown(pos) => {
                if !self.min_shape().contains(pos) {
                    return EventHandlingStatus::NotHandled;
                }
                self.temporaries.dragged_shape = Some(self.min_shape());
                EventHandlingStatus::HandledByElement
            }
            InputEvent::MouseUp(_) => {
                if self.temporaries.dragged_shape.is_some() {
                    self.temporaries.dragged_shape = None;
                    EventHandlingStatus::HandledByElement
                } else {
                    EventHandlingStatus::NotHandled
                }
            }
            InputEvent::Click(pos)
                if self.temporaries.highlight.selected
                    && let Some(f) = handle_element_button_click(
                        settings,
                        self.bounds_rect.right_top(),
                        ehc.ui_scale,
                        pos,
                    ) =>
            {
                let (initial_stage, current_stage, result, event_lock) =
                    f(self.model.clone().into());
                *tool = Some(NaiveNetworkTool {
                    uuid: uuid::Uuid::nil(),
                    initial_stage,
                    current_stage,
                    result,
                    event_lock,
                    is_spent: Some(false),
                });
                EventHandlingStatus::HandledByContainer
            }
            InputEvent::Click(pos) if self.min_shape().contains(pos) => {
                if let Some(tool) = tool {
                    tool.add_click(Ok(self.model()), pos);
                }

                EventHandlingStatus::HandledByElement
            }
            InputEvent::Drag { delta, .. } if self.temporaries.dragged_shape.is_some() => {
                let translated_real_shape =
                    self.temporaries.dragged_shape.unwrap().translate(delta);
                self.temporaries.dragged_shape = Some(translated_real_shape);
                let coerced_pos = if self.temporaries.highlight.selected {
                    ehc.snap_manager.coerce(translated_real_shape, |e| {
                        !ehc.all_elements
                            .get(e)
                            .is_some_and(|e| *e != SelectionStatus::NotSelected)
                    })
                } else {
                    ehc.snap_manager
                        .coerce(translated_real_shape, |e| *e != *self.uuid)
                };
                let coerced_delta = coerced_pos - self.position;

                if self.temporaries.highlight.selected {
                    commands.push(InsensitiveCommand::MovePositional(
                        q.selected_views(),
                        coerced_delta,
                    ));
                } else {
                    commands.push(InsensitiveCommand::MovePositional(
                        std::iter::once(*self.uuid).collect(),
                        coerced_delta,
                    ));
                }

                EventHandlingStatus::HandledByElement
            }
            _ => EventHandlingStatus::NotHandled,
        }
    }

    fn apply_command(
        &mut self,
        _diagram_model: &ERef<NetworkDiagram>,
        command: &InsensitiveCommand<
            NetworkOrdinalMovement,
            NetworkElementOrVertex,
            NetworkPropChange,
        >,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
        affected_models: &mut HashSet<ModelUuid>,
    ) {
        match command {
            InsensitiveCommand::HighlightAll(set, h) => {
                self.temporaries.highlight = self.temporaries.highlight.combine(*set, *h);
            }
            InsensitiveCommand::HighlightSpecific(uuids, set, h) => {
                if uuids.contains(&*self.uuid) {
                    self.temporaries.highlight = self.temporaries.highlight.combine(*set, *h);
                }
            }
            InsensitiveCommand::SelectByDrag(rect, retain) => {
                self.temporaries.highlight.selected = (self.temporaries.highlight.selected
                    && *retain)
                    || self.min_shape().is_contained_within(*rect);
            }
            InsensitiveCommand::MovePositional(uuids, _) if !uuids.contains(&*self.uuid) => {}
            InsensitiveCommand::MovePositional(_, delta)
            | InsensitiveCommand::MovePositionalAll(delta) => {
                self.position += *delta;
                undo_accumulator.push(InsensitiveCommand::MovePositional(
                    std::iter::once(*self.uuid).collect(),
                    -*delta,
                ));
            }
            InsensitiveCommand::ResizeElementsBy(..)
            | InsensitiveCommand::ResizeElementTo(..)
            | InsensitiveCommand::DeleteSpecificElements(..)
            | InsensitiveCommand::AddDependency { .. }
            | InsensitiveCommand::RemoveDependency { .. }
            | InsensitiveCommand::ArrangeSpecificElements(..)
            | InsensitiveCommand::MoveOrdinal(..) => {}
            InsensitiveCommand::PropertyChange(uuids, property) => {
                if uuids.contains(&*self.uuid) {
                    affected_models.insert(*self.model.read().uuid);
                    let mut model = self.model.write();
                    match property {
                        NetworkPropChange::NameChange(name) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::NameChange(model.name.clone()),
                            ));
                            model.name = name.clone();
                        }
                        NetworkPropChange::NodeKindChange(kind) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::NodeKindChange(model.kind),
                            ));
                            model.kind = *kind;
                        }
                        NetworkPropChange::NodeOsChange(os) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::NodeOsChange(model.operating_system),
                            ));
                            model.operating_system = *os;
                        }
                        NetworkPropChange::CommentChange(comment) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::CommentChange(model.comment.clone()),
                            ));
                            model.comment = comment.clone();
                        }
                        NetworkPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::ColorChange(ColorChangeData {
                                    slot: 0,
                                    color: self.background_color,
                                }),
                            ));
                            self.background_color = *color;
                        }
                        NetworkPropChange::CustomImageChange(ci) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::CustomImageChange(self.custom_image),
                            ));
                            self.custom_image = *ci;
                        }
                        _ => {}
                    }
                }
            }
            InsensitiveCommand::Macro(..) => unreachable!(),
        }
    }
    fn refresh_buffers(&mut self) {
        let model = self.model.read();
        self.temporaries.name_buffer = model.name.to_string();
        self.temporaries.kind_buffer = model.kind;
        self.temporaries.operating_system_buffer = model.operating_system;
        self.temporaries.comment_buffer = model.comment.to_string();
    }

    fn head_count(
        &mut self,
        _flattened_views: &mut HashMap<ViewUuid, (NetworkElementView, ViewUuid)>,
        flattened_views_status: &mut HashMap<ViewUuid, SelectionStatus>,
        flattened_represented_models: &mut HashMap<ModelUuid, ViewUuid>,
    ) {
        flattened_views_status.insert(*self.uuid(), self.temporaries.highlight.selected.into());
        flattened_represented_models.insert(*self.model_uuid(), *self.uuid);
    }

    fn deep_copy_clone(
        &self,
        uuid_present: &dyn Fn(&ViewUuid) -> bool,
        tlc: &mut HashMap<ViewUuid, NetworkElementView>,
        c: &mut HashMap<ViewUuid, NetworkElementView>,
        m: &mut HashMap<ModelUuid, NetworkElement>,
    ) {
        let old_model = self.model.read();

        let (view_uuid, model_uuid) = if uuid_present(&self.uuid) {
            (ViewUuid::now_v7(), ModelUuid::now_v7())
        } else {
            (*self.uuid, *old_model.uuid)
        };

        let modelish = if let Some(NetworkElement::Node(m)) = m.get(&old_model.uuid) {
            m.clone()
        } else {
            old_model.deep_copy_clone_inner(model_uuid, m)
        };

        let cloneish = ERef::new(Self {
            uuid: view_uuid.into(),
            model: modelish,
            temporaries: self.temporaries.clone(),
            position: self.position,
            bounds_rect: self.bounds_rect,
            background_color: self.background_color,
            custom_image: self.custom_image,
        });
        tlc.insert(view_uuid, cloneish.clone().into());
        c.insert(*self.uuid, cloneish.clone().into());
    }
}

fn new_network_user(
    name: Arc<str>,
    kind: NetworkUserKind,
    position: egui::Pos2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> (ERef<NetworkUser>, ERef<NetworkUserView>) {
    let user_model = ERef::new(NetworkUser::new(ModelUuid::now_v7(), name, kind));
    let user_view = new_network_user_view(
        user_model.clone(),
        position,
        background_color,
        request_focus,
    );
    (user_model, user_view)
}
fn new_network_user_view(
    model: ERef<NetworkUser>,
    position: egui::Pos2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> ERef<NetworkUserView> {
    let m = model.read();
    ERef::new(NetworkUserView {
        uuid: ViewUuid::now_v7().into(),
        model: model.clone(),

        temporaries: NetworkUserViewTemporaries {
            request_focus,
            name_buffer: (*m.name).to_owned(),
            kind_buffer: m.kind,
            comment_buffer: (*m.comment).to_owned(),
            dragged_shape: None,
            highlight: canvas::Highlight::from_selected(request_focus),
        },
        position,
        bounds_rect: egui::Rect::from_pos(position),
        background_color,
        custom_image: UFOption::None,
    })
}

#[derive(nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
#[nh_context_serde(is_entity)]
pub struct NetworkUserView {
    uuid: Arc<ViewUuid>,
    #[nh_context_serde(entity)]
    pub model: ERef<NetworkUser>,

    #[nh_context_serde(skip_and_default)]
    temporaries: NetworkUserViewTemporaries,
    pub position: egui::Pos2,
    pub bounds_rect: egui::Rect,
    background_color: MGlobalColor,
    custom_image: UFOption<ResourceUuid>,
}

#[derive(Clone, Default)]
struct NetworkUserViewTemporaries {
    request_focus: bool,
    name_buffer: String,
    kind_buffer: NetworkUserKind,
    comment_buffer: String,

    dragged_shape: Option<NhShape>,
    highlight: canvas::Highlight,
}

impl Entity for NetworkUserView {
    fn tagged_uuid(&self) -> EntityUuid {
        (*self.uuid).into()
    }
}

impl View for NetworkUserView {
    fn uuid(&self) -> Arc<ViewUuid> {
        self.uuid.clone()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }
}

impl ElementController<NetworkElement> for NetworkUserView {
    fn model(&self) -> NetworkElement {
        self.model.clone().into()
    }

    fn min_shape(&self) -> NhShape {
        NhShape::Rect {
            inner: self.bounds_rect,
        }
    }

    fn position(&self) -> egui::Pos2 {
        self.position
    }
}

impl ElementControllerGen2<NetworkDomain> for NetworkUserView {
    fn show_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> PropertiesStatus<NetworkDomain> {
        if !self.temporaries.highlight.selected {
            return PropertiesStatus::NotShown;
        }

        ui.label("Model properties");

        if ui
            .labeled_text_edit_multiline2(
                "Name:",
                &mut self.temporaries.name_buffer,
                self.temporaries.request_focus,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::NameChange(self.temporaries.name_buffer.clone().into()),
            ));
        }
        self.temporaries.request_focus = false;

        ui.label("Kind:");
        egui::ComboBox::from_id_salt("user kind")
            .selected_text(self.temporaries.kind_buffer.as_str())
            .show_ui(ui, |ui| {
                for e in NetworkUserKind::VARIANTS {
                    if ui
                        .selectable_value(&mut self.temporaries.kind_buffer, e, e.as_str())
                        .changed()
                    {
                        commands.push(InsensitiveCommand::PropertyChange(
                            q.selected_views(),
                            NetworkPropChange::UserKindChange(self.temporaries.kind_buffer),
                        ));
                    }
                }
            });

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.temporaries.comment_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CommentChange(self.temporaries.comment_buffer.clone().into()),
            ));
        }

        ui.label("View properties");

        ui.horizontal(|ui| {
            let egui::Pos2 { mut x, mut y } = self.position;

            ui.label("x");
            if ui.add(egui::DragValue::new(&mut x).speed(1.0)).changed() {
                commands.push(InsensitiveCommand::MovePositional(
                    q.selected_views(),
                    egui::Vec2::new(x - self.position.x, 0.0),
                ));
            }
            ui.label("y");
            if ui.add(egui::DragValue::new(&mut y).speed(1.0)).changed() {
                commands.push(InsensitiveCommand::MovePositional(
                    q.selected_views(),
                    egui::Vec2::new(0.0, y - self.position.y),
                ));
            }
        });

        ui.label("Background color:");
        if let Some(new_color) =
            crate::common::controller::mglobalcolor_edit_button(gdc, ui, &self.background_color)
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::ColorChange((0, new_color).into()),
            ));
        }
        ui.label("Custom image:");
        if let Some(e) = pick_custom_image(gdc, ui, &self.custom_image) {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CustomImageChange(e),
            ));
        }

        PropertiesStatus::Shown
    }
    fn draw_in(
        &mut self,
        _q: &<NetworkDomain as Domain>::QueryableT<'_>,
        gdc: &GlobalDrawingContext,
        settings: &NetworkSettings,
        canvas: &mut dyn NhCanvas,
        tool: &Option<(egui::Pos2, &NaiveNetworkTool)>,
    ) -> TargettingStatus {
        const INNER_SIZE: egui::Vec2 = egui::Vec2::new(40.0, 40.0);
        const OUTER_SIZE: egui::Vec2 = egui::Vec2::new(50.0, 50.0);
        // Draw shape and text
        let inner_rect = egui::Rect::from_center_size(self.position, INNER_SIZE);
        let background_color = gdc
            .global_colors
            .get(&self.background_color)
            .unwrap_or(egui::Color32::WHITE);
        canvas.draw_rectangle(
            inner_rect,
            egui::CornerRadius::ZERO,
            egui::Color32::TRANSPARENT,
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            self.temporaries.highlight,
        );
        canvas.draw_ellipse(
            self.position + egui::Vec2::new(0.0, -5.0),
            INNER_SIZE / 4.0,
            background_color,
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            canvas::Highlight::NONE,
        );
        canvas.draw_polygon(
            [
                inner_rect.left_bottom(),
                inner_rect.left_center() + egui::Vec2::new(7.0, 5.0),
                inner_rect.center() + egui::Vec2::new(-5.0, 7.0),
                inner_rect.center() + egui::Vec2::new(5.0, 7.0),
                inner_rect.right_center() + egui::Vec2::new(-7.0, 5.0),
                inner_rect.right_bottom(),
            ]
            .to_vec(),
            background_color,
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            canvas::Highlight::NONE,
        );

        if let Some(e) = self
            .custom_image
            .as_ref()
            .and_then(|e| gdc.get_image_data(e))
        {
            canvas.draw_image(inner_rect, &e);
        } else {
            match self.temporaries.kind_buffer {
                NetworkUserKind::Normal => {}
                NetworkUserKind::Sysadmin => {
                    let screen_rect = egui::Rect::from_two_pos(
                        inner_rect.left_bottom() + egui::Vec2::new(4.0, -10.0),
                        inner_rect.center() + egui::Vec2::new(-6.0, 5.0),
                    );
                    canvas.draw_rectangle(
                        screen_rect.expand(2.0),
                        egui::CornerRadius::ZERO,
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_rectangle(
                        screen_rect,
                        egui::CornerRadius::ZERO,
                        egui::Color32::LIGHT_BLUE,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_polygon(
                        [
                            screen_rect.center_bottom() + egui::Vec2::new(-4.0, 5.0),
                            screen_rect.center_bottom() + egui::Vec2::new(-2.0, 2.0),
                            screen_rect.center_bottom() + egui::Vec2::new(2.0, 2.0),
                            screen_rect.center_bottom() + egui::Vec2::new(4.0, 5.0),
                        ]
                        .to_vec(),
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
                NetworkUserKind::Tie => {
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(1.0, 7.0),
                            self.position + egui::Vec2::new(3.0, 16.0),
                            self.position + egui::Vec2::new(0.0, 18.0),
                            self.position + egui::Vec2::new(-3.0, 16.0),
                            self.position + egui::Vec2::new(-1.0, 7.0),
                        ]
                        .to_vec(),
                        egui::Color32::BLACK,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
                NetworkUserKind::Audit => {
                    let paper_rect = egui::Rect::from_two_pos(
                        inner_rect.left_bottom() + egui::Vec2::new(4.0, -4.0),
                        inner_rect.center() + egui::Vec2::new(-6.0, 3.0),
                    );
                    canvas.draw_rectangle(
                        paper_rect.expand(2.0),
                        egui::CornerRadius::ZERO,
                        egui::Color32::BROWN,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_rectangle(
                        paper_rect,
                        egui::CornerRadius::ZERO,
                        egui::Color32::WHITE,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_polygon(
                        [
                            paper_rect.center_top() + egui::Vec2::new(-4.0, 2.0),
                            paper_rect.center_top() + egui::Vec2::new(-2.0, -2.0),
                            paper_rect.center_top() + egui::Vec2::new(2.0, -2.0),
                            paper_rect.center_top() + egui::Vec2::new(4.0, 2.0),
                        ]
                        .to_vec(),
                        egui::Color32::LIGHT_GRAY,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
                NetworkUserKind::Developer => {
                    const HARD_HAT_COLOR: egui::Color32 = egui::Color32::YELLOW;
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(-10.0, -10.0),
                            self.position + egui::Vec2::new(-7.0, -15.0),
                            self.position + egui::Vec2::new(-2.0, -18.0),
                            self.position + egui::Vec2::new(2.0, -18.0),
                            self.position + egui::Vec2::new(7.0, -15.0),
                            self.position + egui::Vec2::new(10.0, -10.0),
                            self.position + egui::Vec2::new(5.0, -7.0),
                            self.position + egui::Vec2::new(-5.0, -7.0),
                        ]
                        .to_vec(),
                        HARD_HAT_COLOR,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_line(
                        [
                            self.position + egui::Vec2::new(-10.0, -10.0),
                            self.position + egui::Vec2::new(10.0, -10.0),
                        ],
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    for e in [-2.0, 2.0] {
                        canvas.draw_line(
                            [
                                self.position + egui::Vec2::new(e, -18.0),
                                self.position + egui::Vec2::new(e, -10.0),
                            ],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                }
                NetworkUserKind::BlackHat
                | NetworkUserKind::GrayHat
                | NetworkUserKind::WhiteHat => {
                    let (hat_main, hat_detail) = match self.temporaries.kind_buffer {
                        NetworkUserKind::BlackHat => (egui::Color32::BLACK, egui::Color32::WHITE),
                        NetworkUserKind::GrayHat => {
                            (egui::Color32::LIGHT_GRAY, egui::Color32::DARK_GRAY)
                        }
                        NetworkUserKind::WhiteHat => (egui::Color32::WHITE, egui::Color32::BLACK),
                        _ => unreachable!(),
                    };
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(-15.0, -8.0),
                            self.position + egui::Vec2::new(-7.0, -12.0),
                            self.position + egui::Vec2::new(7.0, -12.0),
                            self.position + egui::Vec2::new(15.0, -8.0),
                        ]
                        .to_vec(),
                        hat_main,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(-7.0, -12.0),
                            self.position + egui::Vec2::new(-5.0, -15.0),
                            self.position + egui::Vec2::new(-2.0, -18.0),
                            self.position + egui::Vec2::new(2.0, -18.0),
                            self.position + egui::Vec2::new(5.0, -15.0),
                            self.position + egui::Vec2::new(7.0, -12.0),
                        ]
                        .to_vec(),
                        hat_main,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_polygon(
                        [
                            self.position + egui::Vec2::new(-9.0, -11.0),
                            self.position + egui::Vec2::new(-7.0, -13.0),
                            self.position + egui::Vec2::new(7.0, -13.0),
                            self.position + egui::Vec2::new(9.0, -11.0),
                        ]
                        .to_vec(),
                        hat_detail,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
            }
        }

        canvas.draw_text(
            self.position + egui::Vec2::new(0.0, OUTER_SIZE.y / 2.0),
            egui::Align2::CENTER_TOP,
            &self.temporaries.name_buffer,
            canvas::CLASS_MIDDLE_FONT_SIZE,
            egui::Color32::BLACK,
        );
        self.bounds_rect = egui::Rect::from_center_size(self.position, OUTER_SIZE);

        // Draw buttons
        if let Some(ui_scale) = canvas
            .ui_scale()
            .filter(|_| self.temporaries.highlight.selected)
        {
            draw_element_button_rects(settings, canvas, self.bounds_rect.right_top(), ui_scale);
        }

        // Draw targetting rectangle
        if canvas.ui_scale().is_some()
            && let Some(t) = tool
                .as_ref()
                .filter(|e| self.min_shape().contains(e.0))
                .map(|e| e.1)
        {
            canvas.draw_rectangle(
                inner_rect,
                egui::CornerRadius::ZERO,
                t.targetting_for_section(Ok(self.model())),
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            TargettingStatus::Drawn
        } else {
            TargettingStatus::NotDrawn
        }
    }

    fn handle_event(
        &mut self,
        event: InputEvent,
        ehc: &EventHandlingContext,
        settings: &<NetworkDomain as Domain>::SettingsT,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        tool: &mut Option<NaiveNetworkTool>,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> EventHandlingStatus {
        match event {
            InputEvent::MouseDown(pos) => {
                if !self.min_shape().contains(pos) {
                    return EventHandlingStatus::NotHandled;
                }
                self.temporaries.dragged_shape = Some(self.min_shape());
                EventHandlingStatus::HandledByElement
            }
            InputEvent::MouseUp(_) => {
                if self.temporaries.dragged_shape.is_some() {
                    self.temporaries.dragged_shape = None;
                    EventHandlingStatus::HandledByElement
                } else {
                    EventHandlingStatus::NotHandled
                }
            }
            InputEvent::Click(pos)
                if self.temporaries.highlight.selected
                    && let Some(f) = handle_element_button_click(
                        settings,
                        self.bounds_rect.right_top(),
                        ehc.ui_scale,
                        pos,
                    ) =>
            {
                let (initial_stage, current_stage, result, event_lock) =
                    f(self.model.clone().into());
                *tool = Some(NaiveNetworkTool {
                    uuid: uuid::Uuid::nil(),
                    initial_stage,
                    current_stage,
                    result,
                    event_lock,
                    is_spent: Some(false),
                });
                EventHandlingStatus::HandledByContainer
            }
            InputEvent::Click(pos) if self.min_shape().contains(pos) => {
                if let Some(tool) = tool {
                    tool.add_click(Ok(self.model()), pos);
                }

                EventHandlingStatus::HandledByElement
            }
            InputEvent::Drag { delta, .. } if self.temporaries.dragged_shape.is_some() => {
                let translated_real_shape =
                    self.temporaries.dragged_shape.unwrap().translate(delta);
                self.temporaries.dragged_shape = Some(translated_real_shape);
                let coerced_pos = if self.temporaries.highlight.selected {
                    ehc.snap_manager.coerce(translated_real_shape, |e| {
                        !ehc.all_elements
                            .get(e)
                            .is_some_and(|e| *e != SelectionStatus::NotSelected)
                    })
                } else {
                    ehc.snap_manager
                        .coerce(translated_real_shape, |e| *e != *self.uuid)
                };
                let coerced_delta = coerced_pos - self.position;

                if self.temporaries.highlight.selected {
                    commands.push(InsensitiveCommand::MovePositional(
                        q.selected_views(),
                        coerced_delta,
                    ));
                } else {
                    commands.push(InsensitiveCommand::MovePositional(
                        std::iter::once(*self.uuid).collect(),
                        coerced_delta,
                    ));
                }
                EventHandlingStatus::HandledByElement
            }
            _ => EventHandlingStatus::NotHandled,
        }
    }

    fn apply_command(
        &mut self,
        _diagram_model: &ERef<NetworkDiagram>,
        command: &InsensitiveCommand<
            NetworkOrdinalMovement,
            NetworkElementOrVertex,
            NetworkPropChange,
        >,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
        affected_models: &mut HashSet<ModelUuid>,
    ) {
        match command {
            InsensitiveCommand::HighlightAll(set, h) => {
                self.temporaries.highlight = self.temporaries.highlight.combine(*set, *h);
            }
            InsensitiveCommand::HighlightSpecific(uuids, set, h) => {
                if uuids.contains(&*self.uuid) {
                    self.temporaries.highlight = self.temporaries.highlight.combine(*set, *h);
                }
            }
            InsensitiveCommand::SelectByDrag(rect, retain) => {
                self.temporaries.highlight.selected = (self.temporaries.highlight.selected
                    && *retain)
                    || self.min_shape().is_contained_within(*rect);
            }
            InsensitiveCommand::MovePositional(uuids, _) if !uuids.contains(&*self.uuid) => {}
            InsensitiveCommand::MovePositional(_, delta)
            | InsensitiveCommand::MovePositionalAll(delta) => {
                self.position += *delta;
                undo_accumulator.push(InsensitiveCommand::MovePositional(
                    std::iter::once(*self.uuid).collect(),
                    -*delta,
                ));
            }
            InsensitiveCommand::ResizeElementsBy(..)
            | InsensitiveCommand::ResizeElementTo(..)
            | InsensitiveCommand::DeleteSpecificElements(..)
            | InsensitiveCommand::AddDependency { .. }
            | InsensitiveCommand::RemoveDependency { .. }
            | InsensitiveCommand::ArrangeSpecificElements(..)
            | InsensitiveCommand::MoveOrdinal(..) => {}
            InsensitiveCommand::PropertyChange(uuids, property) => {
                if uuids.contains(&*self.uuid) {
                    affected_models.insert(*self.model.read().uuid);
                    let mut model = self.model.write();
                    match property {
                        NetworkPropChange::NameChange(name) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::NameChange(model.name.clone()),
                            ));
                            model.name = name.clone();
                        }
                        NetworkPropChange::UserKindChange(kind) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::UserKindChange(model.kind),
                            ));
                            model.kind = *kind;
                        }
                        NetworkPropChange::CommentChange(comment) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::CommentChange(model.comment.clone()),
                            ));
                            model.comment = comment.clone();
                        }
                        NetworkPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::ColorChange(ColorChangeData {
                                    slot: 0,
                                    color: self.background_color,
                                }),
                            ));
                            self.background_color = *color;
                        }
                        NetworkPropChange::CustomImageChange(ci) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::CustomImageChange(self.custom_image),
                            ));
                            self.custom_image = *ci;
                        }
                        _ => {}
                    }
                }
            }
            InsensitiveCommand::Macro(..) => unreachable!(),
        }
    }
    fn refresh_buffers(&mut self) {
        let model = self.model.read();
        self.temporaries.name_buffer = model.name.to_string();
        self.temporaries.kind_buffer = model.kind;
        self.temporaries.comment_buffer = model.comment.to_string();
    }

    fn head_count(
        &mut self,
        _flattened_views: &mut HashMap<ViewUuid, (NetworkElementView, ViewUuid)>,
        flattened_views_status: &mut HashMap<ViewUuid, SelectionStatus>,
        flattened_represented_models: &mut HashMap<ModelUuid, ViewUuid>,
    ) {
        flattened_views_status.insert(*self.uuid(), self.temporaries.highlight.selected.into());
        flattened_represented_models.insert(*self.model_uuid(), *self.uuid);
    }

    fn deep_copy_clone(
        &self,
        uuid_present: &dyn Fn(&ViewUuid) -> bool,
        tlc: &mut HashMap<ViewUuid, NetworkElementView>,
        c: &mut HashMap<ViewUuid, NetworkElementView>,
        m: &mut HashMap<ModelUuid, NetworkElement>,
    ) {
        let old_model = self.model.read();

        let (view_uuid, model_uuid) = if uuid_present(&self.uuid) {
            (ViewUuid::now_v7(), ModelUuid::now_v7())
        } else {
            (*self.uuid, *old_model.uuid)
        };

        let modelish = if let Some(NetworkElement::User(m)) = m.get(&old_model.uuid) {
            m.clone()
        } else {
            old_model.deep_copy_clone_inner(model_uuid, m)
        };

        let cloneish = ERef::new(Self {
            uuid: view_uuid.into(),
            model: modelish,
            temporaries: self.temporaries.clone(),
            position: self.position,
            bounds_rect: self.bounds_rect,
            background_color: self.background_color,
            custom_image: self.custom_image,
        });
        tlc.insert(view_uuid, cloneish.clone().into());
        c.insert(*self.uuid, cloneish.clone().into());
    }
}

fn new_network_file(
    name: Arc<str>,
    kind: NetworkFileKind,
    position: egui::Pos2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> (ERef<NetworkFile>, ERef<NetworkFileView>) {
    let user_model = ERef::new(NetworkFile::new(ModelUuid::now_v7(), name, kind));
    let user_view = new_network_file_view(
        user_model.clone(),
        position,
        background_color,
        request_focus,
    );
    (user_model, user_view)
}
fn new_network_file_view(
    model: ERef<NetworkFile>,
    position: egui::Pos2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> ERef<NetworkFileView> {
    let m = model.read();
    ERef::new(NetworkFileView {
        uuid: ViewUuid::now_v7().into(),
        model: model.clone(),

        temporaries: NetworkFileViewTemporaries {
            request_focus,
            name_buffer: (*m.name).to_owned(),
            kind_buffer: m.kind,
            comment_buffer: (*m.comment).to_owned(),
            dragged_shape: None,
            highlight: canvas::Highlight::from_selected(request_focus),
        },
        position,
        bounds_rect: egui::Rect::ZERO,
        background_color,
        custom_image: UFOption::None,
    })
}

#[derive(nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
#[nh_context_serde(is_entity)]
pub struct NetworkFileView {
    uuid: Arc<ViewUuid>,
    #[nh_context_serde(entity)]
    pub model: ERef<NetworkFile>,

    #[nh_context_serde(skip_and_default)]
    temporaries: NetworkFileViewTemporaries,
    pub position: egui::Pos2,
    pub bounds_rect: egui::Rect,
    background_color: MGlobalColor,
    custom_image: UFOption<ResourceUuid>,
}

#[derive(Clone, Default)]
struct NetworkFileViewTemporaries {
    request_focus: bool,
    name_buffer: String,
    kind_buffer: NetworkFileKind,
    comment_buffer: String,

    dragged_shape: Option<NhShape>,
    highlight: canvas::Highlight,
}

impl Entity for NetworkFileView {
    fn tagged_uuid(&self) -> EntityUuid {
        (*self.uuid).into()
    }
}

impl View for NetworkFileView {
    fn uuid(&self) -> Arc<ViewUuid> {
        self.uuid.clone()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }
}

impl ElementController<NetworkElement> for NetworkFileView {
    fn model(&self) -> NetworkElement {
        self.model.clone().into()
    }

    fn min_shape(&self) -> NhShape {
        NhShape::Rect {
            inner: self.bounds_rect,
        }
    }

    fn position(&self) -> egui::Pos2 {
        self.position
    }
}

impl ElementControllerGen2<NetworkDomain> for NetworkFileView {
    fn show_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> PropertiesStatus<NetworkDomain> {
        if !self.temporaries.highlight.selected {
            return PropertiesStatus::NotShown;
        }

        ui.label("Model properties");

        if ui
            .labeled_text_edit_multiline2(
                "Name:",
                &mut self.temporaries.name_buffer,
                self.temporaries.request_focus,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::NameChange(self.temporaries.name_buffer.clone().into()),
            ));
        }
        self.temporaries.request_focus = false;

        ui.label("Kind:");
        egui::ComboBox::from_id_salt("file kind")
            .selected_text(self.temporaries.kind_buffer.as_str())
            .show_ui(ui, |ui| {
                for e in NetworkFileKind::VARIANTS {
                    if ui
                        .selectable_value(&mut self.temporaries.kind_buffer, e, e.as_str())
                        .changed()
                    {
                        commands.push(InsensitiveCommand::PropertyChange(
                            q.selected_views(),
                            NetworkPropChange::FileKindChange(self.temporaries.kind_buffer),
                        ));
                    }
                }
            });

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.temporaries.comment_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CommentChange(self.temporaries.comment_buffer.clone().into()),
            ));
        }

        ui.label("View properties");

        ui.horizontal(|ui| {
            let egui::Pos2 { mut x, mut y } = self.position;

            ui.label("x");
            if ui.add(egui::DragValue::new(&mut x).speed(1.0)).changed() {
                commands.push(InsensitiveCommand::MovePositional(
                    q.selected_views(),
                    egui::Vec2::new(x - self.position.x, 0.0),
                ));
            }
            ui.label("y");
            if ui.add(egui::DragValue::new(&mut y).speed(1.0)).changed() {
                commands.push(InsensitiveCommand::MovePositional(
                    q.selected_views(),
                    egui::Vec2::new(0.0, y - self.position.y),
                ));
            }
        });

        ui.label("Background color:");
        if let Some(new_color) =
            crate::common::controller::mglobalcolor_edit_button(gdc, ui, &self.background_color)
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::ColorChange((0, new_color).into()),
            ));
        }
        ui.label("Custom image:");
        if let Some(e) = pick_custom_image(gdc, ui, &self.custom_image) {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CustomImageChange(e),
            ));
        }

        PropertiesStatus::Shown
    }
    fn draw_in(
        &mut self,
        _q: &<NetworkDomain as Domain>::QueryableT<'_>,
        gdc: &GlobalDrawingContext,
        settings: &NetworkSettings,
        canvas: &mut dyn NhCanvas,
        tool: &Option<(egui::Pos2, &NaiveNetworkTool)>,
    ) -> TargettingStatus {
        const INNER_SIZE: egui::Vec2 = egui::Vec2::new(40.0, 40.0);
        const OUTER_SIZE: egui::Vec2 = egui::Vec2::new(50.0, 50.0);
        // Draw shape and text
        let inner_rect = egui::Rect::from_center_size(self.position, INNER_SIZE);
        let background_color = gdc
            .global_colors
            .get(&self.background_color)
            .unwrap_or(egui::Color32::WHITE);
        canvas.draw_rectangle(
            inner_rect,
            egui::CornerRadius::ZERO,
            egui::Color32::TRANSPARENT,
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            self.temporaries.highlight,
        );
        const FILE_SIZE: egui::Vec2 = egui::Vec2::new(21.0, 29.0);
        let file_rect = egui::Rect::from_center_size(self.position, FILE_SIZE);
        const CORNER_BEVEL: f32 = 5.0;
        canvas.draw_polygon(
            [
                file_rect.left_top(),
                file_rect.right_top() - egui::Vec2::new(CORNER_BEVEL, 0.0),
                file_rect.right_top() + egui::Vec2::new(0.0, CORNER_BEVEL),
                file_rect.right_bottom(),
                file_rect.left_bottom(),
            ]
            .to_vec(),
            background_color,
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            canvas::Highlight::NONE,
        );

        if let Some(e) = self
            .custom_image
            .as_ref()
            .and_then(|e| gdc.get_image_data(e))
        {
            canvas.draw_image(inner_rect, &e);
        } else {
            match self.temporaries.kind_buffer {
                NetworkFileKind::Unspecified => {}
                NetworkFileKind::Document => {
                    const MARGIN: f32 = 3.0;
                    for k in 1..6 {
                        canvas.draw_line(
                            [
                                egui::Pos2::new(
                                    file_rect.left() + MARGIN,
                                    file_rect.top() + k as f32 * 5.0,
                                ),
                                egui::Pos2::new(
                                    file_rect.right() - MARGIN,
                                    file_rect.top() + k as f32 * 5.0,
                                ),
                            ],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                }
                NetworkFileKind::Binary => {
                    for (e, a) in [
                        ("01", egui::Align2::CENTER_BOTTOM),
                        ("10", egui::Align2::CENTER_TOP),
                    ] {
                        canvas.draw_text(
                            self.position,
                            a,
                            e,
                            canvas::CLASS_TOP_FONT_SIZE,
                            egui::Color32::BLACK,
                        );
                    }
                }
                NetworkFileKind::Certificate => {
                    const KEY_COLOR: egui::Color32 = egui::Color32::YELLOW;
                    canvas.draw_rectangle(
                        egui::Rect::from_center_size(
                            inner_rect.center() + (0.0, inner_rect.height() / 6.0 - 1.0).into(),
                            (3.0, inner_rect.width() / 3.0).into(),
                        ),
                        egui::CornerRadius::ZERO,
                        KEY_COLOR,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    for e in [
                        (-3.0, inner_rect.width() / 3.0 - 5.0),
                        (-3.0, inner_rect.width() / 3.0 - 2.0),
                    ]
                    .map(|e| inner_rect.center() + e.into())
                    {
                        canvas.draw_rectangle(
                            egui::Rect::from_center_size(e, (3.0, 2.0).into()),
                            egui::CornerRadius::ZERO,
                            KEY_COLOR,
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }

                    let handle_outer_radius: f32 = inner_rect.width() / 8.0;
                    let handle_inner_radius: f32 = inner_rect.width() / 16.0;
                    let handle_center =
                        inner_rect.center() + (0.0, -inner_rect.height() / 8.0).into();
                    const SAMPLES: usize = 20;

                    let dtheta = std::f32::consts::TAU / SAMPLES as f32;
                    for (outer_r, inner_r, color) in
                        [(handle_outer_radius, handle_inner_radius, KEY_COLOR)]
                    {
                        for i in 0..SAMPLES {
                            let t0 = i as f32 * dtheta;
                            let t1 = (i + 1) as f32 * dtheta;

                            canvas.draw_polygon(
                                [(outer_r, t0), (outer_r, t1), (inner_r, t1), (inner_r, t0)]
                                    .iter()
                                    .map(|(r, t)| handle_center + (r * t.cos(), r * t.sin()).into())
                                    .collect(),
                                color,
                                canvas::Stroke::new_solid(0.0, egui::Color32::TRANSPARENT),
                                canvas::Highlight::NONE,
                            );
                        }
                    }
                    for e in [handle_outer_radius, handle_inner_radius] {
                        canvas.draw_ellipse(
                            handle_center,
                            egui::Vec2::splat(e),
                            egui::Color32::TRANSPARENT,
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                }
                NetworkFileKind::Archive => {
                    const PULLER_COLOR: egui::Color32 = egui::Color32::LIGHT_GRAY;
                    canvas.draw_rectangle(
                        egui::Rect::from_center_size(
                            file_rect.center(),
                            (2.0, file_rect.height()).into(),
                        ),
                        egui::CornerRadius::ZERO,
                        egui::Color32::WHITE,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    for e in 0..10 {
                        canvas.draw_line(
                            [
                                (
                                    file_rect.center().x - 1.0,
                                    file_rect.top() + 10.0 + 2.0 * e as f32,
                                )
                                    .into(),
                                (
                                    file_rect.center().x + 1.0,
                                    file_rect.top() + 10.0 + 2.0 * e as f32,
                                )
                                    .into(),
                            ],
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                    }
                    canvas.draw_rectangle(
                        egui::Rect::from_center_size(
                            file_rect.center_top() + (0.0, 2.0).into(),
                            (6.0, 4.0).into(),
                        ),
                        egui::CornerRadius::ZERO,
                        PULLER_COLOR,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                    canvas.draw_rectangle(
                        egui::Rect::from_center_size(
                            file_rect.center_top() + (0.0, 6.0).into(),
                            (4.0, 8.0).into(),
                        ),
                        egui::CornerRadius::ZERO,
                        PULLER_COLOR,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
                k => {
                    let c = match k {
                        NetworkFileKind::Unspecified
                        | NetworkFileKind::Document
                        | NetworkFileKind::Binary
                        | NetworkFileKind::Certificate
                        | NetworkFileKind::Archive => unreachable!(),
                        NetworkFileKind::SourceCode => "</>",
                        NetworkFileKind::Audio => "🔊",
                        NetworkFileKind::Image => "🖼",
                        NetworkFileKind::Video => "📽",
                    };
                    canvas.draw_text(
                        self.position,
                        egui::Align2::CENTER_CENTER,
                        c,
                        canvas::CLASS_TOP_FONT_SIZE,
                        egui::Color32::BLACK,
                    );
                }
            }
        }

        canvas.draw_text(
            self.position + egui::Vec2::new(0.0, OUTER_SIZE.y / 2.0),
            egui::Align2::CENTER_TOP,
            &self.temporaries.name_buffer,
            canvas::CLASS_MIDDLE_FONT_SIZE,
            egui::Color32::BLACK,
        );
        self.bounds_rect = egui::Rect::from_center_size(self.position, OUTER_SIZE);

        // Draw buttons
        if let Some(ui_scale) = canvas
            .ui_scale()
            .filter(|_| self.temporaries.highlight.selected)
        {
            draw_element_button_rects(settings, canvas, self.bounds_rect.right_top(), ui_scale);
        }

        // Draw targetting rectangle
        if canvas.ui_scale().is_some()
            && let Some(t) = tool
                .as_ref()
                .filter(|e| self.min_shape().contains(e.0))
                .map(|e| e.1)
        {
            canvas.draw_rectangle(
                inner_rect,
                egui::CornerRadius::ZERO,
                t.targetting_for_section(Ok(self.model())),
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            TargettingStatus::Drawn
        } else {
            TargettingStatus::NotDrawn
        }
    }

    fn handle_event(
        &mut self,
        event: InputEvent,
        ehc: &EventHandlingContext,
        settings: &<NetworkDomain as Domain>::SettingsT,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        tool: &mut Option<NaiveNetworkTool>,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> EventHandlingStatus {
        match event {
            InputEvent::MouseDown(pos) => {
                if !self.min_shape().contains(pos) {
                    return EventHandlingStatus::NotHandled;
                }
                self.temporaries.dragged_shape = Some(self.min_shape());
                EventHandlingStatus::HandledByElement
            }
            InputEvent::MouseUp(_) => {
                if self.temporaries.dragged_shape.is_some() {
                    self.temporaries.dragged_shape = None;
                    EventHandlingStatus::HandledByElement
                } else {
                    EventHandlingStatus::NotHandled
                }
            }
            InputEvent::Click(pos)
                if self.temporaries.highlight.selected
                    && let Some(f) = handle_element_button_click(
                        settings,
                        self.bounds_rect.right_top(),
                        ehc.ui_scale,
                        pos,
                    ) =>
            {
                let (initial_stage, current_stage, result, event_lock) =
                    f(self.model.clone().into());
                *tool = Some(NaiveNetworkTool {
                    uuid: uuid::Uuid::nil(),
                    initial_stage,
                    current_stage,
                    result,
                    event_lock,
                    is_spent: Some(false),
                });
                EventHandlingStatus::HandledByContainer
            }
            InputEvent::Click(pos) if self.min_shape().contains(pos) => {
                if let Some(tool) = tool {
                    tool.add_click(Ok(self.model()), pos);
                }

                EventHandlingStatus::HandledByElement
            }
            InputEvent::Drag { delta, .. } if self.temporaries.dragged_shape.is_some() => {
                let translated_real_shape =
                    self.temporaries.dragged_shape.unwrap().translate(delta);
                self.temporaries.dragged_shape = Some(translated_real_shape);
                let coerced_pos = if self.temporaries.highlight.selected {
                    ehc.snap_manager.coerce(translated_real_shape, |e| {
                        !ehc.all_elements
                            .get(e)
                            .is_some_and(|e| *e != SelectionStatus::NotSelected)
                    })
                } else {
                    ehc.snap_manager
                        .coerce(translated_real_shape, |e| *e != *self.uuid)
                };
                let coerced_delta = coerced_pos - self.position;

                if self.temporaries.highlight.selected {
                    commands.push(InsensitiveCommand::MovePositional(
                        q.selected_views(),
                        coerced_delta,
                    ));
                } else {
                    commands.push(InsensitiveCommand::MovePositional(
                        std::iter::once(*self.uuid).collect(),
                        coerced_delta,
                    ));
                }
                EventHandlingStatus::HandledByElement
            }
            _ => EventHandlingStatus::NotHandled,
        }
    }

    fn apply_command(
        &mut self,
        _diagram_model: &ERef<NetworkDiagram>,
        command: &InsensitiveCommand<
            NetworkOrdinalMovement,
            NetworkElementOrVertex,
            NetworkPropChange,
        >,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
        affected_models: &mut HashSet<ModelUuid>,
    ) {
        match command {
            InsensitiveCommand::HighlightAll(set, h) => {
                self.temporaries.highlight = self.temporaries.highlight.combine(*set, *h);
            }
            InsensitiveCommand::HighlightSpecific(uuids, set, h) => {
                if uuids.contains(&*self.uuid) {
                    self.temporaries.highlight = self.temporaries.highlight.combine(*set, *h);
                }
            }
            InsensitiveCommand::SelectByDrag(rect, retain) => {
                self.temporaries.highlight.selected = (self.temporaries.highlight.selected
                    && *retain)
                    || self.min_shape().is_contained_within(*rect);
            }
            InsensitiveCommand::MovePositional(uuids, _) if !uuids.contains(&*self.uuid) => {}
            InsensitiveCommand::MovePositional(_, delta)
            | InsensitiveCommand::MovePositionalAll(delta) => {
                self.position += *delta;
                undo_accumulator.push(InsensitiveCommand::MovePositional(
                    std::iter::once(*self.uuid).collect(),
                    -*delta,
                ));
            }
            InsensitiveCommand::ResizeElementsBy(..)
            | InsensitiveCommand::ResizeElementTo(..)
            | InsensitiveCommand::DeleteSpecificElements(..)
            | InsensitiveCommand::AddDependency { .. }
            | InsensitiveCommand::RemoveDependency { .. }
            | InsensitiveCommand::ArrangeSpecificElements(..)
            | InsensitiveCommand::MoveOrdinal(..) => {}
            InsensitiveCommand::PropertyChange(uuids, property) => {
                if uuids.contains(&*self.uuid) {
                    affected_models.insert(*self.model.read().uuid);
                    let mut model = self.model.write();
                    match property {
                        NetworkPropChange::NameChange(name) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::NameChange(model.name.clone()),
                            ));
                            model.name = name.clone();
                        }
                        NetworkPropChange::FileKindChange(kind) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::FileKindChange(model.kind),
                            ));
                            model.kind = *kind;
                        }
                        NetworkPropChange::CommentChange(comment) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::CommentChange(model.comment.clone()),
                            ));
                            model.comment = comment.clone();
                        }
                        NetworkPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::ColorChange(ColorChangeData {
                                    slot: 0,
                                    color: self.background_color,
                                }),
                            ));
                            self.background_color = *color;
                        }
                        NetworkPropChange::CustomImageChange(ci) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::CustomImageChange(self.custom_image),
                            ));
                            self.custom_image = *ci;
                        }
                        _ => {}
                    }
                }
            }
            InsensitiveCommand::Macro(..) => unreachable!(),
        }
    }
    fn refresh_buffers(&mut self) {
        let model = self.model.read();
        self.temporaries.name_buffer = model.name.to_string();
        self.temporaries.kind_buffer = model.kind;
        self.temporaries.comment_buffer = model.comment.to_string();
    }

    fn head_count(
        &mut self,
        _flattened_views: &mut HashMap<ViewUuid, (NetworkElementView, ViewUuid)>,
        flattened_views_status: &mut HashMap<ViewUuid, SelectionStatus>,
        flattened_represented_models: &mut HashMap<ModelUuid, ViewUuid>,
    ) {
        flattened_views_status.insert(*self.uuid(), self.temporaries.highlight.selected.into());
        flattened_represented_models.insert(*self.model_uuid(), *self.uuid);
    }

    fn deep_copy_clone(
        &self,
        uuid_present: &dyn Fn(&ViewUuid) -> bool,
        tlc: &mut HashMap<ViewUuid, NetworkElementView>,
        c: &mut HashMap<ViewUuid, NetworkElementView>,
        m: &mut HashMap<ModelUuid, NetworkElement>,
    ) {
        let old_model = self.model.read();

        let (view_uuid, model_uuid) = if uuid_present(&self.uuid) {
            (ViewUuid::now_v7(), ModelUuid::now_v7())
        } else {
            (*self.uuid, *old_model.uuid)
        };

        let modelish = if let Some(NetworkElement::File(m)) = m.get(&old_model.uuid) {
            m.clone()
        } else {
            old_model.deep_copy_clone_inner(model_uuid, m)
        };

        let cloneish = ERef::new(Self {
            uuid: view_uuid.into(),
            model: modelish,
            temporaries: self.temporaries.clone(),
            position: self.position,
            bounds_rect: self.bounds_rect,
            background_color: self.background_color,
            custom_image: self.custom_image,
        });
        tlc.insert(view_uuid, cloneish.clone().into());
        c.insert(*self.uuid, cloneish.clone().into());
    }
}

fn new_network_location(
    name: Arc<str>,
    kind: NetworkLocationKind,
    position: egui::Pos2,
    request_focus: bool,
) -> (ERef<NetworkLocation>, ERef<NetworkLocationView>) {
    let model = ERef::new(NetworkLocation::new(ModelUuid::now_v7(), name, kind));
    let view = new_network_location_view(model.clone(), position, request_focus);
    (model, view)
}
fn new_network_location_view(
    model: ERef<NetworkLocation>,
    position: egui::Pos2,
    request_focus: bool,
) -> ERef<NetworkLocationView> {
    let m = model.read();
    ERef::new(NetworkLocationView {
        uuid: ViewUuid::now_v7().into(),
        model: model.clone(),

        temporaries: NetworkLocationViewTemporaries {
            request_focus,
            name_buffer: m.name.to_string(),
            kind_buffer: m.kind,
            comment_buffer: m.comment.to_string(),
            dragged_shape: None,
            highlight: canvas::Highlight::from_selected(request_focus),
        },
        position,
        bounds_rect: egui::Rect::ZERO,
        custom_image: UFOption::None,
    })
}

#[derive(nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
#[nh_context_serde(is_entity)]
pub struct NetworkLocationView {
    uuid: Arc<ViewUuid>,
    #[nh_context_serde(entity)]
    pub model: ERef<NetworkLocation>,

    #[nh_context_serde(skip_and_default)]
    temporaries: NetworkLocationViewTemporaries,
    pub position: egui::Pos2,
    pub bounds_rect: egui::Rect,
    custom_image: UFOption<ResourceUuid>,
}

#[derive(Clone, Default)]
struct NetworkLocationViewTemporaries {
    request_focus: bool,
    name_buffer: String,
    kind_buffer: NetworkLocationKind,
    comment_buffer: String,

    dragged_shape: Option<NhShape>,
    highlight: canvas::Highlight,
}

impl Entity for NetworkLocationView {
    fn tagged_uuid(&self) -> EntityUuid {
        (*self.uuid).into()
    }
}

impl View for NetworkLocationView {
    fn uuid(&self) -> Arc<ViewUuid> {
        self.uuid.clone()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }
}

impl ElementController<NetworkElement> for NetworkLocationView {
    fn model(&self) -> NetworkElement {
        self.model.clone().into()
    }

    fn min_shape(&self) -> NhShape {
        NhShape::Rect {
            inner: self.bounds_rect,
        }
    }

    fn position(&self) -> egui::Pos2 {
        self.position
    }
}

impl ElementControllerGen2<NetworkDomain> for NetworkLocationView {
    fn show_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> PropertiesStatus<NetworkDomain> {
        if !self.temporaries.highlight.selected {
            return PropertiesStatus::NotShown;
        }

        ui.label("Model properties");

        if ui
            .labeled_text_edit_multiline2(
                "Name:",
                &mut self.temporaries.name_buffer,
                self.temporaries.request_focus,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::NameChange(self.temporaries.name_buffer.clone().into()),
            ));
        }
        self.temporaries.request_focus = false;

        ui.label("Kind:");
        egui::ComboBox::from_id_salt("location kind")
            .selected_text(self.temporaries.kind_buffer.as_str())
            .show_ui(ui, |ui| {
                for e in NetworkLocationKind::VARIANTS {
                    if ui
                        .selectable_value(&mut self.temporaries.kind_buffer, e, e.as_str())
                        .changed()
                    {
                        commands.push(InsensitiveCommand::PropertyChange(
                            q.selected_views(),
                            NetworkPropChange::LocationKindChange(self.temporaries.kind_buffer),
                        ));
                    }
                }
            });

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.temporaries.comment_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CommentChange(self.temporaries.comment_buffer.clone().into()),
            ));
        }

        ui.label("View properties");

        ui.horizontal(|ui| {
            let egui::Pos2 { mut x, mut y } = self.position;

            ui.label("x");
            if ui.add(egui::DragValue::new(&mut x).speed(1.0)).changed() {
                commands.push(InsensitiveCommand::MovePositional(
                    q.selected_views(),
                    egui::Vec2::new(x - self.position.x, 0.0),
                ));
            }
            ui.label("y");
            if ui.add(egui::DragValue::new(&mut y).speed(1.0)).changed() {
                commands.push(InsensitiveCommand::MovePositional(
                    q.selected_views(),
                    egui::Vec2::new(0.0, y - self.position.y),
                ));
            }
        });

        ui.label("Custom image:");
        if let Some(e) = pick_custom_image(gdc, ui, &self.custom_image) {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CustomImageChange(e),
            ));
        }

        PropertiesStatus::Shown
    }
    fn draw_in(
        &mut self,
        _q: &<NetworkDomain as Domain>::QueryableT<'_>,
        gdc: &GlobalDrawingContext,
        settings: &NetworkSettings,
        canvas: &mut dyn NhCanvas,
        tool: &Option<(egui::Pos2, &NaiveNetworkTool)>,
    ) -> TargettingStatus {
        const INNER_SIZE: egui::Vec2 = egui::Vec2::new(40.0, 40.0);
        const OUTER_SIZE: egui::Vec2 = egui::Vec2::new(50.0, 50.0);
        // Draw shape and text
        let inner_rect = egui::Rect::from_center_size(self.position, INNER_SIZE);
        canvas.draw_rectangle(
            inner_rect,
            egui::CornerRadius::ZERO,
            egui::Color32::TRANSPARENT,
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            self.temporaries.highlight,
        );

        fn draw_house(canvas: &mut dyn NhCanvas, position: egui::Pos2, scale: f32) {
            let roof_rect = egui::Rect::from_center_size(
                position + scale * egui::Vec2::new(0.0, -7.5),
                scale * egui::Vec2::new(25.0, 15.0),
            );
            canvas.draw_polygon(
                [
                    roof_rect.center_top(),
                    roof_rect.right_bottom(),
                    roof_rect.left_bottom(),
                ]
                .to_vec(),
                egui::Color32::RED,
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            let body_rect = egui::Rect::from_center_size(
                position + scale * egui::Vec2::new(0.0, 7.5),
                scale * egui::Vec2::new(20.0, 15.0),
            );
            canvas.draw_rectangle(
                body_rect,
                egui::CornerRadius::ZERO,
                egui::Color32::WHITE,
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            let door_rect = egui::Rect::from_center_size(
                position + scale * egui::Vec2::new(-5.0, 11.5),
                scale * egui::Vec2::new(5.0, 7.0),
            );
            canvas.draw_rectangle(
                door_rect,
                egui::CornerRadius::ZERO,
                egui::Color32::KHAKI,
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            let window_rect = egui::Rect::from_center_size(
                position + scale * egui::Vec2::new(5.0, 7.0),
                scale * egui::Vec2::splat(5.0),
            );
            canvas.draw_rectangle(
                window_rect,
                egui::CornerRadius::ZERO,
                egui::Color32::LIGHT_BLUE,
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
        }
        fn draw_building(canvas: &mut dyn NhCanvas, position: egui::Pos2, scale: f32) {
            let r = egui::Rect::from_center_size(position, scale * egui::Vec2::new(15.0, 35.0));
            canvas.draw_rectangle(
                r,
                egui::CornerRadius::ZERO,
                egui::Color32::WHITE,
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            const W: f32 = 2.0;
            const D_X: f32 = 1.0;
            const D_Y: f32 = 2.0;
            for x in 0..4 {
                for y in 0..7 {
                    canvas.draw_rectangle(
                        egui::Rect::from_min_size(
                            r.min
                                + scale
                                    * egui::Vec2::new(
                                        D_Y + (W + D_X) * x as f32,
                                        D_Y + (W + D_Y) * y as f32,
                                    ),
                            scale * egui::Vec2::new(W, W),
                        ),
                        egui::CornerRadius::ZERO,
                        egui::Color32::LIGHT_BLUE,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
            }
        }

        if let Some(e) = self
            .custom_image
            .as_ref()
            .and_then(|e| gdc.get_image_data(e))
        {
            canvas.draw_image(inner_rect, &e);
        } else {
            match self.temporaries.kind_buffer {
                NetworkLocationKind::Home => {
                    draw_house(canvas, self.position, 1.0);
                }
                NetworkLocationKind::Neighbourhood => {
                    draw_house(canvas, self.position + (0.0, -10.0).into(), 0.5);
                    draw_house(canvas, self.position + (-10.0, 0.0).into(), 0.5);
                    draw_house(canvas, self.position + (10.0, 0.0).into(), 0.5);
                    draw_house(canvas, self.position + (0.0, 10.0).into(), 0.5);
                }
                NetworkLocationKind::OfficeBranch => {
                    draw_building(canvas, self.position, 1.0);
                }
                NetworkLocationKind::HeadOffice => {
                    draw_building(canvas, self.position + (0.0, -10.0).into(), 0.5);
                    draw_building(canvas, self.position + (-10.0, 0.0).into(), 0.5);
                    draw_building(canvas, self.position + (10.0, 0.0).into(), 0.5);
                    draw_building(canvas, self.position + (0.0, 10.0).into(), 0.5);
                }
                NetworkLocationKind::Factory => {
                    const B_X: f32 = 18.0;
                    const B_Y: f32 = 18.0;
                    const D_X: f32 = 4.0;
                    const D_Y: f32 = 7.0;
                    let b_start_x = self.position.x - B_X;
                    for e in 0..2 {
                        canvas.draw_rectangle(
                            egui::Rect::from_min_size(
                                egui::Pos2::new(b_start_x + e as f32 * B_X, self.position.y),
                                (B_X, B_Y).into(),
                            ),
                            egui::CornerRadius::ZERO,
                            egui::Color32::DARK_GRAY,
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                        let d_start_x = b_start_x + e as f32 * B_X + 2.0;
                        for e in 0..2 {
                            canvas.draw_rectangle(
                                egui::Rect::from_min_size(
                                    egui::Pos2::new(
                                        d_start_x + e as f32 * D_X,
                                        self.position.y + B_Y - D_Y,
                                    ),
                                    (D_X, D_Y).into(),
                                ),
                                egui::CornerRadius::ZERO,
                                egui::Color32::LIGHT_BLUE,
                                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                                canvas::Highlight::NONE,
                            );
                        }
                    }
                    const C_X: f32 = 4.5;
                    const C_Y: f32 = 8.0;
                    for e in 0..4 {
                        canvas.draw_rectangle(
                            egui::Rect::from_min_size(
                                egui::Pos2::new(
                                    b_start_x + e as f32 * 2.0 * C_X,
                                    self.position.y - C_Y,
                                ),
                                (C_X, C_Y).into(),
                            ),
                            egui::CornerRadius::ZERO,
                            egui::Color32::DARK_GRAY,
                            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                            canvas::Highlight::NONE,
                        );
                        // TODO: draw smoke
                    }
                }
            }
        }

        canvas.draw_text(
            self.position + egui::Vec2::new(0.0, OUTER_SIZE.y / 2.0),
            egui::Align2::CENTER_TOP,
            &self.temporaries.name_buffer,
            canvas::CLASS_MIDDLE_FONT_SIZE,
            egui::Color32::BLACK,
        );
        self.bounds_rect = egui::Rect::from_center_size(self.position, OUTER_SIZE);

        // Draw buttons
        if let Some(ui_scale) = canvas
            .ui_scale()
            .filter(|_| self.temporaries.highlight.selected)
        {
            draw_element_button_rects(settings, canvas, self.bounds_rect.right_top(), ui_scale);
        }

        // Draw targetting rectangle
        if canvas.ui_scale().is_some()
            && let Some(t) = tool
                .as_ref()
                .filter(|e| self.min_shape().contains(e.0))
                .map(|e| e.1)
        {
            canvas.draw_rectangle(
                inner_rect,
                egui::CornerRadius::ZERO,
                t.targetting_for_section(Ok(self.model())),
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            TargettingStatus::Drawn
        } else {
            TargettingStatus::NotDrawn
        }
    }

    fn handle_event(
        &mut self,
        event: InputEvent,
        ehc: &EventHandlingContext,
        settings: &<NetworkDomain as Domain>::SettingsT,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        tool: &mut Option<NaiveNetworkTool>,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> EventHandlingStatus {
        match event {
            InputEvent::MouseDown(pos) => {
                if !self.min_shape().contains(pos) {
                    return EventHandlingStatus::NotHandled;
                }
                self.temporaries.dragged_shape = Some(self.min_shape());
                EventHandlingStatus::HandledByElement
            }
            InputEvent::MouseUp(_) => {
                if self.temporaries.dragged_shape.is_some() {
                    self.temporaries.dragged_shape = None;
                    EventHandlingStatus::HandledByElement
                } else {
                    EventHandlingStatus::NotHandled
                }
            }
            InputEvent::Click(pos)
                if self.temporaries.highlight.selected
                    && let Some(f) = handle_element_button_click(
                        settings,
                        self.bounds_rect.right_top(),
                        ehc.ui_scale,
                        pos,
                    ) =>
            {
                let (initial_stage, current_stage, result, event_lock) =
                    f(self.model.clone().into());
                *tool = Some(NaiveNetworkTool {
                    uuid: uuid::Uuid::nil(),
                    initial_stage,
                    current_stage,
                    result,
                    event_lock,
                    is_spent: Some(false),
                });
                EventHandlingStatus::HandledByContainer
            }
            InputEvent::Click(pos) if self.min_shape().contains(pos) => {
                if let Some(tool) = tool {
                    tool.add_click(Ok(self.model()), pos);
                }

                EventHandlingStatus::HandledByElement
            }
            InputEvent::Drag { delta, .. } if self.temporaries.dragged_shape.is_some() => {
                let translated_real_shape =
                    self.temporaries.dragged_shape.unwrap().translate(delta);
                self.temporaries.dragged_shape = Some(translated_real_shape);
                let coerced_pos = if self.temporaries.highlight.selected {
                    ehc.snap_manager.coerce(translated_real_shape, |e| {
                        !ehc.all_elements
                            .get(e)
                            .is_some_and(|e| *e != SelectionStatus::NotSelected)
                    })
                } else {
                    ehc.snap_manager
                        .coerce(translated_real_shape, |e| *e != *self.uuid)
                };
                let coerced_delta = coerced_pos - self.position;

                if self.temporaries.highlight.selected {
                    commands.push(InsensitiveCommand::MovePositional(
                        q.selected_views(),
                        coerced_delta,
                    ));
                } else {
                    commands.push(InsensitiveCommand::MovePositional(
                        std::iter::once(*self.uuid).collect(),
                        coerced_delta,
                    ));
                }
                EventHandlingStatus::HandledByElement
            }
            _ => EventHandlingStatus::NotHandled,
        }
    }

    fn apply_command(
        &mut self,
        _diagram_model: &ERef<NetworkDiagram>,
        command: &InsensitiveCommand<
            NetworkOrdinalMovement,
            NetworkElementOrVertex,
            NetworkPropChange,
        >,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
        affected_models: &mut HashSet<ModelUuid>,
    ) {
        match command {
            InsensitiveCommand::HighlightAll(set, h) => {
                self.temporaries.highlight = self.temporaries.highlight.combine(*set, *h);
            }
            InsensitiveCommand::HighlightSpecific(uuids, set, h) => {
                if uuids.contains(&*self.uuid) {
                    self.temporaries.highlight = self.temporaries.highlight.combine(*set, *h);
                }
            }
            InsensitiveCommand::SelectByDrag(rect, retain) => {
                self.temporaries.highlight.selected = (self.temporaries.highlight.selected
                    && *retain)
                    || self.min_shape().is_contained_within(*rect);
            }
            InsensitiveCommand::MovePositional(uuids, _) if !uuids.contains(&*self.uuid) => {}
            InsensitiveCommand::MovePositional(_, delta)
            | InsensitiveCommand::MovePositionalAll(delta) => {
                self.position += *delta;
                undo_accumulator.push(InsensitiveCommand::MovePositional(
                    std::iter::once(*self.uuid).collect(),
                    -*delta,
                ));
            }
            InsensitiveCommand::ResizeElementsBy(..)
            | InsensitiveCommand::ResizeElementTo(..)
            | InsensitiveCommand::DeleteSpecificElements(..)
            | InsensitiveCommand::AddDependency { .. }
            | InsensitiveCommand::RemoveDependency { .. }
            | InsensitiveCommand::ArrangeSpecificElements(..)
            | InsensitiveCommand::MoveOrdinal(..) => {}
            InsensitiveCommand::PropertyChange(uuids, property) => {
                if uuids.contains(&*self.uuid) {
                    affected_models.insert(*self.model.read().uuid);
                    let mut model = self.model.write();
                    match property {
                        NetworkPropChange::NameChange(name) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::NameChange(model.name.clone()),
                            ));
                            model.name = name.clone();
                        }
                        NetworkPropChange::LocationKindChange(kind) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::LocationKindChange(model.kind),
                            ));
                            model.kind = *kind;
                        }
                        NetworkPropChange::CommentChange(comment) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::CommentChange(model.comment.clone()),
                            ));
                            model.comment = comment.clone();
                        }
                        NetworkPropChange::CustomImageChange(ci) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::CustomImageChange(self.custom_image),
                            ));
                            self.custom_image = *ci;
                        }
                        _ => {}
                    }
                }
            }
            InsensitiveCommand::Macro(..) => unreachable!(),
        }
    }
    fn refresh_buffers(&mut self) {
        let model = self.model.read();
        self.temporaries.name_buffer = model.name.to_string();
        self.temporaries.kind_buffer = model.kind;
        self.temporaries.comment_buffer = model.comment.to_string();
    }

    fn head_count(
        &mut self,
        _flattened_views: &mut HashMap<ViewUuid, (NetworkElementView, ViewUuid)>,
        flattened_views_status: &mut HashMap<ViewUuid, SelectionStatus>,
        flattened_represented_models: &mut HashMap<ModelUuid, ViewUuid>,
    ) {
        flattened_views_status.insert(*self.uuid(), self.temporaries.highlight.selected.into());
        flattened_represented_models.insert(*self.model_uuid(), *self.uuid);
    }

    fn deep_copy_clone(
        &self,
        uuid_present: &dyn Fn(&ViewUuid) -> bool,
        tlc: &mut HashMap<ViewUuid, NetworkElementView>,
        c: &mut HashMap<ViewUuid, NetworkElementView>,
        m: &mut HashMap<ModelUuid, NetworkElement>,
    ) {
        let old_model = self.model.read();

        let (view_uuid, model_uuid) = if uuid_present(&self.uuid) {
            (ViewUuid::now_v7(), ModelUuid::now_v7())
        } else {
            (*self.uuid, *old_model.uuid)
        };

        let modelish = if let Some(NetworkElement::Location(m)) = m.get(&old_model.uuid) {
            m.clone()
        } else {
            old_model.deep_copy_clone_inner(model_uuid, m)
        };

        let cloneish = ERef::new(Self {
            uuid: view_uuid.into(),
            model: modelish,
            temporaries: self.temporaries.clone(),
            position: self.position,
            bounds_rect: self.bounds_rect,
            custom_image: self.custom_image,
        });
        tlc.insert(view_uuid, cloneish.clone().into());
        c.insert(*self.uuid, cloneish.clone().into());
    }
}

fn new_network_association(
    line_type: NetworkAssociationLineType,
    source: (NetworkElement, NetworkElementView),
    source_arrowhead: NetworkAssociationArrowheadType,
    target: (NetworkElement, NetworkElementView),
    target_arrowhead: NetworkAssociationArrowheadType,
    color: MGlobalColor,
) -> (ERef<NetworkAssociation>, ERef<LinkViewT>) {
    let model = ERef::new(NetworkAssociation::new(
        ModelUuid::now_v7(),
        line_type,
        source.0,
        source_arrowhead,
        target.0,
        target_arrowhead,
    ));
    let view = new_network_association_view(model.clone(), source.1, target.1, color);

    (model, view)
}
fn new_network_association_view(
    model: ERef<NetworkAssociation>,
    source: NetworkElementView,
    target: NetworkElementView,
    color: MGlobalColor,
) -> ERef<LinkViewT> {
    let (sp, mp, tp) = multiconnection_view::init_points(
        std::iter::once((*source.uuid(), source.min_shape())),
        std::iter::once((*target.uuid(), target.min_shape())),
        None,
    );

    MulticonnectionView::new(
        ViewUuid::now_v7().into(),
        NetworkAssociationAdapter {
            model: model.clone(),
            temporaries: Default::default(),
            color,
        },
        vec![Ending::new_p(source, sp[0].clone())],
        vec![Ending::new_p(target, tp[0].clone())],
        mp,
    )
}

#[derive(
    Clone, serde::Serialize, nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize,
)]
pub struct NetworkAssociationAdapter {
    #[nh_context_serde(entity)]
    model: ERef<NetworkAssociation>,
    #[serde(skip_serializing)]
    #[nh_context_serde(skip_and_default)]
    temporaries: NetworkAssociationTemporaries,
    color: MGlobalColor,
}

#[derive(Clone, Default)]
struct NetworkAssociationTemporaries {
    arrow_data: HashMap<(bool, ModelUuid), ArrowData>,
    source_uuids: Vec<ModelUuid>,
    target_uuids: Vec<ModelUuid>,

    line_type_buffer: NetworkAssociationLineType,
    source_arrowhead_buffer: NetworkAssociationArrowheadType,
    source_multiplicity_buffer: String,
    source_role_buffer: String,
    source_reading_buffer: String,
    target_arrowhead_buffer: NetworkAssociationArrowheadType,
    target_multiplicity_buffer: String,
    target_role_buffer: String,
    target_reading_buffer: String,
    comment_buffer: String,
}

impl MulticonnectionAdapter<NetworkDomain> for NetworkAssociationAdapter {
    fn model(&self) -> NetworkElement {
        self.model.clone().into()
    }

    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }

    fn primary_color(&self, global_colors: &ColorBundle) -> egui::Color32 {
        global_colors
            .get(&self.color)
            .unwrap_or(egui::Color32::BLACK)
    }

    fn arrow_data(&self) -> &HashMap<(bool, ModelUuid), ArrowData> {
        &self.temporaries.arrow_data
    }

    fn source_uuids(&self) -> &[ModelUuid] {
        &self.temporaries.source_uuids
    }

    fn target_uuids(&self) -> &[ModelUuid] {
        &self.temporaries.target_uuids
    }

    fn flip_multiconnection(&mut self) -> Result<(), ()> {
        self.model.write().flip_multiconnection();
        Ok(())
    }

    fn show_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> PropertiesStatus<NetworkDomain> {
        ui.label("Line type:");
        egui::ComboBox::from_id_salt("line type")
            .selected_text(self.temporaries.line_type_buffer.as_str())
            .show_ui(ui, |ui| {
                for e in NetworkAssociationLineType::VARIANTS {
                    if ui
                        .selectable_value(&mut self.temporaries.line_type_buffer, e, e.as_str())
                        .changed()
                    {
                        commands.push(InsensitiveCommand::PropertyChange(
                            q.selected_views(),
                            NetworkPropChange::AssociationLineTypeChange(
                                self.temporaries.line_type_buffer,
                            ),
                        ));
                    }
                }
            });

        ui.label("Source arrowhead type:");
        egui::ComboBox::from_id_salt("source arrohead type")
            .selected_text(self.temporaries.source_arrowhead_buffer.as_str())
            .show_ui(ui, |ui| {
                for e in NetworkAssociationArrowheadType::VARIANTS {
                    if ui
                        .selectable_value(
                            &mut self.temporaries.source_arrowhead_buffer,
                            e,
                            e.as_str(),
                        )
                        .changed()
                    {
                        commands.push(InsensitiveCommand::PropertyChange(
                            q.selected_views(),
                            NetworkPropChange::AssociationArrowheadTypeChange(
                                false,
                                self.temporaries.source_arrowhead_buffer,
                            ),
                        ));
                    }
                }
            });

        if ui
            .labeled_text_edit_singleline(
                "Source multiplicity:",
                &mut self.temporaries.source_multiplicity_buffer,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::AssociationMultiplicityChange(
                    false,
                    self.temporaries.source_multiplicity_buffer.clone().into(),
                ),
            ));
        }
        if ui
            .labeled_text_edit_singleline("Source role:", &mut self.temporaries.source_role_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::AssociationRoleChange(
                    false,
                    self.temporaries.source_role_buffer.clone().into(),
                ),
            ));
        }
        if ui
            .labeled_text_edit_singleline(
                "Source reading:",
                &mut self.temporaries.source_reading_buffer,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::AssociationReadingChange(
                    false,
                    self.temporaries.source_reading_buffer.clone().into(),
                ),
            ));
        }

        ui.label("Target arrowhead type:");
        egui::ComboBox::from_id_salt("target arrohead type")
            .selected_text(self.temporaries.target_arrowhead_buffer.as_str())
            .show_ui(ui, |ui| {
                for e in NetworkAssociationArrowheadType::VARIANTS {
                    if ui
                        .selectable_value(
                            &mut self.temporaries.target_arrowhead_buffer,
                            e,
                            e.as_str(),
                        )
                        .changed()
                    {
                        commands.push(InsensitiveCommand::PropertyChange(
                            q.selected_views(),
                            NetworkPropChange::AssociationArrowheadTypeChange(
                                true,
                                self.temporaries.target_arrowhead_buffer,
                            ),
                        ));
                    }
                }
            });

        if ui
            .labeled_text_edit_singleline(
                "Target multiplicity:",
                &mut self.temporaries.target_multiplicity_buffer,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::AssociationMultiplicityChange(
                    true,
                    self.temporaries.target_multiplicity_buffer.clone().into(),
                ),
            ));
        }
        if ui
            .labeled_text_edit_singleline("Target role:", &mut self.temporaries.target_role_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::AssociationRoleChange(
                    true,
                    self.temporaries.target_role_buffer.clone().into(),
                ),
            ));
        }
        if ui
            .labeled_text_edit_singleline(
                "Target reading:",
                &mut self.temporaries.target_reading_buffer,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::AssociationReadingChange(
                    true,
                    self.temporaries.target_reading_buffer.clone().into(),
                ),
            ));
        }

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.temporaries.comment_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::CommentChange(self.temporaries.comment_buffer.clone().into()),
            ));
        }

        if ui.button("Switch source and destination").clicked() {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::FlipMulticonnection(FlipMulticonnection {}),
            ));
        }

        ui.label("Color:");
        if let Some(new_color) =
            crate::common::controller::mglobalcolor_edit_button(gdc, ui, &self.color)
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::ColorChange((0, new_color).into()),
            ));
        }

        PropertiesStatus::Shown
    }
    fn apply_change(
        &mut self,
        view_uuid: &ViewUuid,
        command: &InsensitiveCommand<
            NetworkOrdinalMovement,
            NetworkElementOrVertex,
            NetworkPropChange,
        >,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) {
        if let InsensitiveCommand::PropertyChange(_, property) = command {
            let mut model = self.model.write();
            match property {
                NetworkPropChange::AssociationLineTypeChange(line_type) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::AssociationLineTypeChange(model.line_type),
                    ));
                    model.line_type = *line_type;
                }
                NetworkPropChange::AssociationArrowheadTypeChange(t, arrowhead) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::AssociationArrowheadTypeChange(
                            *t,
                            if !t {
                                model.source_arrowhead
                            } else {
                                model.target_arrowhead
                            },
                        ),
                    ));
                    if !t {
                        model.source_arrowhead = *arrowhead;
                    } else {
                        model.target_arrowhead = *arrowhead;
                    }
                }
                NetworkPropChange::AssociationMultiplicityChange(t, multiplicity) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::AssociationMultiplicityChange(
                            *t,
                            if !t {
                                model.source_label_multiplicity.clone()
                            } else {
                                model.target_label_multiplicity.clone()
                            },
                        ),
                    ));
                    if !t {
                        model.source_label_multiplicity = multiplicity.clone();
                    } else {
                        model.target_label_multiplicity = multiplicity.clone();
                    }
                }
                NetworkPropChange::AssociationRoleChange(t, role) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::AssociationRoleChange(
                            *t,
                            if !t {
                                model.source_label_role.clone()
                            } else {
                                model.target_label_role.clone()
                            },
                        ),
                    ));
                    if !t {
                        model.source_label_role = role.clone();
                    } else {
                        model.target_label_role = role.clone();
                    }
                }
                NetworkPropChange::AssociationReadingChange(t, reading) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::AssociationReadingChange(
                            *t,
                            if !t {
                                model.source_label_reading.clone()
                            } else {
                                model.target_label_reading.clone()
                            },
                        ),
                    ));
                    if !t {
                        model.source_label_reading = reading.clone();
                    } else {
                        model.target_label_reading = reading.clone();
                    }
                }
                NetworkPropChange::CommentChange(comment) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::CommentChange(model.comment.clone()),
                    ));
                    model.comment = comment.clone();
                }
                NetworkPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        NetworkPropChange::ColorChange(ColorChangeData {
                            slot: 0,
                            color: self.color,
                        }),
                    ));
                    self.color = *color;
                }
                _ => {}
            }
        }
    }
    fn refresh_buffers(
        &mut self,
        _sources: &Vec<Ending<NetworkElementView>>,
        _targets: &Vec<Ending<NetworkElementView>>,
    ) {
        let model = self.model.read();

        fn ah(
            line_type: NetworkAssociationLineType,
            arrowhead_type: NetworkAssociationArrowheadType,
            multiplicity: &Arc<str>,
            role: &Arc<str>,
            reading: &Arc<str>,
        ) -> ArrowData {
            let line_type = match line_type {
                NetworkAssociationLineType::Solid => canvas::LineType::Solid,
                NetworkAssociationLineType::Dashed => canvas::LineType::Dashed,
                NetworkAssociationLineType::Dotted => canvas::LineType::Dotted,
            };
            let arrowhead_type = match arrowhead_type {
                NetworkAssociationArrowheadType::None => canvas::ArrowheadType::None,
                NetworkAssociationArrowheadType::OpenTriangle => {
                    canvas::ArrowheadType::OpenTriangle
                }
                NetworkAssociationArrowheadType::EmptyTriangle => {
                    canvas::ArrowheadType::EmptyTriangle
                }
                NetworkAssociationArrowheadType::FullTriangle => {
                    canvas::ArrowheadType::FullTriangle
                }
                NetworkAssociationArrowheadType::FullCircle => {
                    canvas::ArrowheadType::FullCircleSmall
                }
            };
            let multiplicity = if multiplicity.is_empty() {
                None
            } else {
                Some(multiplicity.clone())
            };
            let role = if role.is_empty() {
                None
            } else {
                Some(role.clone())
            };
            let reading = if reading.is_empty() {
                None
            } else {
                Some(reading.clone())
            };
            ArrowData {
                line_type,
                arrowhead_type,
                multiplicity,
                role,
                reading,
            }
        }

        self.temporaries.arrow_data.clear();
        self.temporaries.arrow_data.insert(
            (false, *model.source.uuid()),
            ah(
                model.line_type,
                model.source_arrowhead,
                &model.source_label_multiplicity,
                &model.source_label_role,
                &model.source_label_reading,
            ),
        );
        self.temporaries.arrow_data.insert(
            (true, *model.target.uuid()),
            ah(
                model.line_type,
                model.target_arrowhead,
                &model.target_label_multiplicity,
                &model.target_label_role,
                &model.target_label_reading,
            ),
        );

        self.temporaries.source_uuids.clear();
        self.temporaries.source_uuids.push(*model.source.uuid());
        self.temporaries.target_uuids.clear();
        self.temporaries.target_uuids.push(*model.target.uuid());

        self.temporaries.line_type_buffer = model.line_type;
        self.temporaries.source_arrowhead_buffer = model.source_arrowhead;
        self.temporaries.source_multiplicity_buffer = model.source_label_multiplicity.to_string();
        self.temporaries.source_role_buffer = model.source_label_role.to_string();
        self.temporaries.source_reading_buffer = model.source_label_reading.to_string();
        self.temporaries.target_arrowhead_buffer = model.target_arrowhead;
        self.temporaries.target_multiplicity_buffer = model.target_label_multiplicity.to_string();
        self.temporaries.target_role_buffer = model.target_label_role.to_string();
        self.temporaries.target_reading_buffer = model.target_label_reading.to_string();
        self.temporaries.comment_buffer = model.comment.to_string();
    }

    fn deep_copy_init(
        &self,
        new_uuid: ModelUuid,
        m: &mut HashMap<ModelUuid, NetworkElement>,
    ) -> Self
    where
        Self: Sized,
    {
        let old_model = self.model.read();

        let model = if let Some(NetworkElement::Association(m)) = m.get(&old_model.uuid) {
            m.clone()
        } else {
            old_model.deep_copy_clone_inner(new_uuid, m)
        };

        Self {
            model,
            temporaries: self.temporaries.clone(),
            color: self.color,
        }
    }

    fn deep_copy_finish(&mut self, m: &HashMap<ModelUuid, NetworkElement>) {
        self.model.write().deep_copy_relink(m);
    }
}

pub fn new_network_note(
    text: Arc<str>,
    position: egui::Pos2,
    align: egui::Align2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> (ERef<NetworkNote>, ERef<NetworkNoteView>) {
    let model = ERef::new(NetworkNote::new(ModelUuid::now_v7(), text));
    let view = new_network_note_view(
        model.clone(),
        position,
        align,
        background_color,
        request_focus,
    );

    (model, view)
}
pub fn new_network_note_view(
    model: ERef<NetworkNote>,
    position: egui::Pos2,
    align: egui::Align2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> ERef<NetworkNoteView> {
    let m = model.read();
    ERef::new(NetworkNoteView {
        uuid: ViewUuid::now_v7().into(),
        model: model.clone(),

        temporaries: NetworkNoteViewTemporaries {
            request_focus,
            text_buffer: m.text.to_string(),
            dragged_shape: None,
            highlight: canvas::Highlight::from_selected(request_focus),
        },
        position,
        align,
        bounds_rect: egui::Rect::from_min_max(position, position),
        background_color,
    })
}

#[derive(nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
#[nh_context_serde(is_entity)]
pub struct NetworkNoteView {
    uuid: Arc<ViewUuid>,
    #[nh_context_serde(entity)]
    pub model: ERef<NetworkNote>,

    #[nh_context_serde(skip_and_default)]
    temporaries: NetworkNoteViewTemporaries,
    pub position: egui::Pos2,
    align: egui::Align2,
    pub bounds_rect: egui::Rect,
    background_color: MGlobalColor,
}

#[derive(Clone, Default)]
struct NetworkNoteViewTemporaries {
    request_focus: bool,
    text_buffer: String,

    dragged_shape: Option<NhShape>,
    highlight: canvas::Highlight,
}

impl NetworkNoteView {
    const CORNER_SIZE: f32 = 10.0;
}

impl Entity for NetworkNoteView {
    fn tagged_uuid(&self) -> EntityUuid {
        (*self.uuid).into()
    }
}

impl View for NetworkNoteView {
    fn uuid(&self) -> Arc<ViewUuid> {
        self.uuid.clone()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }
}

impl ElementController<NetworkElement> for NetworkNoteView {
    fn model(&self) -> NetworkElement {
        self.model.clone().into()
    }

    fn min_shape(&self) -> NhShape {
        NhShape::Rect {
            inner: self.bounds_rect,
        }
    }

    fn position(&self) -> egui::Pos2 {
        self.position
    }
}

impl ElementControllerGen2<NetworkDomain> for NetworkNoteView {
    fn show_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> PropertiesStatus<NetworkDomain> {
        if !self.temporaries.highlight.selected {
            return PropertiesStatus::NotShown;
        }

        ui.label("Model properties");

        if ui
            .labeled_text_edit_multiline2(
                "Text:",
                &mut self.temporaries.text_buffer,
                self.temporaries.request_focus,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::NameChange(self.temporaries.text_buffer.clone().into()),
            ));
        }
        self.temporaries.request_focus = false;

        ui.label("View properties");

        ui.horizontal(|ui| {
            let egui::Pos2 { mut x, mut y } = self.position;

            ui.label("x");
            if ui.add(egui::DragValue::new(&mut x).speed(1.0)).changed() {
                commands.push(InsensitiveCommand::MovePositional(
                    q.selected_views(),
                    egui::Vec2::new(x - self.position.x, 0.0),
                ));
            }
            ui.label("y");
            if ui.add(egui::DragValue::new(&mut y).speed(1.0)).changed() {
                commands.push(InsensitiveCommand::MovePositional(
                    q.selected_views(),
                    egui::Vec2::new(0.0, y - self.position.y),
                ));
            }
        });

        egui::ComboBox::new("horizontal align", "Horizontal align")
            .selected_text(format!("{:?}", self.align.x()))
            .show_ui(ui, |ui| {
                let mut tmp_x = self.align.x();
                for e in [egui::Align::Min, egui::Align::Center, egui::Align::Max] {
                    if ui
                        .selectable_value(&mut tmp_x, e, format!("{:?}", e))
                        .changed()
                    {
                        commands.push(InsensitiveCommand::PropertyChange(
                            q.selected_views(),
                            NetworkPropChange::NoteAlignChange(Some(tmp_x), None),
                        ));
                    }
                }
            });
        egui::ComboBox::new("vertical align", "Vertical align")
            .selected_text(format!("{:?}", self.align.y()))
            .show_ui(ui, |ui| {
                let mut tmp_y = self.align.y();
                for e in [egui::Align::Min, egui::Align::Center, egui::Align::Max] {
                    if ui
                        .selectable_value(&mut tmp_y, e, format!("{:?}", e))
                        .changed()
                    {
                        commands.push(InsensitiveCommand::PropertyChange(
                            q.selected_views(),
                            NetworkPropChange::NoteAlignChange(None, Some(tmp_y)),
                        ));
                    }
                }
            });

        ui.label("Background color:");
        if let Some(new_color) =
            crate::common::controller::mglobalcolor_edit_button(gdc, ui, &self.background_color)
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                NetworkPropChange::ColorChange((0, new_color).into()),
            ));
        }

        PropertiesStatus::Shown
    }

    fn draw_in(
        &mut self,
        _q: &<NetworkDomain as Domain>::QueryableT<'_>,
        context: &GlobalDrawingContext,
        settings: &<NetworkDomain as Domain>::SettingsT,
        canvas: &mut dyn NhCanvas,
        tool: &Option<(egui::Pos2, &NaiveNetworkTool)>,
    ) -> TargettingStatus {
        let read = self.model.read();

        let align_offset = egui::Vec2 {
            x: match self.align.x() {
                egui::Align::Min => -Self::CORNER_SIZE,
                egui::Align::Center => 0.0,
                egui::Align::Max => Self::CORNER_SIZE,
            },
            y: match self.align.y() {
                egui::Align::Min => Self::CORNER_SIZE,
                egui::Align::Center => 0.0,
                egui::Align::Max => -Self::CORNER_SIZE,
            },
        };
        self.bounds_rect = canvas
            .measure_text(
                self.position,
                self.align,
                &read.text,
                canvas::CLASS_MIDDLE_FONT_SIZE,
            )
            .expand2(egui::Vec2 {
                x: Self::CORNER_SIZE,
                y: Self::CORNER_SIZE,
            })
            .translate(align_offset);

        canvas.draw_polygon(
            [
                self.bounds_rect.min,
                egui::Pos2::new(self.bounds_rect.min.x, self.bounds_rect.max.y),
                self.bounds_rect.max,
                egui::Pos2::new(
                    self.bounds_rect.max.x,
                    self.bounds_rect.min.y + Self::CORNER_SIZE,
                ),
                egui::Pos2::new(
                    self.bounds_rect.max.x - Self::CORNER_SIZE,
                    self.bounds_rect.min.y,
                ),
            ]
            .into_iter()
            .collect(),
            context
                .global_colors
                .get(&self.background_color)
                .unwrap_or(egui::Color32::WHITE),
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            self.temporaries.highlight,
        );
        canvas.draw_polygon(
            [
                egui::Pos2::new(
                    self.bounds_rect.max.x,
                    self.bounds_rect.min.y + Self::CORNER_SIZE,
                ),
                egui::Pos2::new(
                    self.bounds_rect.max.x - Self::CORNER_SIZE,
                    self.bounds_rect.min.y + Self::CORNER_SIZE,
                ),
                egui::Pos2::new(
                    self.bounds_rect.max.x - Self::CORNER_SIZE,
                    self.bounds_rect.min.y,
                ),
            ]
            .into_iter()
            .collect(),
            context
                .global_colors
                .get(&self.background_color)
                .unwrap_or(egui::Color32::WHITE),
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            self.temporaries.highlight,
        );
        canvas.draw_text(
            self.position + align_offset,
            self.align,
            &read.text,
            canvas::CLASS_MIDDLE_FONT_SIZE,
            egui::Color32::BLACK,
        );

        // Draw buttons
        if let Some(ui_scale) = canvas
            .ui_scale()
            .filter(|_| self.temporaries.highlight.selected)
        {
            draw_element_button_rects(settings, canvas, self.bounds_rect.right_top(), ui_scale);
        }

        if canvas.ui_scale().is_some() {
            if self.temporaries.dragged_shape.is_some() {
                canvas.draw_line(
                    [
                        egui::Pos2::new(self.bounds_rect.min.x, self.bounds_rect.center().y),
                        egui::Pos2::new(self.bounds_rect.max.x, self.bounds_rect.center().y),
                    ],
                    canvas::Stroke::new_solid(1.0, egui::Color32::BLUE),
                    canvas::Highlight::NONE,
                );
                canvas.draw_line(
                    [
                        egui::Pos2::new(self.bounds_rect.center().x, self.bounds_rect.min.y),
                        egui::Pos2::new(self.bounds_rect.center().x, self.bounds_rect.max.y),
                    ],
                    canvas::Stroke::new_solid(1.0, egui::Color32::BLUE),
                    canvas::Highlight::NONE,
                );
            }

            // Draw targetting rectangle
            if let Some(t) = tool
                .as_ref()
                .filter(|e| self.min_shape().contains(e.0))
                .map(|e| e.1)
            {
                canvas.draw_polygon(
                    [
                        self.bounds_rect.min,
                        egui::Pos2::new(self.bounds_rect.min.x, self.bounds_rect.max.y),
                        self.bounds_rect.max,
                        egui::Pos2::new(
                            self.bounds_rect.max.x,
                            self.bounds_rect.min.y + Self::CORNER_SIZE,
                        ),
                        egui::Pos2::new(
                            self.bounds_rect.max.x - Self::CORNER_SIZE,
                            self.bounds_rect.min.y,
                        ),
                    ]
                    .into_iter()
                    .collect(),
                    t.targetting_for_section(Ok(self.model())),
                    canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                    canvas::Highlight::NONE,
                );
                TargettingStatus::Drawn
            } else {
                TargettingStatus::NotDrawn
            }
        } else {
            TargettingStatus::NotDrawn
        }
    }

    fn handle_event(
        &mut self,
        event: InputEvent,
        ehc: &EventHandlingContext,
        settings: &<NetworkDomain as Domain>::SettingsT,
        q: &<NetworkDomain as Domain>::QueryableT<'_>,
        tool: &mut Option<NaiveNetworkTool>,
        commands: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
    ) -> EventHandlingStatus {
        match event {
            InputEvent::MouseDown(pos) => {
                if !self.min_shape().contains(pos) {
                    return EventHandlingStatus::NotHandled;
                }
                self.temporaries.dragged_shape = Some(self.min_shape());
                EventHandlingStatus::HandledByElement
            }
            InputEvent::MouseUp(_) => {
                if self.temporaries.dragged_shape.is_some() {
                    self.temporaries.dragged_shape = None;
                    EventHandlingStatus::HandledByElement
                } else {
                    EventHandlingStatus::NotHandled
                }
            }
            InputEvent::Click(pos)
                if self.temporaries.highlight.selected
                    && let Some(f) = handle_element_button_click(
                        settings,
                        self.bounds_rect.right_top(),
                        ehc.ui_scale,
                        pos,
                    ) =>
            {
                let (initial_stage, current_stage, result, event_lock) =
                    f(self.model.clone().into());
                *tool = Some(NaiveNetworkTool {
                    uuid: uuid::Uuid::nil(),
                    initial_stage,
                    current_stage,
                    result,
                    event_lock,
                    is_spent: Some(false),
                });
                EventHandlingStatus::HandledByContainer
            }
            InputEvent::Click(pos) if self.min_shape().contains(pos) => {
                if let Some(tool) = tool {
                    tool.add_click(Ok(self.model()), pos);
                } else {
                    if ehc
                        .modifier_settings
                        .hold_selection
                        .is_none_or(|e| !ehc.modifiers.is_superset_of(e))
                    {
                        self.temporaries.highlight.selected = true;
                    } else {
                        self.temporaries.highlight.selected = !self.temporaries.highlight.selected;
                    }
                }

                EventHandlingStatus::HandledByElement
            }
            InputEvent::Drag { delta, .. } if self.temporaries.dragged_shape.is_some() => {
                let translated_real_shape =
                    self.temporaries.dragged_shape.unwrap().translate(delta);
                self.temporaries.dragged_shape = Some(translated_real_shape);
                let coerced_pos = if self.temporaries.highlight.selected {
                    ehc.snap_manager.coerce(translated_real_shape, |e| {
                        !ehc.all_elements
                            .get(e)
                            .is_some_and(|e| *e != SelectionStatus::NotSelected)
                    })
                } else {
                    ehc.snap_manager
                        .coerce(translated_real_shape, |e| *e != *self.uuid)
                };
                let coerced_delta = coerced_pos - self.bounds_rect.center();

                if self.temporaries.highlight.selected {
                    commands.push(InsensitiveCommand::MovePositional(
                        q.selected_views(),
                        coerced_delta,
                    ));
                } else {
                    commands.push(InsensitiveCommand::MovePositional(
                        std::iter::once(*self.uuid).collect(),
                        coerced_delta,
                    ));
                }

                EventHandlingStatus::HandledByElement
            }
            _ => EventHandlingStatus::NotHandled,
        }
    }

    fn apply_command(
        &mut self,
        _diagram_model: &ERef<NetworkDiagram>,
        command: &InsensitiveCommand<
            NetworkOrdinalMovement,
            NetworkElementOrVertex,
            NetworkPropChange,
        >,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<NetworkOrdinalMovement, NetworkElementOrVertex, NetworkPropChange>,
        >,
        affected_models: &mut HashSet<ModelUuid>,
    ) {
        match command {
            InsensitiveCommand::HighlightAll(set, h) => {
                self.temporaries.highlight = self.temporaries.highlight.combine(*set, *h);
            }
            InsensitiveCommand::HighlightSpecific(uuids, set, h) => {
                if uuids.contains(&*self.uuid) {
                    self.temporaries.highlight = self.temporaries.highlight.combine(*set, *h);
                }
            }
            InsensitiveCommand::SelectByDrag(rect, retain) => {
                self.temporaries.highlight.selected = (self.temporaries.highlight.selected
                    && *retain)
                    || self.min_shape().is_contained_within(*rect);
            }
            InsensitiveCommand::MovePositional(uuids, _) if !uuids.contains(&*self.uuid) => {}
            InsensitiveCommand::MovePositional(_, delta)
            | InsensitiveCommand::MovePositionalAll(delta) => {
                self.position += *delta;
                undo_accumulator.push(InsensitiveCommand::MovePositional(
                    std::iter::once(*self.uuid).collect(),
                    -*delta,
                ));
            }
            InsensitiveCommand::ResizeElementsBy(..)
            | InsensitiveCommand::ResizeElementTo(..)
            | InsensitiveCommand::DeleteSpecificElements(..)
            | InsensitiveCommand::AddDependency { .. }
            | InsensitiveCommand::RemoveDependency { .. }
            | InsensitiveCommand::ArrangeSpecificElements(..)
            | InsensitiveCommand::MoveOrdinal(..) => {}
            InsensitiveCommand::PropertyChange(uuids, property) => {
                if uuids.contains(&*self.uuid) {
                    affected_models.insert(*self.model.read().uuid);
                    let mut model = self.model.write();
                    match property {
                        NetworkPropChange::NameChange(text) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::NameChange(model.text.clone()),
                            ));
                            model.text = text.clone();
                        }
                        NetworkPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::ColorChange(ColorChangeData {
                                    slot: 0,
                                    color: self.background_color,
                                }),
                            ));
                            self.background_color = *color;
                        }
                        NetworkPropChange::NoteAlignChange(x, y) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                NetworkPropChange::NoteAlignChange(
                                    Some(self.align.x()),
                                    Some(self.align.y()),
                                ),
                            ));
                            if let Some(x) = x {
                                self.align.0[0] = *x;
                            }
                            if let Some(y) = y {
                                self.align.0[1] = *y;
                            }
                        }
                        _ => {}
                    }
                }
            }
            InsensitiveCommand::Macro(..) => unreachable!(),
        }
    }
    fn refresh_buffers(&mut self) {
        let model = self.model.read();
        self.temporaries.text_buffer = model.text.to_string();
    }

    fn head_count(
        &mut self,
        _flattened_views: &mut HashMap<ViewUuid, (NetworkElementView, ViewUuid)>,
        flattened_views_status: &mut HashMap<ViewUuid, SelectionStatus>,
        flattened_represented_models: &mut HashMap<ModelUuid, ViewUuid>,
    ) {
        flattened_views_status.insert(*self.uuid(), self.temporaries.highlight.selected.into());
        flattened_represented_models.insert(*self.model_uuid(), *self.uuid);
    }

    fn deep_copy_clone(
        &self,
        uuid_present: &dyn Fn(&ViewUuid) -> bool,
        tlc: &mut HashMap<ViewUuid, NetworkElementView>,
        c: &mut HashMap<ViewUuid, NetworkElementView>,
        m: &mut HashMap<ModelUuid, NetworkElement>,
    ) {
        let old_model = self.model.read();

        let (view_uuid, model_uuid) = if uuid_present(&self.uuid) {
            (ViewUuid::now_v7(), ModelUuid::now_v7())
        } else {
            (*self.uuid, *old_model.uuid)
        };

        let modelish = if let Some(NetworkElement::Note(m)) = m.get(&old_model.uuid) {
            m.clone()
        } else {
            old_model.deep_copy_clone_inner(model_uuid, m)
        };

        let cloneish = ERef::new(Self {
            uuid: view_uuid.into(),
            model: modelish,
            temporaries: self.temporaries.clone(),
            position: self.position,
            align: self.align,
            bounds_rect: self.bounds_rect,
            background_color: self.background_color,
        });
        tlc.insert(view_uuid, cloneish.clone().into());
        c.insert(*self.uuid, cloneish.clone().into());
    }
}
