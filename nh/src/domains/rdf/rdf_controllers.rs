use super::rdf_models::{
    RdfDiagram, RdfElement, RdfGraph, RdfLiteral, RdfNode, RdfPredicate, RdfTargettableElement,
};
use crate::common::canvas::{self, NhCanvas, NhShape};
use crate::common::controller::{
    ColorBundle, ColorChangeData, ControllerAdapter, DiagramAdapter, DiagramController,
    DiagramControllerGen2, Domain, ElementController, ElementControllerGen2, EventHandlingContext,
    EventHandlingStatus, GenericQueryable, GlobalDrawingContext, InputEvent, InsensitiveCommand,
    MGlobalColor, MultiDiagramController, ProjectCommand, PropertiesStatus, Queryable,
    SelectionStatus, TargettingStatus, Tool, TryMerge, View, draw_clipboard_elements,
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
use crate::common::ui_ext::UiExt;
use crate::common::uuid::{ControllerUuid, ModelUuid, ViewUuid};
use crate::common::views::multiconnection_view::{
    self, ArrowData, Ending, FlipMulticonnection, MulticonnectionAdapter, MulticonnectionView,
    VertexInformation,
};
use crate::common::views::package_view::{PackageAdapter, PackageView};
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

pub struct RdfDomain;
impl Domain for RdfDomain {
    type SettingsT = RdfSettings;
    type CommonElementT = RdfElement;
    type DiagramModelT = RdfDiagram;
    type CommonElementViewT = RdfElementView;
    type ViewTargettingSectionT = RdfElement;
    type QueryableT<'a> = GenericQueryable<'a, Self>;
    type ToolT = NaiveRdfTool;
    type OrdinalMovementT = RdfOrdinalMovement;
    type AddCommandElementT = RdfElementOrVertex;
    type PropChangeT = RdfPropChange;
}

type PackageViewT = PackageView<RdfDomain, RdfGraphAdapter>;
type LinkViewT = MulticonnectionView<RdfDomain, RdfPredicateAdapter>;

#[derive(Clone, Copy, Debug)]
pub struct RdfOrdinalMovement {}

#[derive(Clone)]
pub enum RdfPropChange {
    NameChange(Arc<str>),
    IriChange(Arc<str>),

    ContentChange(Arc<str>),
    DataTypeChange(Arc<str>),
    LangTagChange(Arc<str>),

    ColorChange(ColorChangeData),
    CommentChange(Arc<str>),
    FlipMulticonnection(FlipMulticonnection),
}

impl Debug for RdfPropChange {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result<(), std::fmt::Error> {
        write!(
            f,
            "RdfPropChange::{}",
            match self {
                Self::NameChange(name) => format!("NameChange({})", name),
                Self::IriChange(iri) => format!("IriChange({})", iri),

                Self::ContentChange(content) => format!("ContentChange({})", content),
                Self::DataTypeChange(datatype) => format!("DataTypeChange({})", datatype),
                Self::LangTagChange(langtag) => format!("LangTagChange({})", langtag),

                Self::ColorChange(_color) => "ColorChange(..)".to_string(),
                Self::CommentChange(comment) => format!("CommentChange({})", comment),
                Self::FlipMulticonnection(_) => "FlipMulticonnection".to_string(),
            }
        )
    }
}

impl TryFrom<&RdfPropChange> for FlipMulticonnection {
    type Error = ();

    fn try_from(value: &RdfPropChange) -> Result<Self, Self::Error> {
        match value {
            RdfPropChange::FlipMulticonnection(v) => Ok(*v),
            _ => Err(()),
        }
    }
}

impl From<ColorChangeData> for RdfPropChange {
    fn from(value: ColorChangeData) -> Self {
        RdfPropChange::ColorChange(value)
    }
}
impl TryFrom<RdfPropChange> for ColorChangeData {
    type Error = ();

    fn try_from(value: RdfPropChange) -> Result<Self, Self::Error> {
        match value {
            RdfPropChange::ColorChange(v) => Ok(v),
            _ => Err(()),
        }
    }
}

impl TryMerge for RdfPropChange {
    fn try_merge(&self, newer: &Self) -> Option<Self>
    where
        Self: Sized,
    {
        match (self, newer) {
            (Self::NameChange(_), newer @ Self::NameChange(_))
            | (Self::IriChange(_), newer @ Self::IriChange(_))
            | (Self::ContentChange(_), newer @ Self::ContentChange(_))
            | (Self::DataTypeChange(_), newer @ Self::DataTypeChange(_))
            | (Self::LangTagChange(_), newer @ Self::LangTagChange(_))
            | (Self::CommentChange(_), newer @ Self::CommentChange(_)) => Some(newer.clone()),
            _ => None,
        }
    }
}

#[derive(Clone, derive_more::From, derive_more::TryInto)]
pub enum RdfElementOrVertex {
    Element(RdfElementView),
    Vertex(VertexInformation),
}

impl Debug for RdfElementOrVertex {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result<(), std::fmt::Error> {
        write!(f, "RdfElementOrVertex::???")
    }
}

#[derive(Clone, derive_more::From, nh_derive::View, nh_derive::NhContextSerDeTag)]
#[view(default_passthrough = "eref", domain = "RdfDomain")]
#[nh_context_serde(uuid_type = ViewUuid)]
pub enum RdfElementView {
    Graph(ERef<PackageViewT>),
    Literal(ERef<RdfLiteralView>),
    Node(ERef<RdfNodeView>),
    Predicate(ERef<LinkViewT>),
}

#[derive(serde::Serialize, nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
pub struct RdfControllerAdapter {
    #[nh_context_serde(entity)]
    model: ERef<RdfDiagram>,
}

impl ControllerAdapter<RdfDomain> for RdfControllerAdapter {
    type DiagramViewT = DiagramControllerGen2<RdfDomain, RdfDiagramAdapter>;

    fn model(&self) -> ERef<RdfDiagram> {
        self.model.clone()
    }
    fn clone_with_model(&self, new_model: ERef<RdfDiagram>) -> Self {
        Self { model: new_model }
    }
    fn controller_type(&self) -> &'static str {
        "rdf"
    }

    fn model_transitive_closure(&self, when_deleting: HashSet<ModelUuid>) -> HashSet<ModelUuid> {
        super::rdf_models::transitive_closure(&self.model.read(), when_deleting)
    }

    fn delete_elements(
        &mut self,
        uuids: &HashSet<ModelUuid>,
        undo: &mut Vec<(ModelUuid, RdfElement, BucketNoT, PositionNoT)>,
    ) {
        self.model.write().delete_elements(uuids, undo)
    }

    fn show_add_shared_diagram_menu(
        &self,
        _gdc: &GlobalDrawingContext,
        ui: &mut egui::Ui,
    ) -> Option<ERef<Self::DiagramViewT>> {
        if ui.button("RDF Diagram").clicked() {
            return Some(Self::DiagramViewT::new(
                ViewUuid::now_v7().into(),
                "New RDF Diagram".to_owned().into(),
                RdfDiagramAdapter::new(self.model.clone()),
                vec![],
            ));
        }
        None
    }
}

#[derive(
    Clone, serde::Serialize, nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize,
)]
pub struct RdfDiagramAdapter {
    #[nh_context_serde(entity)]
    model: ERef<RdfDiagram>,
    background_color: MGlobalColor,
    #[serde(skip)]
    #[nh_context_serde(skip_and_default)]
    buffer: RdfDiagramBuffer,
}

#[derive(Clone, Default)]
struct RdfDiagramBuffer {
    name: String,
    comment: String,
}

impl RdfDiagramAdapter {
    fn new(model: ERef<RdfDiagram>) -> Self {
        let m = model.read();
        Self {
            model: model.clone(),
            background_color: MGlobalColor::None,
            buffer: RdfDiagramBuffer {
                name: m.name.to_string(),
                comment: m.comment.to_string(),
            },
        }
    }
}

