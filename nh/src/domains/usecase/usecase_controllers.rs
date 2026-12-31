use super::super::umlclass::{
    umlclass_controllers::{
        LinkType, UmlClassDiagramAdapter, UmlClassDomain, UmlClassElementView, UmlClassProfile,
        UmlClassToolStage, new_umlclass_association, new_umlclass_class,
        new_umlclass_generalization, new_umlclass_package,
    },
    umlclass_models::UmlClassDiagram,
};
use crate::{
    DefaultNameF, DefaultSettingsF, DeserializeControllerF, DeserializeSettingsF,
    DiagramConstructorF, DiagramCreationData, DiagramInfo, ShowClipboardF,
    common::{
        controller::{
            ControllerAdapter, DiagramController, DiagramControllerGen2, ElementControllerGen2,
            GlobalDrawingContext, InsensitiveCommand, MGlobalColor, MultiDiagramController, View,
            draw_clipboard_elements,
        },
        diagram_settings::DiagramSettings,
        eref::ERef,
        model::{BucketNoT, PositionNoT},
        project_serde::{NhDeserializeError, NhDeserializeInstantiator, NhDeserializer},
        string_ext::StringExt,
        uuid::{ControllerUuid, ModelUuid, ViewUuid},
    },
    domains::{
        umlclass::{
            umlclass_controllers::{
                PartialUmlClassElement, UmlClassElementOrVertex, UmlClassRenderStyle,
                UseCaseRenderStyle, new_uml_usecase,
            },
            umlclass_models::{UmlClass, UmlClassElement, UmlClassInstance, UmlClassPackageKind},
        },
        usecase::usecase_models,
    },
};
use eframe::egui;
use std::collections::HashSet;

#[derive(Clone, Default)]
pub struct UseCaseProfile;
impl UmlClassProfile for UseCaseProfile {
    fn diagram_type() -> &'static str {
        "umlclass-usecase"
    }
    fn allows_class_rendering_as_stick_figure() -> bool {
        true
    }
}

#[derive(serde::Serialize, nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
pub struct OntoUmlControllerAdapter {
    #[nh_context_serde(entity)]
    model: ERef<UmlClassDiagram>,
}

impl ControllerAdapter<UmlClassDomain<UseCaseProfile>> for OntoUmlControllerAdapter {
    type DiagramViewT = DiagramControllerGen2<
        UmlClassDomain<UseCaseProfile>,
        UmlClassDiagramAdapter<UseCaseProfile>,
    >;

    fn model(&self) -> ERef<UmlClassDiagram> {
        self.model.clone()
    }
    fn clone_with_model(&self, new_model: ERef<UmlClassDiagram>) -> Self {
        Self { model: new_model }
    }
    fn controller_type(&self) -> &'static str {
        "umlclass-usecase"
    }

    fn model_transitive_closure(&self, when_deleting: HashSet<ModelUuid>) -> HashSet<ModelUuid> {
        super::super::umlclass::umlclass_models::transitive_closure(
            &self.model.read(),
            when_deleting,
        )
    }

    fn delete_elements(
        &mut self,
        uuids: &HashSet<ModelUuid>,
        undo: &mut Vec<(ModelUuid, UmlClassElement, BucketNoT, PositionNoT)>,
    ) {
        self.model.write().delete_elements(uuids, undo)
    }

    fn show_add_shared_diagram_menu(
        &self,
        _gdc: &GlobalDrawingContext,
        ui: &mut egui::Ui,
    ) -> Option<ERef<Self::DiagramViewT>> {
        if ui.button("Use Case Diagram").clicked() {
            return Some(Self::DiagramViewT::new(
                ViewUuid::now_v7().into(),
                "New Shared Use Case Diagram".to_owned().into(),
                UmlClassDiagramAdapter::new(self.model.clone()),
                vec![],
            ));
        }
        None
    }
}

