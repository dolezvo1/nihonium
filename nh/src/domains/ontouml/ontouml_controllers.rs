use super::super::umlclass::{
    umlclass_controllers::{
        LinkType, PlantUmlTab, StereotypeController, UmlClassDiagramAdapter, UmlClassDomain,
        UmlClassElementOrVertex, UmlClassElementView, UmlClassProfile, UmlClassToolStage,
        new_umlclass_association, new_umlclass_class, new_umlclass_generalization,
    },
    umlclass_models::UmlClassDiagram,
};
use crate::{
    DefaultNameF, DefaultSettingsF, DeserializeControllerF, DeserializeSettingsF,
    DiagramConstructorF, DiagramCreationData, DiagramInfo, ShowClipboardF,
    common::{
        controller::{
            ControllerAdapter, DiagramController, DiagramControllerGen2, Domain,
            ElementControllerGen2, GlobalDrawingContext, InsensitiveCommand, MGlobalColor,
            MultiDiagramController, ProjectCommand, View, draw_clipboard_elements,
        },
        diagram_settings::DiagramSettings,
        eref::ERef,
        model::{BucketNoT, PositionNoT},
        project_serde::{NhDeserializeError, NhDeserializeInstantiator, NhDeserializer},
        string_ext::StringExt,
        uuid::{ControllerUuid, ModelUuid, ViewUuid},
        views::multiconnection_view::MULTICONNECTION_SOURCE_BUCKET,
    },
    domains::{
        ontouml::ontouml_models,
        umlclass::{
            umlclass_controllers::{PartialUmlClassElement, UmlClassRenderStyle, UmlClassView},
            umlclass_models::{UmlClass, UmlClassElement, UmlClassInstance, UmlClassPackageKind},
        },
    },
};
use eframe::egui;
use std::{
    collections::HashSet,
    sync::{Arc, RwLock},
};

#[derive(Clone, Default)]
pub struct OntoUmlProfile;
impl UmlClassProfile for OntoUmlProfile {
    type ClassStereotypeController = OntoUmlClassStereotypeController;
    type AssociationStereotypeController = OntoUmlAssociationStereotypeController;

    fn diagram_type() -> &'static str {
        "umlclass-ontouml"
    }
    fn menubar_options_fun(
        model: &ERef<UmlClassDiagram>,
        view_uuid: &ViewUuid,
        _drawing_context: &GlobalDrawingContext,
        ui: &mut egui::Ui,
        _local_commands: &mut Vec<
            InsensitiveCommand<
                <UmlClassDomain<Self> as Domain>::OrdinalMovementT,
                <UmlClassDomain<Self> as Domain>::AddCommandElementT,
                <UmlClassDomain<Self> as Domain>::PropChangeT,
            >,
        >,
        project_commands: &mut Vec<ProjectCommand>,
    ) {
        if ui.button("PlantUML description").clicked() {
            let uuid = uuid::Uuid::now_v7();
            project_commands.push(ProjectCommand::AddCustomTab(
                uuid,
                Arc::new(RwLock::new(PlantUmlTab::new(model.clone()))),
            ));
        }
        if ui.button("OntoUML Validations").clicked() {
            let uuid = uuid::Uuid::now_v7();
            project_commands.push(ProjectCommand::AddCustomTab(
                uuid,
                Arc::new(RwLock::new(
                    super::ontouml_validations::OntoUmlValidationTab::new(
                        model.clone(),
                        *view_uuid,
                    ),
                )),
            ));
        }
        ui.separator();
    }
}

#[derive(serde::Serialize, nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
pub struct OntoUmlControllerAdapter {
    #[nh_context_serde(entity)]
    model: ERef<UmlClassDiagram>,
}

impl ControllerAdapter<UmlClassDomain<OntoUmlProfile>> for OntoUmlControllerAdapter {
    type DiagramViewT = DiagramControllerGen2<
        UmlClassDomain<OntoUmlProfile>,
        UmlClassDiagramAdapter<OntoUmlProfile>,
    >;