impl DiagramAdapter<RdfDomain> for RdfDiagramAdapter {
    fn diagram_type(&self) -> &'static str {
        "rdf"
    }
    fn model(&self) -> ERef<RdfDiagram> {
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
        q: &<RdfDomain as Domain>::QueryableT<'_>,
        element: RdfElement,
    ) -> Result<RdfElementView, HashSet<ModelUuid>> {
        let v = match element {
            RdfElement::Graph(inner) => new_rdf_graph_view(
                inner,
                egui::Rect {
                    min: egui::Pos2::ZERO,
                    max: egui::Pos2::new(100.0, 100.0),
                },
                MGlobalColor::None,
                false,
            )
            .into(),
            RdfElement::Literal(inner) => {
                new_rdf_literal_view(inner, egui::Pos2::ZERO, MGlobalColor::None, false).into()
            }
            RdfElement::Node(inner) => {
                new_rdf_node_view(inner, egui::Pos2::ZERO, MGlobalColor::None, false).into()
            }
            RdfElement::Predicate(inner) => {
                let m = inner.read();
                let (sid, tid) = (m.source.read().uuid(), m.target.uuid());
                let (source_view, target_view) = match (q.get_view_for(&sid), q.get_view_for(&tid))
                {
                    (Some(sv), Some(tv)) => (sv, tv),
                    _ => return Err(HashSet::from([*sid, *tid])),
                };
                new_rdf_predicate_view(inner.clone(), source_view, target_view).into()
            }
        };

        Ok(v)
    }
    fn label_for(&self, e: &RdfElement) -> Arc<str> {
        match e {
            RdfElement::Graph(inner) => inner.read().iri.clone(),
            RdfElement::Literal(inner) => inner.read().content.clone(),
            RdfElement::Node(inner) => inner.read().iri.clone(),
            RdfElement::Predicate(inner) => inner.read().iri.clone(),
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
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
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
                RdfPropChange::ColorChange((0, new_color).into()),
            ));
        }
    }
    fn show_model_props_fun(
        &mut self,
        view_uuid: &ViewUuid,
        _drawing_context: &GlobalDrawingContext,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        >,
    ) {
        if ui
            .labeled_text_edit_singleline("Name:", &mut self.buffer.name)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                std::iter::once(*view_uuid).collect(),
                RdfPropChange::NameChange(self.buffer.name.clone().into()),
            ));
        };

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.buffer.comment)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                std::iter::once(*view_uuid).collect(),
                RdfPropChange::CommentChange(self.buffer.comment.clone().into()),
            ));
        }
    }

    fn apply_property_change_fun(
        &mut self,
        view_uuid: &ViewUuid,
        command: &InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        >,
    ) {
        if let InsensitiveCommand::PropertyChange(_, property) = command {
            let mut model = self.model.write();
            match property {
                RdfPropChange::NameChange(name) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        RdfPropChange::NameChange(model.name.clone()),
                    ));
                    model.name = name.clone();
                }
                RdfPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        RdfPropChange::ColorChange(ColorChangeData {
                            slot: 0,
                            color: self.background_color,
                        }),
                    ));
                    self.background_color = *color;
                }
                RdfPropChange::CommentChange(comment) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        RdfPropChange::CommentChange(model.comment.clone()),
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
        _q: &<RdfDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        _local_commands: &mut Vec<
            InsensitiveCommand<
                <RdfDomain as Domain>::OrdinalMovementT,
                <RdfDomain as Domain>::AddCommandElementT,
                <RdfDomain as Domain>::PropChangeT,
            >,
        >,
        project_commands: &mut Vec<ProjectCommand>,
    ) {
        // TODO: re-enable when sophia's getrandom dependency gets updated
        #[cfg(not(target_arch = "wasm32"))]
        {
            /* TODO: RDF import & export
            if ui.button("Import RDF data").clicked() {}
            */
            if ui.button("SPARQL Queries").clicked() {
                let uuid = uuid::Uuid::now_v7();
                project_commands.push(ProjectCommand::AddCustomTab(
                    uuid,
                    Arc::new(RwLock::new(super::rdf_queries::SparqlQueriesTab::new(
                        self.model.clone(),
                    ))),
                ));
            }
            ui.separator();
        }
    }
    fn try_handle_custom_shortcut(
        &mut self,
        settings: &RdfSettings,
        modifiers: egui::Modifiers,
        key: egui::Key,
    ) -> PropertiesStatus<RdfDomain> {
        if let Some((uuid, ts)) = settings
            .palette
            .read()
            .unwrap()
            .find_matching_tool_stage(modifiers, key)
        {
            PropertiesStatus::ToolRequest(Some(NaiveRdfTool {
                uuid,
                initial_stage: ts.clone(),
                current_stage: ts,
                result: PartialRdfElement::None,
                event_lock: false,
                is_spent: None,
            }))
        } else {
            PropertiesStatus::Shown
        }
    }

    fn deep_copy(&self) -> (Self, HashMap<ModelUuid, RdfElement>) {
        let (new_model, models) = super::rdf_models::deep_copy_diagram(&self.model.read());
        (
            Self {
                model: new_model,
                ..self.clone()
            },
            models,
        )
    }
    fn enumerate_models(&self) -> (Self, HashMap<ModelUuid, RdfElement>) {
        let models = super::rdf_models::enumerate_diagram(&self.model.read());
        (self.clone(), models)
    }
    fn top_sort_info(
        &self,
        m: &<RdfDomain as Domain>::CommonElementT,
    ) -> crate::common::model::ModelTopSortInfo {
        super::rdf_models::top_sort_info(m)
    }
}

fn new_controlller(
    model: ERef<RdfDiagram>,
    name: String,
    elements: Vec<RdfElementView>,
) -> (ViewUuid, ERef<dyn DiagramController>) {
    let uuid = ViewUuid::now_v7();
    (
        uuid,
        ERef::new(MultiDiagramController::new(
            ControllerUuid::now_v7(),
            RdfControllerAdapter {
                model: model.clone(),
            },
            vec![DiagramControllerGen2::new(
                uuid.into(),
                name.into(),
                RdfDiagramAdapter::new(model),
                elements,
            )],
        )),
    )
}

pub fn new(name: &str) -> (ViewUuid, ERef<dyn DiagramController>) {
    let diagram = ERef::new(RdfDiagram::new(ModelUuid::now_v7(), name.to_arc(), vec![]));
    new_controlller(diagram, name.to_owned(), vec![])
}

pub fn demo(name: &str) -> (ViewUuid, ERef<dyn DiagramController>) {
    let (node, node_view) = new_rdf_node(
        "http://www.w3.org/People/EM/contact#me".to_arc(),
        egui::Pos2::new(300.0, 100.0),
        MGlobalColor::None,
        false,
    );

    let (literal_model, literal_view) = new_rdf_literal(
        "Eric Miller".to_arc(),
        "http://www.w3.org/2001/XMLSchema#string".to_arc(),
        "en".to_arc(),
        egui::Pos2::new(300.0, 200.0),
        MGlobalColor::None,
        false,
    );

    let (predicate, predicate_view) = new_rdf_predicate(
        "http://www.w3.org/2000/10/swap/pim/contact#fullName".to_arc(),
        (node.clone(), node_view.clone().into()),
        (literal_model.clone().into(), literal_view.clone().into()),
    );

    let (graph, graph_view) = new_rdf_graph(
        "http://subgraph".to_arc(),
        egui::Rect::from_x_y_ranges(100.0..=500.0, 300.0..=500.0),
        MGlobalColor::None,
        false,
    );

    let diagram = ERef::new(RdfDiagram::new(
        ModelUuid::now_v7(),
        name.to_arc(),
        vec![
            node.into(),
            literal_model.into(),
            predicate.into(),
            graph.into(),
        ],
    ));
    new_controlller(
        diagram,
        name.to_owned(),
        vec![
            node_view.into(),
            literal_view.into(),
            predicate_view.into(),
            graph_view.into(),
        ],
    )
}

pub fn stress_test<const N1: usize, const DX: u32, const DY: u32>(
    name: &str,
) -> (ViewUuid, ERef<dyn DiagramController>) {
    let (mut models, mut views): (Vec<_>, Vec<_>) = Default::default();

    for xx in 0..N1 {
        for yy in 0..100 {
            let (node_st, node_st_view) = new_rdf_node(
                "http://www.w3.org/People/EM/contact#me".to_arc(),
                egui::Pos2::new(100.0 + xx as f32 * DX as f32, 200.0 + yy as f32 * DY as f32),
                MGlobalColor::None,
                false,
            );
            models.push(node_st.into());
            views.push(node_st_view.into());
        }
    }

    let diagram = ERef::new(RdfDiagram::new(ModelUuid::now_v7(), name.to_arc(), models));
    new_controlller(diagram, name.to_owned(), views)
}