fn new_controlller(
    model: ERef<UmlClassDiagram>,
    name: String,
    elements: Vec<UmlClassElementView<UseCaseProfile>>,
) -> (ViewUuid, ERef<dyn DiagramController>) {
    let uuid = ViewUuid::now_v7();
    (
        uuid,
        ERef::new(MultiDiagramController::new(
            ControllerUuid::now_v7(),
            OntoUmlControllerAdapter {
                model: model.clone(),
            },
            vec![DiagramControllerGen2::new(
                uuid.into(),
                name.into(),
                UmlClassDiagramAdapter::<UseCaseProfile>::new(model),
                elements,
            )],
        )),
    )
}

pub fn new(name: &str) -> (ViewUuid, ERef<dyn DiagramController>) {
    let diagram = ERef::new(UmlClassDiagram::new(
        ModelUuid::now_v7(),
        name.to_arc(),
        vec![],
    ));
    new_controlller(diagram, name.to_owned(), vec![])
}

pub fn demo(name: &str) -> (ViewUuid, ERef<dyn DiagramController>) {
    let (customer_model, customer_view) = new_umlclass_class(
        "Customer".to_arc(),
        usecase_models::ACTOR.to_arc(),
        false,
        Vec::new(),
        Vec::new(),
        egui::Pos2::new(300.0, 200.0),
        UmlClassRenderStyle::StickFigure,
        MGlobalColor::None,
        false,
    );
    let (bank_model, bank_view) = new_umlclass_class(
        "Bank Customer".to_arc(),
        usecase_models::ACTOR.to_arc(),
        false,
        Vec::new(),
        Vec::new(),
        egui::Pos2::new(300.0, 400.0),
        UmlClassRenderStyle::Class,
        MGlobalColor::None,
        false,
    );
    let (usecase_model, usecase_view) = new_uml_usecase(
        "Registration".to_arc(),
        usecase_models::NONE.to_arc(),
        false,
        egui::Pos2::new(550.0, 200.0),
        UseCaseRenderStyle::Ellipse,
        MGlobalColor::None,
        false,
    );

    let (gen_model, gen_view) = new_umlclass_generalization(
        "".to_arc(),
        None,
        (bank_model.clone(), bank_view.clone().into()),
        (customer_model.clone(), customer_view.clone().into()),
    );
    let (assoc_model, assoc_view) = new_umlclass_association(
        "".to_arc(),
        "".to_arc(),
        "0..*".to_arc(),
        "1..1".to_arc(),
        None,
        (customer_model.clone().into(), customer_view.clone().into()),
        (usecase_model.into(), usecase_view.clone().into()),
    );

    let (boundary, boundary_view) = new_umlclass_package(
        "E-Shop".to_arc(),
        "business".to_arc(),
        UmlClassPackageKind::Rectangle,
        egui::Rect::from_x_y_ranges(400.0..=750.0, 100.0..=500.0),
        false,
    );

    let diagram = ERef::new(UmlClassDiagram::new(
        ModelUuid::now_v7(),
        name.to_arc(),
        vec![
            customer_model.into(),
            bank_model.into(),
            gen_model.into(),
            assoc_model.into(),
            boundary.into(),
        ],
    ));

    {
        let mut w = boundary_view.write();
        let boundary_uuid = *w.uuid();
        let (mut u, mut a) = Default::default();
        {
            let e = usecase_view.into();
            w.apply_command(
                &diagram,
                &InsensitiveCommand::AddDependency {
                    target: boundary_uuid,
                    bucket: 0,
                    position: None,
                    element: UmlClassElementOrVertex::Element(e),
                    into_model: true,
                },
                &mut u,
                &mut a,
            );
        }
    }

    new_controlller(
        diagram,
        name.to_owned(),
        vec![
            customer_view.into(),
            bank_view.into(),
            gen_view.into(),
            assoc_view.into(),
            boundary_view.into(),
        ],
    )
}

pub fn deserializer(
    uuid: ControllerUuid,
    d: &mut NhDeserializer,
) -> Result<ERef<dyn DiagramController>, NhDeserializeError> {
    Ok(d.get_entity::<MultiDiagramController<
        UmlClassDomain<UseCaseProfile>,
        OntoUmlControllerAdapter,
        DiagramControllerGen2<
            UmlClassDomain<UseCaseProfile>,
            UmlClassDiagramAdapter<UseCaseProfile>,
        >,
    >>(&uuid)?)
}