    fn model(&self) -> ERef<UmlClassDiagram> {
        self.model.clone()
    }
    fn clone_with_model(&self, new_model: ERef<UmlClassDiagram>) -> Self {
        Self { model: new_model }
    }
    fn controller_type(&self) -> &'static str {
        "umlclass-ontouml"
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
        if ui.button("OntoUML Diagram").clicked() {
            return Some(Self::DiagramViewT::new(
                ViewUuid::now_v7().into(),
                "New Shared OntoUML Diagram".to_owned().into(),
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
    elements: Vec<UmlClassElementView<OntoUmlProfile>>,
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
                UmlClassDiagramAdapter::<OntoUmlProfile>::new(model),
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
    fn new_ontouml_class(
        name: &str,
        stereotype: &str,
        is_abstract: bool,
        position: egui::Pos2,
    ) -> (ERef<UmlClass>, ERef<UmlClassView<OntoUmlProfile>>) {
        new_umlclass_class(
            name.to_arc(),
            stereotype.to_arc(),
            is_abstract,
            Vec::new(),
            Vec::new(),
            position,
            UmlClassRenderStyle::Class,
            MGlobalColor::None,
            false,
        )
    }

    let (animal_model, animal_view) = new_ontouml_class(
        "Animal",
        ontouml_models::KIND,
        false,
        egui::Pos2::new(350.0, 200.0),
    );
    let (temp_model, temp_view) = new_ontouml_class(
        "Body Temperature",
        ontouml_models::QUALITY,
        false,
        egui::Pos2::new(100.0, 200.0),
    );
    let (human_model, human_view) = new_ontouml_class(
        "Human",
        ontouml_models::SUBKIND,
        false,
        egui::Pos2::new(350.0, 350.0),
    );
    let (alive_model, alive_view) = new_ontouml_class(
        "Alive",
        ontouml_models::PHASE,
        false,
        egui::Pos2::new(550.0, 160.0),
    );
    let (dead_model, dead_view) = new_ontouml_class(
        "Dead",
        ontouml_models::PHASE,
        false,
        egui::Pos2::new(550.0, 250.0),
    );
    let (spouse_model, spouse_view) = new_ontouml_class(
        "Spouse",
        ontouml_models::ROLE,
        false,
        egui::Pos2::new(350.0, 500.0),
    );
    let (marriage_model, marriage_view) = new_ontouml_class(
        "Marriage",
        ontouml_models::RELATOR,
        false,
        egui::Pos2::new(550.0, 500.0),
    );

    let (gen_phase_model, gen_phase_view) = new_umlclass_generalization(
        "".to_arc(),
        Some((ViewUuid::now_v7(), egui::Pos2::new(480.0, 200.0))),
        (alive_model.clone(), alive_view.clone().into()),
        (animal_model.clone(), animal_view.clone().into()),
    );
    gen_phase_model.write().set_is_covering = true;
    gen_phase_model.write().set_is_disjoint = true;

    let (gen_human_model, gen_human_view) = new_umlclass_generalization(
        "".to_arc(),
        None,
        (human_model.clone(), human_view.clone().into()),
        (animal_model.clone(), animal_view.clone().into()),
    );

    let (gen_spouse_model, gen_spouse_view) = new_umlclass_generalization(
        "".to_arc(),
        None,
        (spouse_model.clone(), spouse_view.clone().into()),
        (human_model.clone(), human_view.clone().into()),
    );

    let (char_model, char_view) = new_umlclass_association(
        ontouml_models::CHARACTERIZATION.to_arc(),
        "".to_arc(),
        "1".to_arc(),
        "1".to_arc(),
        None,
        (animal_model.clone().into(), animal_view.clone().into()),
        (temp_model.clone().into(), temp_view.clone().into()),
    );

    let (mediation_model, mediation_view) = new_umlclass_association(
        ontouml_models::MEDIATION.to_arc(),
        "".to_arc(),
        "2..2".to_arc(),
        "1..1".to_arc(),
        None,
        (spouse_model.clone().into(), spouse_view.clone().into()),
        (marriage_model.clone().into(), marriage_view.clone().into()),
    );

    let diagram = ERef::new(UmlClassDiagram::new(
        ModelUuid::now_v7(),
        name.to_arc(),
        vec![
            animal_model.into(),
            temp_model.into(),
            char_model.into(),
            human_model.into(),
            gen_human_model.into(),
            alive_model.into(),
            dead_model.into(),
            gen_phase_model.into(),
            spouse_model.into(),
            gen_spouse_model.into(),
            marriage_model.into(),
            mediation_model.into(),
        ],
    ));

    let gen_uuid = *gen_phase_view.read().uuid();
    gen_phase_view.write().apply_command(
        &diagram,
        &InsensitiveCommand::AddDependency {
            target: gen_uuid,
            bucket: MULTICONNECTION_SOURCE_BUCKET,
            position: None,
            element: UmlClassElementOrVertex::Element(dead_view.clone().into()),
            into_model: true,
        },
        &mut Vec::new(),
        &mut HashSet::new(),
    );

    new_controlller(
        diagram,
        name.to_owned(),
        vec![
            animal_view.into(),
            temp_view.into(),
            char_view.into(),
            human_view.into(),
            gen_human_view.into(),
            alive_view.into(),
            dead_view.into(),
            gen_phase_view.into(),
            spouse_view.into(),
            gen_spouse_view.into(),
            marriage_view.into(),
            mediation_view.into(),
        ],
    )
}

pub fn deserializer(
    uuid: ControllerUuid,
    d: &mut NhDeserializer,
) -> Result<ERef<dyn DiagramController>, NhDeserializeError> {
    Ok(d.get_entity::<MultiDiagramController<
        UmlClassDomain<OntoUmlProfile>,
        OntoUmlControllerAdapter,
        DiagramControllerGen2<
            UmlClassDomain<OntoUmlProfile>,
            UmlClassDiagramAdapter<OntoUmlProfile>,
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
        PartialUmlClassElement<OntoUmlProfile>,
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
            PartialUmlClassElement<OntoUmlProfile>,
            bool,
        ) + Send
        + Sync;
    pub static INSTANCE_BUTTONS: LazyLock<Vec<(usize, usize, &'static str, &InstanceButtonF)>> =
        LazyLock::new(|| vec![(0, 0, "\\", &instance_association as &InstanceButtonF)]);
    fn class_association(
        m: ERef<UmlClass>,
    ) -> (
        UmlClassToolStage,
        UmlClassToolStage,
        PartialUmlClassElement<OntoUmlProfile>,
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
        PartialUmlClassElement<OntoUmlProfile>,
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
            PartialUmlClassElement<OntoUmlProfile>,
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
    let mut classes = Vec::new();
    for (stereotype, label, name, is_abstract, ksc) in [
        // Sortals
        (
            ontouml_models::KIND,
            "Kind",
            "Animal",
            false,
            Some(egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Num1,
            )),
        ),
        (
            ontouml_models::SUBKIND,
            "Subkind",
            "Human",
            false,
            Some(egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Num2,
            )),
        ),
        (
            ontouml_models::PHASE,
            "Phase",
            "Adult",
            false,
            Some(egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Num3,
            )),
        ),
        (
            ontouml_models::ROLE,
            "Role",
            "Married",
            false,
            Some(egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Num4,
            )),
        ),
        (
            ontouml_models::COLLECTIVE,
            "Collective",
            "Forest",
            false,
            None,
        ),
        (
            ontouml_models::QUANTITY,
            "Quantity",
            "Petroleum",
            false,
            None,
        ),
        (
            ontouml_models::RELATOR,
            "Relator",
            "Subscription",
            false,
            None,
        ),
        // Nonsortals
        (
            ontouml_models::CATEGORY,
            "Category",
            "Living thing",
            true,
            None,
        ),
        (
            ontouml_models::PHASE_MIXIN,
            "Phase Mixin",
            "Broken",
            true,
            None,
        ),
        (
            ontouml_models::ROLE_MIXIN,
            "Role Mixin",
            "Customer",
            true,
            None,
        ),
        (ontouml_models::MIXIN, "Mixin", "Luxury good", true, None),
        // Aspects
        (ontouml_models::MODE, "Mode", "Intention", false, None),
        (ontouml_models::QUALITY, "Quality", "Height", false, None),
    ] {
        classes.push((
            UmlClassToolStage::Class {
                name: name.to_owned(),
                stereotype: stereotype.to_owned(),
                is_abstract,
                render_style: UmlClassRenderStyle::Class,
                background_color: MGlobalColor::None,
            },
            label,
            ksc,
        ));
    }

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
    for (stereotype, label) in [
        (ontouml_models::FORMAL, "Formal"),
        (ontouml_models::MEDIATION, "Mediation"),
        (ontouml_models::CHARACTERIZATION, "Characterization"),
        (ontouml_models::STRUCTURATION, "Structuration"),
        (ontouml_models::COMPONENT_OF, "ComponentOf"),
        (ontouml_models::CONTAINMENT, "Containment"),
        (ontouml_models::MEMBER_OF, "MemberOf"),
        (ontouml_models::SUBCOLLECTION_OF, "SubcollectionOf"),
        (ontouml_models::SUBQUANTITY_OF, "SubquantityOf"),
    ] {
        relationships.push((
            UmlClassToolStage::LinkStart {
                link_type: LinkType::Association {
                    stereotype: stereotype.to_owned(),
                    source_multiplicity: "0..*".to_owned(),
                    target_multiplicity: "1..1".to_owned(),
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
                        name: "a package".to_owned(),
                        stereotype: "".to_owned(),
                        kind: UmlClassPackageKind::Folder,
                    },
                    "Package",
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

    super::super::umlclass::umlclass_controllers::default_settings_helper::<OntoUmlProfile>(
        palette_items,
        buttons::INSTANCE_BUTTONS.clone(),
        buttons::CLASS_BUTTONS.clone(),
    )
}

pub fn settings_deserializer(value: toml::Value) -> Result<Box<dyn DiagramSettings>, ()> {
    super::super::umlclass::umlclass_controllers::settings_deserializer_helper::<OntoUmlProfile>(
        value,
        buttons::INSTANCE_BUTTONS.clone(),
        buttons::CLASS_BUTTONS.clone(),
    )
}

inventory::submit! {DiagramInfo {
    type_indentifier: "umlclass-ontouml",
    pretty_name: "OntoUML UFO-A diagram",
    default_settings: &(default_settings as DefaultSettingsF),
    settings_deserializer: &(settings_deserializer as DeserializeSettingsF),
    diagram_creation_data: DiagramCreationData {
        directory: "",
        description: "OntoUML UFO-A diagram (UML Class diagram profile for modelling of ontological concepts)",
        constructors: &[
            ("empty", &((|no| format!("New OntoUML diagram {}", no)) as DefaultNameF), &(new as DiagramConstructorF)),
            ("demo", &((|no| format!("Demo OntoUML diagram {}", no)) as DefaultNameF), &(demo as DiagramConstructorF)),
        ],
    },
    deserializer: &(deserializer as DeserializeControllerF),
    clipboard_visualizer: &(draw_clipboard_elements::<UmlClassDomain<OntoUmlProfile>> as ShowClipboardF),
}}

#[derive(Clone, Default)]
pub struct OntoUmlClassStereotypeController {
    display_string: String,
    buffer: &'static str,
}

impl StereotypeController for OntoUmlClassStereotypeController {
    fn show(&mut self, ui: &mut egui::Ui) -> bool {
        ui.label("Stereotype:");
        let mut changed = false;
        egui::ComboBox::from_id_salt("Class stereotype:")
            .selected_text(&self.display_string)
            .show_ui(ui, |ui| {
                for e in [
                    (ontouml_models::NONE, "None"),
                    // Sortals
                    (ontouml_models::KIND, "Kind"),
                    (ontouml_models::SUBKIND, "Subkind"),
                    (ontouml_models::PHASE, "Phase"),
                    (ontouml_models::ROLE, "Role"),
                    (ontouml_models::COLLECTIVE, "Collective"),
                    (ontouml_models::QUANTITY, "Quantity"),
                    (ontouml_models::RELATOR, "Relator"),
                    // Nonsortals
                    (ontouml_models::CATEGORY, "Category"),
                    (ontouml_models::PHASE_MIXIN, "PhaseMixin"),
                    (ontouml_models::ROLE_MIXIN, "RoleMixin"),
                    (ontouml_models::MIXIN, "Mixin"),
                    // Aspects
                    (ontouml_models::MODE, "Mode"),
                    (ontouml_models::QUALITY, "Quality"),
                ] {
                    if ui.selectable_value(&mut self.buffer, e.0, e.1).changed() {
                        changed = true;
                        self.refresh(e.0);
                    }
                }
            });
        changed
    }
    fn get_raw(&self) -> String {
        self.buffer.to_owned()
    }
    fn is_valid(&self, value: &str) -> bool {
        ontouml_models::ontouml_class_stereotype_literal(value).is_some()
    }
    fn refresh(&mut self, new_value: &str) {
        if let Some(new_value) = ontouml_models::ontouml_class_stereotype_literal(new_value) {
            self.buffer = new_value;
        }
        self.display_string = if self.buffer.is_empty() {
            "None".to_owned()
        } else {
            format!("«{}»", self.buffer)
        };
    }
}

#[derive(Clone, Default)]
pub struct OntoUmlAssociationStereotypeController {
    display_string: String,
    buffer: &'static str,
}

impl StereotypeController for OntoUmlAssociationStereotypeController {
    fn show(&mut self, ui: &mut egui::Ui) -> bool {
        ui.label("Stereotype:");
        let mut changed = false;
        egui::ComboBox::from_id_salt("Association stereotype:")
            .selected_text(&self.display_string)
            .show_ui(ui, |ui| {
                for sv in [
                    (ontouml_models::NONE, "None"),
                    (ontouml_models::FORMAL, "Formal"),
                    (ontouml_models::MEDIATION, "Mediation"),
                    (ontouml_models::CHARACTERIZATION, "Characterization"),
                    (ontouml_models::STRUCTURATION, "Structuration"),
                    (ontouml_models::COMPONENT_OF, "ComponentOf"),
                    (ontouml_models::CONTAINMENT, "Containment"),
                    (ontouml_models::MEMBER_OF, "MemberOf"),
                    (ontouml_models::SUBCOLLECTION_OF, "SubcollectionOf"),
                    (ontouml_models::SUBQUANTITY_OF, "SubquantityOf"),
                ] {
                    if ui.selectable_value(&mut self.buffer, sv.0, sv.1).changed() {
                        changed = true;
                        self.refresh(sv.0);
                    }
                }
            });
        changed
    }
    fn get_raw(&self) -> String {
        self.buffer.to_owned()
    }
    fn is_valid(&self, value: &str) -> bool {
        ontouml_models::ontouml_association_stereotype_literal(value).is_some()
    }
    fn refresh(&mut self, new_value: &str) {
        if let Some(new_value) = ontouml_models::ontouml_association_stereotype_literal(new_value) {
            self.buffer = new_value;
        }
        self.display_string = if self.buffer.is_empty() {
            "None".to_owned()
        } else {
            format!("«{}»", self.buffer)
        };
    }
}