pub fn deserializer(
    uuid: ControllerUuid,
    d: &mut NhDeserializer,
) -> Result<ERef<dyn DiagramController>, NhDeserializeError> {
    Ok(d.get_entity::<MultiDiagramController<
        RdfDomain,
        RdfControllerAdapter,
        DiagramControllerGen2<RdfDomain, RdfDiagramAdapter>,
    >>(&uuid)?)
}

pub struct RdfSettings {
    palette: RwLock<ToolPalette<RdfToolStage, RdfDomain>>,
    palette_edit_buffer: RwLock<PaletteEditBuffer<RdfToolStage, RdfElementView>>,
}
impl DiagramSettings for RdfSettings {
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
                            RdfToolStage::Literal {
                                content,
                                datatype,
                                language,
                                background_color,
                                with_predicate_from: _,
                            } => {
                                modified |= columns[1]
                                    .labeled_text_edit_multiline("Content", content)
                                    .changed();
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("Datatype", datatype)
                                    .changed();
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("Language", language)
                                    .changed();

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
                            RdfToolStage::Node {
                                iri,
                                background_color,
                                with_predicate_from: _,
                            } => {
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("IRI", iri)
                                    .changed();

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
                            RdfToolStage::PredicateStart { iri } => {
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("IRI", iri)
                                    .changed();
                            }
                            RdfToolStage::GraphStart {
                                iri,
                                background_color,
                            } => {
                                modified |= columns[1]
                                    .labeled_text_edit_singleline("IRI", iri)
                                    .changed();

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
                            RdfToolStage::PredicateEnd | RdfToolStage::GraphEnd => unreachable!(),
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
impl DiagramSettings2<RdfDomain> for RdfSettings {
    fn palette_for_each_mut<F>(&self, f: F)
    where
        F: FnMut(
            &mut (
                uuid::Uuid,
                String,
                GroupDisplayStyle,
                Vec<(
                    uuid::Uuid,
                    RdfToolStage,
                    String,
                    RdfElementView,
                    Option<egui::KeyboardShortcut>,
                )>,
            ),
        ),
    {
        self.palette.write().unwrap().for_each_mut(f);
    }
}

pub fn default_settings() -> Box<dyn DiagramSettings> {
    let palette_items = vec![
        (
            "Elements",
            vec![
                (
                    RdfToolStage::Literal {
                        content: "Eric Miller".to_owned(),
                        datatype: "http://www.w3.org/2001/XMLSchema#string".to_owned(),
                        language: "en".to_owned(),
                        background_color: MGlobalColor::None,
                        with_predicate_from: None,
                    },
                    "Literal",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num1,
                    )),
                ),
                (
                    RdfToolStage::Node {
                        iri: "http://iri".to_owned(),
                        background_color: MGlobalColor::None,
                        with_predicate_from: None,
                    },
                    "Node",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num2,
                    )),
                ),
            ],
        ),
        (
            "Relationships",
            vec![(
                RdfToolStage::PredicateStart {
                    iri: "http://iri".to_owned(),
                },
                "Predicate",
                Some(egui::KeyboardShortcut::new(
                    egui::Modifiers::COMMAND,
                    egui::Key::Num3,
                )),
            )],
        ),
        (
            "Other",
            vec![(
                RdfToolStage::GraphStart {
                    iri: "http://graph".to_owned(),
                    background_color: MGlobalColor::None,
                },
                "Graph",
                Some(egui::KeyboardShortcut::new(
                    egui::Modifiers::COMMAND,
                    egui::Key::Num4,
                )),
            )],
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

    Box::new(RdfSettings {
        palette: RwLock::new(ToolPalette::new(palette_items)),
        palette_edit_buffer: RwLock::new(PaletteEditBuffer::None),
    })
}

fn view_for_stage(s: &RdfToolStage) -> RdfElementView {
    match s {
        RdfToolStage::Literal {
            content,
            datatype,
            language,
            background_color,
            with_predicate_from: _,
        } => {
            let literal_view = new_rdf_literal(
                content.to_arc(),
                datatype.to_arc(),
                language.to_arc(),
                egui::Pos2::ZERO,
                *background_color,
                false,
            )
            .1;
            literal_view.into()
        }
        RdfToolStage::Node {
            iri,
            background_color,
            with_predicate_from: _,
        } => {
            let node_view =
                new_rdf_node(iri.to_arc(), egui::Pos2::ZERO, *background_color, false).1;
            node_view.into()
        }
        RdfToolStage::PredicateStart { iri } => {
            let d1 = new_rdf_node(
                "dummy".to_arc(),
                egui::Pos2::ZERO,
                MGlobalColor::None,
                false,
            );
            let d2 = new_rdf_literal(
                "dummy".to_arc(),
                "".to_arc(),
                "".to_arc(),
                egui::Pos2::new(100.0, 75.0),
                MGlobalColor::None,
                false,
            );
            let predicate_view = new_rdf_predicate(
                iri.to_arc(),
                (d1.0, d1.1.into()),
                (d2.0.into(), d2.1.into()),
            )
            .1;
            predicate_view.into()
        }
        RdfToolStage::GraphStart {
            iri,
            background_color,
        } => {
            let graph_view = new_rdf_graph(
                iri.to_arc(),
                egui::Rect {
                    min: egui::Pos2::ZERO,
                    max: egui::Pos2::new(100.0, 50.0),
                },
                *background_color,
                false,
            )
            .1;
            graph_view.into()
        }
        RdfToolStage::PredicateEnd | RdfToolStage::GraphEnd => unreachable!(),
    }
}

pub fn settings_deserializer(value: toml::Value) -> Result<Box<dyn DiagramSettings>, ()> {
    let toml::Value::Table(value) = value else {
        return Err(());
    };
    Ok(Box::new(RdfSettings {
        palette: ToolPalette::deserialize(value.get("palette").unwrap().clone(), view_for_stage)?
            .into(),
        palette_edit_buffer: PaletteEditBuffer::None.into(),
    }))
}

inventory::submit! {DiagramInfo {
    type_indentifier: "rdf",
    pretty_name: "Resource Description Framework",
    default_settings: &(default_settings as DefaultSettingsF),
    settings_deserializer: &(settings_deserializer as DeserializeSettingsF),
    diagram_creation_data: DiagramCreationData {
        directory: "",
        description: "Resource Description Framework (RDF)",
        constructors: &[
            ("empty", &((|no| format!("New RDF diagram {}", no)) as DefaultNameF), &(new as DiagramConstructorF)),
            ("demo", &((|no| format!("Demo RDF diagram {}", no)) as DefaultNameF), &(demo as DiagramConstructorF)),
            ("stress test 2k", &((|no| format!("Stress test RDF diagram {}", no)) as DefaultNameF), &(stress_test::<20, 20, 20> as DiagramConstructorF)),
            ("stress test 5k", &((|no| format!("Stress test RDF diagram {}", no)) as DefaultNameF), &(stress_test::<50, 20, 20> as DiagramConstructorF)),
            ("stress test 10k", &((|no| format!("Stress test RDF diagram {}", no)) as DefaultNameF), &(stress_test::<100, 20, 20> as DiagramConstructorF)),
        ],
    },
    deserializer: &(deserializer as DeserializeControllerF),
    clipboard_visualizer: &(draw_clipboard_elements::<RdfDomain> as ShowClipboardF),
}}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum RdfToolStage {
    Literal {
        content: String,
        datatype: String,
        language: String,
        background_color: MGlobalColor,
        with_predicate_from: Option<ModelUuid>,
    },
    Node {
        iri: String,
        background_color: MGlobalColor,
        with_predicate_from: Option<ModelUuid>,
    },
    PredicateStart {
        iri: String,
    },
    PredicateEnd,
    GraphStart {
        iri: String,
        background_color: MGlobalColor,
    },
    GraphEnd,
}

enum PartialRdfElement {
    None,
    Some(RdfElementView),
    Predicate {
        source: ERef<RdfNode>,
        dest: Option<RdfTargettableElement>,
    },
    Graph {
        a: egui::Pos2,
        b: Option<egui::Pos2>,
    },
}

pub struct NaiveRdfTool {
    uuid: uuid::Uuid,
    initial_stage: RdfToolStage,
    current_stage: RdfToolStage,
    result: PartialRdfElement,
    event_lock: bool,
    is_spent: Option<bool>,
}

impl NaiveRdfTool {
    fn try_spend(&mut self) {
        self.result = PartialRdfElement::None;
        self.is_spent = self.is_spent.map(|_| true);
    }
}

const TARGETTABLE_COLOR: egui::Color32 = egui::Color32::from_rgba_premultiplied(0, 255, 0, 31);
const NON_TARGETTABLE_COLOR: egui::Color32 = egui::Color32::from_rgba_premultiplied(255, 0, 0, 31);

impl Tool<RdfDomain> for NaiveRdfTool {
    type Stage = RdfToolStage;

    fn new(uuid: uuid::Uuid, initial_stage: RdfToolStage, repeat: bool) -> Self {
        Self {
            uuid,
            current_stage: initial_stage.clone(),
            initial_stage,
            result: PartialRdfElement::None,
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
        element: Result<RdfElement, ERef<RdfDiagram>>,
    ) -> egui::Color32 {
        match element {
            Err(_) => match self.current_stage {
                RdfToolStage::Literal { .. }
                | RdfToolStage::Node { .. }
                | RdfToolStage::GraphStart { .. }
                | RdfToolStage::GraphEnd => TARGETTABLE_COLOR,
                RdfToolStage::PredicateStart { .. } | RdfToolStage::PredicateEnd => {
                    NON_TARGETTABLE_COLOR
                }
            },
            Ok(RdfElement::Graph(..)) => match self.current_stage {
                RdfToolStage::Literal { .. } | RdfToolStage::Node { .. } => TARGETTABLE_COLOR,
                RdfToolStage::PredicateStart { .. }
                | RdfToolStage::PredicateEnd
                | RdfToolStage::GraphStart { .. }
                | RdfToolStage::GraphEnd => NON_TARGETTABLE_COLOR,
            },
            Ok(RdfElement::Literal(..)) => match self.current_stage {
                RdfToolStage::PredicateEnd => TARGETTABLE_COLOR,
                RdfToolStage::Literal { .. }
                | RdfToolStage::Node { .. }
                | RdfToolStage::PredicateStart { .. }
                | RdfToolStage::GraphStart { .. }
                | RdfToolStage::GraphEnd => NON_TARGETTABLE_COLOR,
            },
            Ok(RdfElement::Node(..)) => match self.current_stage {
                RdfToolStage::PredicateStart { .. } | RdfToolStage::PredicateEnd => {
                    TARGETTABLE_COLOR
                }
                RdfToolStage::Literal { .. }
                | RdfToolStage::Node { .. }
                | RdfToolStage::GraphStart { .. }
                | RdfToolStage::GraphEnd => NON_TARGETTABLE_COLOR,
            },
            Ok(RdfElement::Predicate(..)) => unreachable!(),
        }
    }
    fn draw_status_hint(
        &self,
        q: &<RdfDomain as Domain>::QueryableT<'_>,
        canvas: &mut dyn NhCanvas,
        pos: egui::Pos2,
    ) {
        match (&self.result, &self.initial_stage) {
            (
                _,
                RdfToolStage::Literal {
                    with_predicate_from: Some(source),
                    ..
                }
                | RdfToolStage::Node {
                    with_predicate_from: Some(source),
                    ..
                },
            ) => {
                // TODO: don't show when such edge would not be valid
                if let Some(source_view) = q.get_view_for(source) {
                    canvas.draw_line(
                        [source_view.position(), pos],
                        canvas::Stroke::new_dashed(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
            }
            (PartialRdfElement::Predicate { source, .. }, _) => {
                if let Some(source_view) = q.get_view_for(&source.read().uuid()) {
                    canvas.draw_line(
                        [source_view.position(), pos],
                        canvas::Stroke::new_dashed(1.0, egui::Color32::BLACK),
                        canvas::Highlight::NONE,
                    );
                }
            }
            (PartialRdfElement::Graph { a, .. }, _) => {
                canvas.draw_rectangle(
                    egui::Rect::from_two_pos(*a, pos),
                    egui::CornerRadius::ZERO,
                    egui::Color32::TRANSPARENT,
                    canvas::Stroke::new_dashed(1.0, egui::Color32::BLACK),
                    canvas::Highlight::NONE,
                );
            }
            _ => {}
        }
    }

    fn add_click(&mut self, element: Result<RdfElement, ERef<RdfDiagram>>, pos: egui::Pos2) {
        if self.event_lock {
            return;
        }

        macro_rules! standard_container {
            () => {
                Err(_) | Ok(RdfElement::Graph(_))
            };
        }

        match (element, &self.current_stage, &mut self.result) {
            (
                standard_container!(),
                RdfToolStage::Literal {
                    content,
                    datatype,
                    language,
                    background_color,
                    with_predicate_from: _,
                },
                _,
            ) => {
                let (_literal_model, literal_view) = new_rdf_literal(
                    content.to_arc(),
                    datatype.to_arc(),
                    language.to_arc(),
                    pos,
                    *background_color,
                    true,
                );

                self.result = PartialRdfElement::Some(literal_view.into());
                self.event_lock = true;
            }
            (
                standard_container!(),
                RdfToolStage::Node {
                    iri,
                    background_color,
                    with_predicate_from: _,
                },
                _,
            ) => {
                let (_node, node_view) = new_rdf_node(iri.to_arc(), pos, *background_color, true);
                self.result = PartialRdfElement::Some(node_view.into());
                self.event_lock = true;
            }
            (standard_container!(), RdfToolStage::GraphStart { .. }, _) => {
                self.result = PartialRdfElement::Graph { a: pos, b: None };
                self.current_stage = RdfToolStage::GraphEnd;
                self.event_lock = true;
            }
            (standard_container!(), RdfToolStage::GraphEnd, PartialRdfElement::Graph { b, .. }) => {
                *b = Some(pos)
            }
            (
                Ok(RdfElement::Node(inner)),
                RdfToolStage::PredicateStart { .. },
                PartialRdfElement::None,
            ) => {
                self.result = PartialRdfElement::Predicate {
                    source: inner,
                    dest: None,
                };
                self.current_stage = RdfToolStage::PredicateEnd;
                self.event_lock = true;
            }
            (Ok(e), RdfToolStage::PredicateEnd, PartialRdfElement::Predicate { dest, .. })
                if let Some(e) = e.as_targettable_element() =>
            {
                *dest = Some(e);
                self.event_lock = true;
            }
            _ => {}
        }
    }

    fn try_flush(
        &mut self,
        q: &<RdfDomain as Domain>::QueryableT<'_>,
        preferred_container: &ViewUuid,
        preferred_bucket: BucketNoT,
        preferred_position: Option<PositionNoT>,
        commands: &mut Vec<
            InsensitiveCommand<
                <RdfDomain as Domain>::OrdinalMovementT,
                <RdfDomain as Domain>::AddCommandElementT,
                <RdfDomain as Domain>::PropChangeT,
            >,
        >,
    ) -> Result<(), ()> {
        match &self.result {
            PartialRdfElement::Some(element) => {
                let element = element.clone();
                let additional_predicate = match self.initial_stage {
                    RdfToolStage::Literal {
                        with_predicate_from: Some(source),
                        ..
                    }
                    | RdfToolStage::Node {
                        with_predicate_from: Some(source),
                        ..
                    } if let Some(RdfElementView::Node(source_view)) = q.get_view_for(&source) => {
                        let predicate_view = new_rdf_predicate(
                            "".to_arc(),
                            (source_view.read().model.clone(), source_view.clone().into()),
                            (
                                element.model().as_targettable_element().unwrap(),
                                element.clone(),
                            ),
                        )
                        .1;
                        Some((*preferred_container, predicate_view))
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
                if let Some((parent, e)) = additional_predicate {
                    commands.push(InsensitiveCommand::AddDependency {
                        target: parent,
                        bucket: 0,
                        position: None,
                        element: RdfElementView::from(e).into(),
                        into_model: true,
                    });
                }
                Ok(())
            }
            PartialRdfElement::Predicate {
                source,
                dest: Some(target),
                ..
            } if let RdfToolStage::PredicateStart { iri } = &self.initial_stage => {
                let (source_uuid, target_uuid) = (*source.read().uuid(), *target.uuid());
                if let Some(source_view_uuid) = q.get_viewuuid_for(&source_uuid)
                    && q.is_contained(&source_view_uuid, preferred_container)
                    && let Some(target_view_uuid) = q.get_viewuuid_for(&target_uuid)
                    && q.is_contained(&target_view_uuid, preferred_container)
                    && q.are_siblings(&source_view_uuid, &target_view_uuid)
                    && let Some(source_view) = q.get_view(&source_view_uuid)
                    && let Some(target_view) = q.get_view(&target_view_uuid)
                {
                    self.current_stage = self.initial_stage.clone();

                    let (_, predicate_view) = new_rdf_predicate(
                        iri.to_arc(),
                        (source.clone(), source_view),
                        (target.clone(), target_view),
                    );

                    self.try_spend();
                    commands.push(InsensitiveCommand::AddDependency {
                        target: *preferred_container,
                        bucket: preferred_bucket,
                        position: preferred_position,
                        element: RdfElementView::from(predicate_view).into(),
                        into_model: true,
                    });
                    Ok(())
                } else {
                    Err(())
                }
            }
            PartialRdfElement::Graph { a, b: Some(b) }
                if let RdfToolStage::GraphStart {
                    iri,
                    background_color,
                } = &self.initial_stage =>
            {
                self.current_stage = self.initial_stage.clone();

                let (_, graph_view) = new_rdf_graph(
                    iri.to_arc(),
                    egui::Rect::from_two_pos(*a, *b),
                    *background_color,
                    true,
                );

                self.try_spend();
                commands.push(InsensitiveCommand::HighlightAll(
                    false,
                    canvas::Highlight::SELECTED,
                ));
                commands.push(InsensitiveCommand::AddDependency {
                    target: *preferred_container,
                    bucket: preferred_bucket,
                    position: preferred_position,
                    element: RdfElementView::from(graph_view).into(),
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

fn new_rdf_graph(
    iri: Arc<str>,
    bounds_rect: egui::Rect,
    background_color: MGlobalColor,
    request_focus: bool,
) -> (ERef<RdfGraph>, ERef<PackageViewT>) {
    let model = ERef::new(RdfGraph::new(ModelUuid::now_v7(), iri, Vec::new()));
    let view = new_rdf_graph_view(model.clone(), bounds_rect, background_color, request_focus);

    (model, view)
}
fn new_rdf_graph_view(
    model: ERef<RdfGraph>,
    bounds_rect: egui::Rect,
    background_color: MGlobalColor,
    request_focus: bool,
) -> ERef<PackageViewT> {
    let m = model.read();
    PackageView::new(
        ViewUuid::now_v7().into(),
        RdfGraphAdapter {
            model: model.clone(),
            background_color,
            temporaries: RdfGraphAdapterTemporaries {
                request_focus,
                iri_buffer: m.iri.to_string(),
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
pub struct RdfGraphAdapter {
    #[nh_context_serde(entity)]
    model: ERef<RdfGraph>,
    background_color: MGlobalColor,

    #[serde(skip)]
    #[nh_context_serde(skip_and_default)]
    temporaries: RdfGraphAdapterTemporaries,
}

#[derive(Clone, Default)]
struct RdfGraphAdapterTemporaries {
    request_focus: bool,
    iri_buffer: String,
    comment_buffer: String,
}

impl PackageAdapter<RdfDomain> for RdfGraphAdapter {
    fn model_section(&self) -> RdfElement {
        self.model.clone().into()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }
    fn model_name(&self) -> Arc<str> {
        self.model.read().iri.clone()
    }

    fn get_element_pos(&self, uuid: &ModelUuid) -> Option<(BucketNoT, PositionNoT)> {
        self.model.read().get_element_pos(uuid)
    }

    fn draw_area_or_get_props(
        &self,
        _bounds_rect: egui::Rect,
        _highlight: canvas::Highlight,
        _q: &<RdfDomain as Domain>::QueryableT<'_>,
        gdc: &GlobalDrawingContext,
        _settings: &<RdfDomain as Domain>::SettingsT,
        _canvas: &mut dyn canvas::NhCanvas,
        _tool: &Option<(egui::Pos2, &<RdfDomain as Domain>::ToolT)>,
    ) -> Result<(), (egui::Color32, canvas::Stroke)> {
        Err((
            gdc.global_colors
                .get(&self.background_color)
                .unwrap_or(egui::Color32::WHITE),
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
        ))
    }

    fn show_model_properties(
        &mut self,
        q: &<RdfDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        >,
    ) {
        if ui
            .labeled_text_edit_singleline2(
                "IRI:",
                &mut self.temporaries.iri_buffer,
                self.temporaries.request_focus,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::IriChange(self.temporaries.iri_buffer.clone().into()),
            ));
        }
        self.temporaries.request_focus = false;

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.temporaries.comment_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::CommentChange(self.temporaries.comment_buffer.clone().into()),
            ));
        }
    }
    fn show_view_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        _q: &<RdfDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        _commands: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        >,
    ) -> Option<ColorChangeData> {
        ui.label("Background color:");
        crate::common::controller::mglobalcolor_edit_button(gdc, ui, &self.background_color)
            .map(|e| (0, e).into())
    }
    fn apply_change(
        &mut self,
        view_uuid: &ViewUuid,
        command: &InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        >,
    ) {
        if let InsensitiveCommand::PropertyChange(_, property) = command {
            let mut model = self.model.write();
            match property {
                RdfPropChange::IriChange(iri) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        RdfPropChange::IriChange(model.iri.clone()),
                    ));
                    model.iri = iri.clone();
                }
                RdfPropChange::CommentChange(comment) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        RdfPropChange::CommentChange(model.comment.clone()),
                    ));
                    model.comment = comment.clone();
                }
                RdfPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        RdfPropChange::ColorChange(ColorChangeData {
                            slot: 0,
                            color: self.background_color,
                        }),
                    ));
                    self.background_color = *color;
                }
                _ => {}
            }
        }
    }
    fn refresh_buffers(&mut self) {
        let model = self.model.read();
        self.temporaries.iri_buffer = model.iri.to_string();
        self.temporaries.comment_buffer = model.comment.to_string();
    }

    fn deep_copy_init(&self, new_uuid: ModelUuid, m: &mut HashMap<ModelUuid, RdfElement>) -> Self
    where
        Self: Sized,
    {
        let old_model = self.model.read();

        let model = if let Some(RdfElement::Graph(m)) = m.get(&old_model.uuid) {
            m.clone()
        } else {
            old_model.deep_copy_clone_inner(new_uuid, m)
        };
        Self {
            model,
            background_color: self.background_color,
            temporaries: self.temporaries.clone(),
        }
    }

    fn deep_copy_finish(&mut self, _m: &HashMap<ModelUuid, RdfElement>) {}
}

fn new_rdf_node(
    iri: Arc<str>,
    position: egui::Pos2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> (ERef<RdfNode>, ERef<RdfNodeView>) {
    let model = ERef::new(RdfNode::new(ModelUuid::now_v7(), iri));
    let view = new_rdf_node_view(model.clone(), position, background_color, request_focus);
    (model, view)
}
fn new_rdf_node_view(
    model: ERef<RdfNode>,
    position: egui::Pos2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> ERef<RdfNodeView> {
    let m = model.read();

    ERef::new(RdfNodeView {
        uuid: ViewUuid::now_v7().into(),
        model: model.clone(),

        temporaries: RdfNodeViewTemporaries {
            request_focus,
            iri_buffer: (*m.iri).to_owned(),
            comment_buffer: (*m.comment).to_owned(),
            dragged_shape: None,
            highlight: canvas::Highlight::from_selected(request_focus),
            bounds_radius: egui::Vec2::ZERO,
        },
        position,
        background_color,
    })
}

#[derive(nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
#[nh_context_serde(is_entity)]
pub struct RdfNodeView {
    uuid: Arc<ViewUuid>,
    #[nh_context_serde(entity)]
    pub model: ERef<RdfNode>,

    #[nh_context_serde(skip_and_default)]
    temporaries: RdfNodeViewTemporaries,
    pub position: egui::Pos2,
    background_color: MGlobalColor,
}

#[derive(Clone, Default)]
struct RdfNodeViewTemporaries {
    request_focus: bool,
    iri_buffer: String,
    comment_buffer: String,

    dragged_shape: Option<NhShape>,
    highlight: canvas::Highlight,
    bounds_radius: egui::Vec2,
}

impl RdfNodeView {
    const BUTTON_RADIUS: f32 = 8.0;
    fn predicate_button_rect(&self, ui_scale: f32) -> egui::Rect {
        let b_center = self.position
            + egui::Vec2::new(
                self.temporaries.bounds_radius.x + Self::BUTTON_RADIUS / ui_scale,
                -self.temporaries.bounds_radius.y + Self::BUTTON_RADIUS / ui_scale,
            );
        egui::Rect::from_center_size(
            b_center,
            egui::Vec2::splat(2.0 * Self::BUTTON_RADIUS / ui_scale),
        )
    }
    fn literal_button_rect(&self, ui_scale: f32) -> egui::Rect {
        let b_center = self.position
            + egui::Vec2::new(
                self.temporaries.bounds_radius.x + Self::BUTTON_RADIUS / ui_scale,
                -self.temporaries.bounds_radius.y + 3.0 * Self::BUTTON_RADIUS / ui_scale,
            );
        egui::Rect::from_center_size(
            b_center,
            egui::Vec2::splat(2.0 * Self::BUTTON_RADIUS / ui_scale),
        )
    }
    fn node_button_rect(&self, ui_scale: f32) -> egui::Rect {
        let b_center = self.position
            + egui::Vec2::new(
                self.temporaries.bounds_radius.x + 3.0 * Self::BUTTON_RADIUS / ui_scale,
                -self.temporaries.bounds_radius.y + 3.0 * Self::BUTTON_RADIUS / ui_scale,
            );
        egui::Rect::from_center_size(
            b_center,
            egui::Vec2::splat(2.0 * Self::BUTTON_RADIUS / ui_scale),
        )
    }
}

impl Entity for RdfNodeView {
    fn tagged_uuid(&self) -> EntityUuid {
        (*self.uuid).into()
    }
}

impl View for RdfNodeView {
    fn uuid(&self) -> Arc<ViewUuid> {
        self.uuid.clone()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }
}

impl ElementController<RdfElement> for RdfNodeView {
    fn model(&self) -> RdfElement {
        self.model.clone().into()
    }

    fn min_shape(&self) -> NhShape {
        NhShape::Ellipse {
            position: self.position,
            bounds_radius: self.temporaries.bounds_radius,
        }
    }

    fn position(&self) -> egui::Pos2 {
        self.position
    }
}

impl ElementControllerGen2<RdfDomain> for RdfNodeView {
    fn show_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &<RdfDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        >,
    ) -> PropertiesStatus<RdfDomain> {
        if !self.temporaries.highlight.selected {
            return PropertiesStatus::NotShown;
        }

        ui.label("Model properties");

        if ui
            .labeled_text_edit_singleline2(
                "IRI:",
                &mut self.temporaries.iri_buffer,
                self.temporaries.request_focus,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::IriChange(self.temporaries.iri_buffer.clone().into()),
            ));
        }
        self.temporaries.request_focus = false;

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.temporaries.comment_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::CommentChange(self.temporaries.comment_buffer.clone().into()),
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
                RdfPropChange::ColorChange((0, new_color).into()),
            ));
        }