mod buttons {
    use super::*;
    use std::sync::LazyLock;

    fn instance_association(
        m: ERef<UmlClassInstance>,
    ) -> (
        UmlClassToolStage,
        UmlClassToolStage,
        PartialUmlClassElement<UseCaseProfile>,
        bool,
    ) {
        (
            UmlClassToolStage::LinkStart {
                link_type: LinkType::Association {
                    stereotype: "".to_owned(),
                    source_multiplicity: "0..*".to_owned(),
                    target_multiplicity: "1..1".to_owned(),
                },
            },
            UmlClassToolStage::LinkEnd,
            PartialUmlClassElement::Link {
                source: m.into(),
                dest: None,
            },
            true,
        )
    }
    type InstanceButtonF = dyn Fn(
            ERef<UmlClassInstance>,
        ) -> (
            UmlClassToolStage,
            UmlClassToolStage,
            PartialUmlClassElement<UseCaseProfile>,
            bool,
        ) + Send
        + Sync;
    pub static INSTANCE_BUTTONS: LazyLock<
        Vec<(usize, usize, &'static str, &'static InstanceButtonF)>,
    > = LazyLock::new(|| vec![(0, 0, "\\", &instance_association as &InstanceButtonF)]);
    fn class_association(
        m: ERef<UmlClass>,
    ) -> (
        UmlClassToolStage,
        UmlClassToolStage,
        PartialUmlClassElement<UseCaseProfile>,
        bool,
    ) {
        (
            UmlClassToolStage::LinkStart {
                link_type: LinkType::Association {
                    stereotype: "".to_owned(),
                    source_multiplicity: "0..*".to_owned(),
                    target_multiplicity: "1..1".to_owned(),
                },
            },
            UmlClassToolStage::LinkEnd,
            PartialUmlClassElement::Link {
                source: m.into(),
                dest: None,
            },
            true,
        )
    }
    fn class_generalization(
        m: ERef<UmlClass>,
    ) -> (
        UmlClassToolStage,
        UmlClassToolStage,
        PartialUmlClassElement<UseCaseProfile>,
        bool,
    ) {
        (
            UmlClassToolStage::LinkStart {
                link_type: LinkType::Generalization {
                    set_name: "".to_owned(),
                },
            },
            UmlClassToolStage::LinkEnd,
            PartialUmlClassElement::Link {
                source: m.into(),
                dest: None,
            },
            true,
        )
    }
    type ClassButtonF = dyn Fn(
            ERef<UmlClass>,
        ) -> (
            UmlClassToolStage,
            UmlClassToolStage,
            PartialUmlClassElement<UseCaseProfile>,
            bool,
        ) + Send
        + Sync;
    pub static CLASS_BUTTONS: LazyLock<Vec<(usize, usize, &'static str, &'static ClassButtonF)>> =
        LazyLock::new(|| {
            vec![
                (0, 0, "\\", &class_association as &ClassButtonF),
                (0, 1, "↘", &class_generalization as &ClassButtonF),
            ]
        });
}