        PropertiesStatus::Shown
    }
    fn draw_in(
        &mut self,
        _q: &<RdfDomain as Domain>::QueryableT<'_>,
        gdc: &GlobalDrawingContext,
        _settings: &RdfSettings,
        canvas: &mut dyn NhCanvas,
        tool: &Option<(egui::Pos2, &NaiveRdfTool)>,
    ) -> TargettingStatus {
        // Draw shape and text
        let text_bounds = canvas.measure_text(
            self.position,
            egui::Align2::CENTER_CENTER,
            &self.model.read().iri,
            canvas::CLASS_MIDDLE_FONT_SIZE,
        );
        self.temporaries.bounds_radius = text_bounds.expand(2.0).size() / 1.5;

        canvas.draw_ellipse(
            self.position,
            self.temporaries.bounds_radius,
            gdc.global_colors
                .get(&self.background_color)
                .unwrap_or(egui::Color32::WHITE),
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            self.temporaries.highlight,
        );

        canvas.draw_text(
            self.position,
            egui::Align2::CENTER_CENTER,
            &self.model.read().iri,
            canvas::CLASS_MIDDLE_FONT_SIZE,
            egui::Color32::BLACK,
        );

        // Draw buttons
        if let Some(ui_scale) = canvas
            .ui_scale()
            .filter(|_| self.temporaries.highlight.selected)
        {
            let b_rect = self.predicate_button_rect(ui_scale);
            canvas.draw_rectangle(
                b_rect,
                egui::CornerRadius::ZERO,
                egui::Color32::WHITE,
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            canvas.draw_text(
                b_rect.center(),
                egui::Align2::CENTER_CENTER,
                "↘",
                14.0 / ui_scale,
                egui::Color32::BLACK,
            );
            let b_rect = self.literal_button_rect(ui_scale);
            canvas.draw_rectangle(
                b_rect,
                egui::CornerRadius::ZERO,
                egui::Color32::WHITE,
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            canvas.draw_text(
                b_rect.center(),
                egui::Align2::CENTER_CENTER,
                "L",
                14.0 / ui_scale,
                egui::Color32::BLACK,
            );
            let b_rect = self.node_button_rect(ui_scale);
            canvas.draw_rectangle(
                b_rect,
                egui::CornerRadius::ZERO,
                egui::Color32::WHITE,
                canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                canvas::Highlight::NONE,
            );
            canvas.draw_text(
                b_rect.center(),
                egui::Align2::CENTER_CENTER,
                "N",
                14.0 / ui_scale,
                egui::Color32::BLACK,
            );
        }

        // Draw targetting ellipse
        if canvas.ui_scale().is_some()
            && let Some(t) = tool
                .as_ref()
                .filter(|e| self.min_shape().contains(e.0))
                .map(|e| e.1)
        {
            canvas.draw_ellipse(
                self.position,
                self.temporaries.bounds_radius,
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
        _settings: &<RdfDomain as Domain>::SettingsT,
        q: &<RdfDomain as Domain>::QueryableT<'_>,
        tool: &mut Option<NaiveRdfTool>,
        commands: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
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
                    && self.predicate_button_rect(ehc.ui_scale).contains(pos) =>
            {
                *tool = Some(NaiveRdfTool {
                    uuid: uuid::Uuid::nil(),
                    initial_stage: RdfToolStage::PredicateStart {
                        iri: "http://www.w3.org/2000/10/swap/pim/contact#fullName".to_owned(),
                    },
                    current_stage: RdfToolStage::PredicateEnd,
                    result: PartialRdfElement::Predicate {
                        source: self.model.clone(),
                        dest: None,
                    },
                    event_lock: true,
                    is_spent: Some(false),
                });

                EventHandlingStatus::HandledByContainer
            }
            InputEvent::Click(pos)
                if self.temporaries.highlight.selected
                    && self.literal_button_rect(ehc.ui_scale).contains(pos) =>
            {
                let stage = RdfToolStage::Literal {
                    content: "".to_owned(),
                    datatype: "".to_owned(),
                    language: "en".to_owned(),
                    background_color: MGlobalColor::None,
                    with_predicate_from: Some(*self.model.read().uuid),
                };
                *tool = Some(NaiveRdfTool {
                    uuid: uuid::Uuid::nil(),
                    initial_stage: stage.clone(),
                    current_stage: stage,
                    result: PartialRdfElement::None,
                    event_lock: true,
                    is_spent: Some(false),
                });

                EventHandlingStatus::HandledByContainer
            }
            InputEvent::Click(pos)
                if self.temporaries.highlight.selected
                    && self.node_button_rect(ehc.ui_scale).contains(pos) =>
            {
                let stage = RdfToolStage::Node {
                    iri: "".to_owned(),
                    background_color: MGlobalColor::None,
                    with_predicate_from: Some(*self.model.read().uuid),
                };
                *tool = Some(NaiveRdfTool {
                    uuid: uuid::Uuid::nil(),
                    initial_stage: stage.clone(),
                    current_stage: stage,
                    result: PartialRdfElement::None,
                    event_lock: true,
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
        _diagram_model: &ERef<RdfDiagram>,
        command: &InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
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
                        RdfPropChange::IriChange(iri) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                RdfPropChange::IriChange(model.iri.clone()),
                            ));
                            model.iri = iri.clone();
                        }
                        RdfPropChange::CommentChange(comment) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                RdfPropChange::CommentChange(model.comment.clone()),
                            ));
                            model.comment = comment.clone();
                        }
                        RdfPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                RdfPropChange::ColorChange(ColorChangeData {
                                    slot: 0,
                                    color: self.background_color,
                                }),
                            ));
                            self.background_color = *color;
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
        self.temporaries.iri_buffer = model.iri.to_string();
        self.temporaries.comment_buffer = model.comment.to_string();
    }

    fn head_count(
        &mut self,
        _flattened_views: &mut HashMap<ViewUuid, (RdfElementView, ViewUuid)>,
        flattened_views_status: &mut HashMap<ViewUuid, SelectionStatus>,
        flattened_represented_models: &mut HashMap<ModelUuid, ViewUuid>,
    ) {
        flattened_views_status.insert(*self.uuid(), self.temporaries.highlight.selected.into());
        flattened_represented_models.insert(*self.model_uuid(), *self.uuid);
    }

    fn deep_copy_clone(
        &self,
        uuid_present: &dyn Fn(&ViewUuid) -> bool,
        tlc: &mut HashMap<ViewUuid, RdfElementView>,
        c: &mut HashMap<ViewUuid, RdfElementView>,
        m: &mut HashMap<ModelUuid, RdfElement>,
    ) {
        let old_model = self.model.read();

        let (view_uuid, model_uuid) = if uuid_present(&self.uuid) {
            (ViewUuid::now_v7(), ModelUuid::now_v7())
        } else {
            (*self.uuid, *old_model.uuid)
        };

        let modelish = if let Some(RdfElement::Node(m)) = m.get(&old_model.uuid) {
            m.clone()
        } else {
            old_model.deep_copy_clone_inner(model_uuid, m)
        };

        let cloneish = ERef::new(Self {
            uuid: view_uuid.into(),
            model: modelish,
            temporaries: self.temporaries.clone(),
            position: self.position,
            background_color: self.background_color,
        });
        tlc.insert(view_uuid, cloneish.clone().into());
        c.insert(*self.uuid, cloneish.clone().into());
    }
}

fn new_rdf_literal(
    content: Arc<str>,
    datatype: Arc<str>,
    langtag: Arc<str>,
    position: egui::Pos2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> (ERef<RdfLiteral>, ERef<RdfLiteralView>) {
    let model = ERef::new(RdfLiteral::new(
        ModelUuid::now_v7(),
        content,
        datatype,
        langtag,
    ));
    let view = new_rdf_literal_view(model.clone(), position, background_color, request_focus);
    (model, view)
}
fn new_rdf_literal_view(
    model: ERef<RdfLiteral>,
    position: egui::Pos2,
    background_color: MGlobalColor,
    request_focus: bool,
) -> ERef<RdfLiteralView> {
    let m = model.read();

    ERef::new(RdfLiteralView {
        uuid: ViewUuid::now_v7().into(),
        model: model.clone(),

        temporaries: RdfLiteralViewTemporaries {
            request_focus,
            content_buffer: (*m.content).to_owned(),
            datatype_buffer: (*m.datatype).to_owned(),
            langtag_buffer: (*m.langtag).to_owned(),
            comment_buffer: (*m.comment).to_owned(),

            dragged_shape: None,
            highlight: canvas::Highlight::from_selected(request_focus),
        },
        position,
        bounds_rect: egui::Rect::from_pos(position),
        background_color,
    })
}

#[derive(nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
#[nh_context_serde(is_entity)]
pub struct RdfLiteralView {
    uuid: Arc<ViewUuid>,
    #[nh_context_serde(entity)]
    pub model: ERef<RdfLiteral>,

    #[nh_context_serde(skip_and_default)]
    temporaries: RdfLiteralViewTemporaries,
    pub position: egui::Pos2,
    pub bounds_rect: egui::Rect,
    background_color: MGlobalColor,
}

#[derive(Clone, Default)]
struct RdfLiteralViewTemporaries {
    request_focus: bool,
    content_buffer: String,
    datatype_buffer: String,
    langtag_buffer: String,
    comment_buffer: String,

    dragged_shape: Option<NhShape>,
    highlight: canvas::Highlight,
}

impl Entity for RdfLiteralView {
    fn tagged_uuid(&self) -> EntityUuid {
        (*self.uuid).into()
    }
}

impl View for RdfLiteralView {
    fn uuid(&self) -> Arc<ViewUuid> {
        self.uuid.clone()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }
}

impl ElementController<RdfElement> for RdfLiteralView {
    fn model(&self) -> RdfElement {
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

impl ElementControllerGen2<RdfDomain> for RdfLiteralView {
    fn show_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &<RdfDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        >,
    ) -> PropertiesStatus<RdfDomain> {
        if !self.temporaries.highlight.selected {
            return PropertiesStatus::NotShown;
        }

        ui.label("Model properties");

        if ui
            .labeled_text_edit_multiline2(
                "Content:",
                &mut self.temporaries.content_buffer,
                self.temporaries.request_focus,
            )
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::ContentChange(self.temporaries.content_buffer.clone().into()),
            ));
        }
        self.temporaries.request_focus = false;
        if ui
            .labeled_text_edit_singleline("Datatype:", &mut self.temporaries.datatype_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::DataTypeChange(self.temporaries.datatype_buffer.clone().into()),
            ));
        };

        if ui
            .labeled_text_edit_singleline("Language:", &mut self.temporaries.langtag_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::LangTagChange(self.temporaries.langtag_buffer.clone().into()),
            ));
        }

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.temporaries.comment_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::CommentChange(self.temporaries.comment_buffer.clone().into()),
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
                RdfPropChange::ColorChange((0, new_color).into()),
            ));
        }

        PropertiesStatus::Shown
    }

    fn draw_in(
        &mut self,
        _q: &<RdfDomain as Domain>::QueryableT<'_>,
        gdc: &GlobalDrawingContext,
        _settings: &RdfSettings,
        canvas: &mut dyn NhCanvas,
        tool: &Option<(egui::Pos2, &NaiveRdfTool)>,
    ) -> TargettingStatus {
        // Draw shape and text
        self.bounds_rect = canvas
            .measure_text(
                self.position,
                egui::Align2::CENTER_CENTER,
                &self.temporaries.content_buffer,
                canvas::CLASS_MIDDLE_FONT_SIZE,
            )
            .expand(5.0);
        canvas.draw_rectangle(
            self.bounds_rect,
            egui::CornerRadius::ZERO,
            gdc.global_colors
                .get(&self.background_color)
                .unwrap_or(egui::Color32::WHITE),
            canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
            self.temporaries.highlight,
        );
        canvas.draw_text(
            self.position,
            egui::Align2::CENTER_CENTER,
            &self.temporaries.content_buffer,
            canvas::CLASS_MIDDLE_FONT_SIZE,
            egui::Color32::BLACK,
        );

        // Draw targetting rectangle
        if canvas.ui_scale().is_some()
            && let Some(t) = tool
                .as_ref()
                .filter(|e| self.min_shape().contains(e.0))
                .map(|e| e.1)
        {
            canvas.draw_rectangle(
                self.bounds_rect,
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
        _settings: &<RdfDomain as Domain>::SettingsT,
        q: &<RdfDomain as Domain>::QueryableT<'_>,
        tool: &mut Option<NaiveRdfTool>,
        commands: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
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
        _diagram_model: &ERef<RdfDiagram>,
        command: &InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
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
                        RdfPropChange::ContentChange(content) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                RdfPropChange::ContentChange(model.content.clone()),
                            ));
                            model.content = content.clone();
                        }
                        RdfPropChange::DataTypeChange(datatype) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                RdfPropChange::DataTypeChange(model.datatype.clone()),
                            ));
                            model.datatype = datatype.clone();
                        }
                        RdfPropChange::LangTagChange(langtag) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                RdfPropChange::LangTagChange(model.langtag.clone()),
                            ));
                            model.langtag = langtag.clone();
                        }
                        RdfPropChange::CommentChange(comment) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                RdfPropChange::CommentChange(model.comment.clone()),
                            ));
                            model.comment = comment.clone();
                        }
                        RdfPropChange::ColorChange(ColorChangeData { slot: 0, color }) => {
                            undo_accumulator.push(InsensitiveCommand::PropertyChange(
                                std::iter::once(*self.uuid).collect(),
                                RdfPropChange::ColorChange(ColorChangeData {
                                    slot: 0,
                                    color: self.background_color,
                                }),
                            ));
                            self.background_color = *color;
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
        self.temporaries.content_buffer = model.content.to_string();
        self.temporaries.datatype_buffer = model.datatype.to_string();
        self.temporaries.langtag_buffer = model.langtag.to_string();
        self.temporaries.comment_buffer = model.comment.to_string();
    }

    fn head_count(
        &mut self,
        _flattened_views: &mut HashMap<ViewUuid, (RdfElementView, ViewUuid)>,
        flattened_views_status: &mut HashMap<ViewUuid, SelectionStatus>,
        flattened_represented_models: &mut HashMap<ModelUuid, ViewUuid>,
    ) {
        flattened_views_status.insert(*self.uuid(), self.temporaries.highlight.selected.into());
        flattened_represented_models.insert(*self.model_uuid(), *self.uuid);
    }

    fn deep_copy_clone(
        &self,
        uuid_present: &dyn Fn(&ViewUuid) -> bool,
        tlc: &mut HashMap<ViewUuid, RdfElementView>,
        c: &mut HashMap<ViewUuid, RdfElementView>,
        m: &mut HashMap<ModelUuid, RdfElement>,
    ) {
        let old_model = self.model.read();

        let (view_uuid, model_uuid) = if uuid_present(&self.uuid) {
            (ViewUuid::now_v7(), ModelUuid::now_v7())
        } else {
            (*self.uuid, *old_model.uuid)
        };

        let modelish = if let Some(RdfElement::Literal(m)) = m.get(&old_model.uuid) {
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
        });
        tlc.insert(view_uuid, cloneish.clone().into());
        c.insert(*self.uuid, cloneish.clone().into());
    }
}