pub fn default_settings() -> Box<dyn DiagramSettings> {
    let classes = vec![
        (
            UmlClassToolStage::Class {
                name: "Customer".to_owned(),
                stereotype: usecase_models::ACTOR.to_owned(),
                is_abstract: false,
                render_style: UmlClassRenderStyle::StickFigure,
                background_color: MGlobalColor::None,
            },
            "Actor",
            Some(egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Num1,
            )),
        ),
        (
            UmlClassToolStage::Class {
                name: "Customer".to_owned(),
                stereotype: usecase_models::ACTOR.to_owned(),
                is_abstract: false,
                render_style: UmlClassRenderStyle::Class,
                background_color: MGlobalColor::None,
            },
            "Class Actor",
            Some(egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Num2,
            )),
        ),
        (
            UmlClassToolStage::UseCase {
                name: "Registration".to_owned(),
                stereotype: usecase_models::NONE.to_owned(),
                is_abstract: false,
                render_style: UseCaseRenderStyle::Ellipse,
                background_color: MGlobalColor::None,
            },
            "Icon Use Case",
            Some(egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Num3,
            )),
        ),
        (
            UmlClassToolStage::UseCase {
                name: "Registration".to_owned(),
                stereotype: usecase_models::NONE.to_owned(),
                is_abstract: false,
                render_style: UseCaseRenderStyle::RectangleWithEllipseIcon,
                background_color: MGlobalColor::None,
            },
            "Rectangle Use Case",
            None,
        ),
    ];

    let mut relationships = Vec::new();
    relationships.push((
        UmlClassToolStage::LinkStart {
            link_type: LinkType::Generalization {
                set_name: "".to_owned(),
            },
        },
        "Generalization (Set)",
        Some(egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::Num5,
        )),
    ));
    relationships.push((
        UmlClassToolStage::LinkStart {
            link_type: LinkType::Association {
                stereotype: "".to_owned(),
                source_multiplicity: "0..*".to_owned(),
                target_multiplicity: "1..1".to_owned(),
            },
        },
        "Association",
        Some(egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::Num6,
        )),
    ));
    for (stereotype, label) in [
        (usecase_models::EXTEND, "Extend"),
        (usecase_models::INCLUDE, "Include"),
    ] {
        relationships.push((
            UmlClassToolStage::LinkStart {
                link_type: LinkType::Dependency {
                    target_arrow_open: true,
                    stereotype: stereotype.to_owned(),
                    name: "".to_owned(),
                },
            },
            label,
            None,
        ));
    }

    let palette_items = vec![
        ("Classes", classes),
        ("Relationships", relationships),
        (
            "Other",
            vec![
                (
                    UmlClassToolStage::PackageStart {
                        name: "Boundary".to_owned(),
                        stereotype: "".to_owned(),
                        kind: UmlClassPackageKind::Rectangle,
                    },
                    "Boundary",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num8,
                    )),
                ),
                (
                    UmlClassToolStage::Note {
                        stereotype: "".to_owned(),
                        text: "a note".to_owned(),
                        align: egui::Align2::CENTER_CENTER,
                        background_color: MGlobalColor::None,
                    },
                    "Note",
                    Some(egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Num9,
                    )),
                ),
                (UmlClassToolStage::NoteLinkStart, "Note Link", None),
            ],
        ),
    ];

    super::super::umlclass::umlclass_controllers::default_settings_helper::<UseCaseProfile>(
        palette_items,
        buttons::INSTANCE_BUTTONS.clone(),
        buttons::CLASS_BUTTONS.clone(),
    )
}

pub fn settings_deserializer(value: toml::Value) -> Result<Box<dyn DiagramSettings>, ()> {
    super::super::umlclass::umlclass_controllers::settings_deserializer_helper::<UseCaseProfile>(
        value,
        buttons::INSTANCE_BUTTONS.clone(),
        buttons::CLASS_BUTTONS.clone(),
    )
}

inventory::submit! {DiagramInfo {
    type_indentifier: "umlclass-usecase",
    pretty_name: "Use Case diagram",
    default_settings: &(default_settings as DefaultSettingsF),
    settings_deserializer: &(settings_deserializer as DeserializeSettingsF),
    diagram_creation_data: DiagramCreationData {
        directory: "/Unified Modeling Language",
        description: "Use Case diagram (users, use cases, etc.)",
        constructors: &[
            ("empty", &((|no| format!("New Use Case diagram {}", no)) as DefaultNameF), &(new as DiagramConstructorF)),
            ("demo", &((|no| format!("Demo Use Case diagram {}", no)) as DefaultNameF), &(demo as DiagramConstructorF)),
        ],
    },
    deserializer: &(deserializer as DeserializeControllerF),
    clipboard_visualizer: &(draw_clipboard_elements::<UmlClassDomain<UseCaseProfile>> as ShowClipboardF),
}}