fn new_rdf_predicate(
    iri: Arc<str>,
    source: (ERef<RdfNode>, RdfElementView),
    target: (RdfTargettableElement, RdfElementView),
) -> (ERef<RdfPredicate>, ERef<LinkViewT>) {
    let model = ERef::new(RdfPredicate::new(
        ModelUuid::now_v7(),
        iri,
        source.0,
        target.0,
    ));
    let view = new_rdf_predicate_view(model.clone(), source.1, target.1);

    (model, view)
}
fn new_rdf_predicate_view(
    model: ERef<RdfPredicate>,
    source: RdfElementView,
    target: RdfElementView,
) -> ERef<LinkViewT> {
    let (sp, mp, tp) = multiconnection_view::init_points(
        std::iter::once((*source.uuid(), source.min_shape())),
        std::iter::once((*target.uuid(), target.min_shape())),
        None,
    );

    MulticonnectionView::new(
        ViewUuid::now_v7().into(),
        RdfPredicateAdapter {
            model: model.clone(),
            temporaries: Default::default(),
        },
        vec![Ending::new_p(source, sp[0].clone())],
        vec![Ending::new_p(target, tp[0].clone())],
        mp,
    )
}

#[derive(
    Clone, serde::Serialize, nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize,
)]
pub struct RdfPredicateAdapter {
    #[nh_context_serde(entity)]
    model: ERef<RdfPredicate>,
    #[serde(skip_serializing)]
    #[nh_context_serde(skip_and_default)]
    temporaries: RdfPredicateTemporaries,
}

#[derive(Clone, Default)]
struct RdfPredicateTemporaries {
    arrow_data: HashMap<(bool, ModelUuid), ArrowData>,
    source_uuids: Vec<ModelUuid>,
    target_uuids: Vec<ModelUuid>,
    iri_buffer: String,
    comment_buffer: String,
}

impl MulticonnectionAdapter<RdfDomain> for RdfPredicateAdapter {
    fn model(&self) -> RdfElement {
        self.model.clone().into()
    }

    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.model.read().uuid.clone()
    }

    fn draw_center_or_get_label(
        &self,
        _sources: &Vec<Ending<RdfElementView>>,
        _targets: &Vec<Ending<RdfElementView>>,
        _center: egui::Pos2,
        _highlight: canvas::Highlight,
        _q: &<RdfDomain as Domain>::QueryableT<'_>,
        _context: &GlobalDrawingContext,
        _settings: &<RdfDomain as Domain>::SettingsT,
        _canvas: &mut dyn canvas::NhCanvas,
        _tool: &Option<(egui::Pos2, &<RdfDomain as Domain>::ToolT)>,
    ) -> Result<(), Arc<str>> {
        Err(self.model.read().iri.clone())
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
        let mut w = self.model.write();
        if let RdfTargettableElement::Node(t) = &w.target {
            let tmp = w.source.clone();
            w.source = t.clone();
            w.target = tmp.into();
            Ok(())
        } else {
            Err(())
        }
    }

    fn show_properties(
        &mut self,
        _gdc: &GlobalDrawingContext,
        q: &<RdfDomain as Domain>::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        >,
    ) -> PropertiesStatus<RdfDomain> {
        if ui
            .labeled_text_edit_singleline("IRI:", &mut self.temporaries.iri_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::IriChange(self.temporaries.iri_buffer.clone().into()),
            ));
        }

        if ui
            .labeled_text_edit_multiline("Comment:", &mut self.temporaries.comment_buffer)
            .changed()
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::CommentChange(self.temporaries.comment_buffer.clone().into()),
            ));
        }

        if ui.button("Switch source and destination").clicked()
            && let RdfTargettableElement::Node(_) = &self.model.read().target
        {
            commands.push(InsensitiveCommand::PropertyChange(
                q.selected_views(),
                RdfPropChange::FlipMulticonnection(FlipMulticonnection {}),
            ));
        }

        PropertiesStatus::Shown
    }
    fn apply_change(
        &mut self,
        view_uuid: &ViewUuid,
        command: &InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<RdfOrdinalMovement, RdfElementOrVertex, RdfPropChange>,
        >,
    ) {
        if let InsensitiveCommand::PropertyChange(_, property) = command {
            let mut model = self.model.write();
            match property {
                RdfPropChange::IriChange(iri) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        RdfPropChange::IriChange(model.iri.clone()),
                    ));
                    model.iri = iri.clone();
                }
                RdfPropChange::CommentChange(comment) => {
                    undo_accumulator.push(InsensitiveCommand::PropertyChange(
                        std::iter::once(*view_uuid).collect(),
                        RdfPropChange::CommentChange(model.comment.clone()),
                    ));
                    model.comment = comment.clone();
                }
                _ => {}
            }
        }
    }
    fn refresh_buffers(
        &mut self,
        _sources: &Vec<Ending<RdfElementView>>,
        _targets: &Vec<Ending<RdfElementView>>,
    ) {
        let model = self.model.read();

        self.temporaries.arrow_data.clear();
        self.temporaries.arrow_data.insert(
            (false, *model.source.read().uuid),
            ArrowData::new_labelless(canvas::LineType::Solid, canvas::ArrowheadType::None),
        );
        self.temporaries.arrow_data.insert(
            (true, *model.target.uuid()),
            ArrowData::new_labelless(canvas::LineType::Solid, canvas::ArrowheadType::OpenTriangle),
        );

        self.temporaries.source_uuids.clear();
        self.temporaries
            .source_uuids
            .push(*model.source.read().uuid);
        self.temporaries.target_uuids.clear();
        self.temporaries.target_uuids.push(*model.target.uuid());

        self.temporaries.iri_buffer = model.iri.to_string();
        self.temporaries.comment_buffer = model.comment.to_string();
    }

    fn deep_copy_init(&self, new_uuid: ModelUuid, m: &mut HashMap<ModelUuid, RdfElement>) -> Self
    where
        Self: Sized,
    {
        let old_model = self.model.read();

        let model = if let Some(RdfElement::Predicate(m)) = m.get(&old_model.uuid) {
            m.clone()
        } else {
            old_model.deep_copy_clone_inner(new_uuid, m)
        };

        Self {
            model,
            temporaries: self.temporaries.clone(),
        }
    }

    fn deep_copy_finish(&mut self, m: &HashMap<ModelUuid, RdfElement>) {
        self.model.write().deep_copy_relink(m);
    }
}
