use std::collections::HashMap;

use eframe::egui;

use crate::{
    CustomTab,
    common::{
        canvas,
        controller::{DiagramCommand, GlobalDrawingContext, ProjectCommand, SimpleProjectCommand},
        eref::ERef,
        model::Model,
        uuid::{ModelUuid, ViewUuid},
    },
    domains::bpmn::bpmn_models::{
        BpmnAssociableElement, BpmnBoundaryIntermediateEventKind, BpmnDiagram, BpmnElement,
        BpmnEventKind, BpmnGatewayKind, BpmnIntermediateEventKind, BpmnMessageEdgeKind,
        BpmnMessageableElement, BpmnPool, BpmnSequenceEdgeKind, BpmnSequenceNonFinalElement,
        BpmnSequenceNonInitialElement, BpmnStandaloneElement, BpmnStartEventKind,
        BpmnSubprocessKind, BpmnTaskKind,
    },
};

#[derive(PartialEq, Debug)]
enum ValidationProblem {
    Error { uuid: ModelUuid, text: String },
    Warning { uuid: ModelUuid, text: String },
}

pub struct BpmnValidationTab {
    model: ERef<BpmnDiagram>,
    view_uuid: ViewUuid,
    results: Option<Vec<ValidationProblem>>,
}

impl BpmnValidationTab {
    pub fn new(model: ERef<BpmnDiagram>, view_uuid: ViewUuid) -> Self {
        Self {
            model,
            view_uuid,
            results: None,
        }
    }
}

impl CustomTab for BpmnValidationTab {
    fn title(&self) -> String {
        "BPMN Validations".to_owned()
    }

    fn show(
        &mut self,
        gdc: &GlobalDrawingContext,
        ui: &mut egui::Ui,
        commands: &mut Vec<ProjectCommand>,
    ) {
        ui.horizontal(|ui| {
            if ui.button("Clear highlighting").clicked() {
                commands.push(
                    SimpleProjectCommand::SpecificDiagramCommand(
                        self.view_uuid,
                        DiagramCommand::HighlightAllElements(false, canvas::Highlight::ALL),
                    )
                    .into(),
                );
            }

            if ui.button("Validate").clicked() {
                let results = validate(&self.model);

                commands.push(
                    SimpleProjectCommand::SpecificDiagramCommand(
                        self.view_uuid,
                        DiagramCommand::HighlightAllElements(false, canvas::Highlight::ALL),
                    )
                    .into(),
                );

                for rr in &results {
                    match rr {
                        ValidationProblem::Error { uuid, .. } => {
                            commands.push(
                                SimpleProjectCommand::SpecificDiagramCommand(
                                    self.view_uuid,
                                    DiagramCommand::HighlightElement(
                                        (*uuid).into(),
                                        true,
                                        canvas::Highlight::INVALID,
                                    ),
                                )
                                .into(),
                            );
                        }
                        ValidationProblem::Warning { uuid, .. } => {
                            commands.push(
                                SimpleProjectCommand::SpecificDiagramCommand(
                                    self.view_uuid,
                                    DiagramCommand::HighlightElement(
                                        (*uuid).into(),
                                        true,
                                        canvas::Highlight::WARNING,
                                    ),
                                )
                                .into(),
                            );
                        }
                    }
                }

                self.results = Some(results);
            }
        });

        if let Some(results) = &self.results {
            if results.is_empty() {
                ui.label("No problems found");
            } else {
                ui.label("Results:");

                let tb = egui_extras::TableBuilder::new(ui)
                    .column(egui_extras::Column::auto().resizable(true))
                    .column(egui_extras::Column::auto().resizable(true))
                    .column(egui_extras::Column::remainder().resizable(true));

                tb.body(|mut body| {
                    for rr in results {
                        body.row(30.0, |mut row| {
                            let uuid = match rr {
                                ValidationProblem::Error { uuid, .. } => *uuid,
                                ValidationProblem::Warning { uuid, .. } => *uuid,
                            };

                            row.col(|ui| {
                                ui.label(match rr {
                                    ValidationProblem::Error { .. } => "Error",
                                    ValidationProblem::Warning { .. } => "Warning",
                                });
                            });

                            row.col(|ui| {
                                if ui.label(&*gdc.model_labels.get(&uuid)).clicked() {
                                    commands.push(
                                        SimpleProjectCommand::SpecificDiagramCommand(
                                            self.view_uuid,
                                            DiagramCommand::HighlightAllElements(
                                                false,
                                                canvas::Highlight::SELECTED,
                                            ),
                                        )
                                        .into(),
                                    );
                                    commands.push(
                                        SimpleProjectCommand::SpecificDiagramCommand(
                                            self.view_uuid,
                                            DiagramCommand::HighlightElement(
                                                uuid.into(),
                                                true,
                                                canvas::Highlight::SELECTED,
                                            ),
                                        )
                                        .into(),
                                    );
                                    commands.push(
                                        SimpleProjectCommand::SpecificDiagramCommand(
                                            self.view_uuid,
                                            DiagramCommand::PanToElement(uuid.into(), false),
                                        )
                                        .into(),
                                    );
                                }
                            });

                            match rr {
                                ValidationProblem::Error { text, .. } => {
                                    row.col(|ui| {
                                        ui.label(text);
                                    });
                                }
                                ValidationProblem::Warning { text, .. } => {
                                    row.col(|ui| {
                                        ui.label(text);
                                    });
                                }
                            }
                        });
                    }
                });
            }
        }
    }
}

// Based on https://dspace.cvut.cz/entities/publication/c8a37f4f-fc2f-4c92-b5e4-68c1981e66f4, which is based on BPMN Method and Style
fn validate(model: &ERef<BpmnDiagram>) -> Vec<ValidationProblem> {
    let mut problems = Vec::new();
    let m = model.read();

    fn r_basic(
        problems: &mut Vec<ValidationProblem>,
        e: &BpmnElement,
        nearest_subprocess_kind: Option<BpmnSubprocessKind>,
    ) {
        match e {
            BpmnElement::Task(inner) => {
                let r = inner.read();
                for e in &r.attached_events {
                    r_basic(problems, &e.clone().into(), nearest_subprocess_kind);
                }
            }
            BpmnElement::Subprocess(inner) => {
                let r = inner.read();

                for e in &r.contained_elements {
                    r_basic(problems, &e.clone().to_element(), Some(r.kind));
                }
                for e in &r.attached_events {
                    r_basic(problems, &e.clone().into(), Some(r.kind));
                }
            }
            BpmnElement::Pool(inner) => {
                let r = inner.read();

                for e in &r.swimlanes {
                    r_basic(problems, &e.clone().into(), nearest_subprocess_kind);
                }
            }
            BpmnElement::PoolSwimlane(inner) => {
                let r = inner.read();

                for e in &r.contained_elements {
                    r_basic(problems, &e.clone().to_element(), nearest_subprocess_kind);
                }
            }
            // validate event types
            BpmnElement::StartEvent(inner) => {
                let r = inner.read();

                if r.subkind == BpmnStartEventKind::Noninterrupting
                    && !matches!(
                        nearest_subprocess_kind,
                        Some(BpmnSubprocessKind::EventSubprocess)
                    )
                {
                    problems.push(ValidationProblem::Error {
                        uuid: *r.uuid,
                        text: format!("Non-interrupting Start Event cannot be located outside of an event subprocess"),
                    });
                }

                match nearest_subprocess_kind {
                    None if !matches!(
                        r.kind,
                        BpmnEventKind::Unspecified
                            | BpmnEventKind::Message
                            | BpmnEventKind::Timer
                            | BpmnEventKind::Conditional
                            | BpmnEventKind::Signal
                            | BpmnEventKind::Multiple
                            | BpmnEventKind::ParallelMultiple
                    ) =>
                    {
                        problems.push(ValidationProblem::Error {
                            uuid: *r.uuid,
                            text: format!("Start Event (outside of a subprocess) cannot have {} type (valid options: Unspecified, Message, Timer, Conditional, Signal, Multiple, Parallel Multiple)", r.kind.as_str()),
                        });
                    }
                    Some(BpmnSubprocessKind::Subprocess | BpmnSubprocessKind::Transaction)
                        if r.kind != BpmnEventKind::Unspecified =>
                    {
                        problems.push(ValidationProblem::Error {
                            uuid: *r.uuid,
                            text: format!("Start Event (inside a standard subprocess) cannot have {} type (valid options: Unspecified)", r.kind.as_str()),
                        });
                    }
                    Some(BpmnSubprocessKind::EventSubprocess)
                        if !matches!(
                            (r.kind, r.subkind),
                            (
                                BpmnEventKind::Message
                                    | BpmnEventKind::Timer
                                    | BpmnEventKind::Signal
                                    | BpmnEventKind::Multiple
                                    | BpmnEventKind::ParallelMultiple,
                                _
                            ) | (
                                BpmnEventKind::Conditional
                                    | BpmnEventKind::Error
                                    | BpmnEventKind::Compensation,
                                BpmnStartEventKind::Interrupting
                            )
                        ) =>
                    {
                        problems.push(ValidationProblem::Error {
                            uuid: *r.uuid,
                            text: format!("Start Event (inside an event subprocess) cannot have {} {} type (valid options: Message, Timer, Signal, Multiple, Parallel Multiple, Interrupting Conditional, Interrupting Error, Interrupting Compensation)", r.subkind.as_str(), r.kind.as_str()),
                        });
                    }
                    _ => {}
                }
            }
            BpmnElement::IntermediateEvent(inner) => {
                let r = inner.read();

                if !matches!(
                    (r.kind, r.subkind),
                    (
                        BpmnEventKind::Timer
                            | BpmnEventKind::Conditional
                            | BpmnEventKind::ParallelMultiple,
                        BpmnIntermediateEventKind::Catching
                    ) | (
                        BpmnEventKind::Unspecified
                            | BpmnEventKind::Escalation
                            | BpmnEventKind::Compensation,
                        BpmnIntermediateEventKind::Throwing
                    ) | (
                        BpmnEventKind::Message
                            | BpmnEventKind::Link
                            | BpmnEventKind::Signal
                            | BpmnEventKind::Multiple,
                        _
                    )
                ) {
                    problems.push(ValidationProblem::Error {
                        uuid: *r.uuid,
                        text: format!("Intermediate Event cannot have {} {} type (valid options: Message, Link, Signal, Multiple, Catching Timer, Catching Conditional, Catching Parallel Multiple, Throwing Unspecified, Throwing Esacalation, Throwing Compensation)", r.subkind.as_str(), r.kind.as_str()),
                    });
                }
            }
            BpmnElement::EndEvent(inner) => {
                let r = inner.read();

                if !matches!(
                    r.kind,
                    BpmnEventKind::Unspecified
                        | BpmnEventKind::Message
                        | BpmnEventKind::Escalation
                        | BpmnEventKind::Error
                        | BpmnEventKind::Cancel
                        | BpmnEventKind::Compensation
                        | BpmnEventKind::Signal
                        | BpmnEventKind::Multiple
                        | BpmnEventKind::Terminate
                ) {
                    problems.push(ValidationProblem::Error {
                        uuid: *r.uuid,
                        text: format!("End Event cannot have {} type (valid options: Unspecified, Message, Escalation, Error, Cancel, Compensation, Signal, Multiple, Terminate)", r.kind.as_str()),
                    });
                }
            }
            BpmnElement::BoundaryIntermediateEvent(inner) => {
                let r = inner.read();

                if !matches!(
                    (r.kind, r.subkind),
                    (
                        BpmnEventKind::Message
                            | BpmnEventKind::Timer
                            | BpmnEventKind::Conditional
                            | BpmnEventKind::Escalation
                            | BpmnEventKind::Signal
                            | BpmnEventKind::Multiple
                            | BpmnEventKind::ParallelMultiple,
                        _
                    ) | (
                        BpmnEventKind::Error | BpmnEventKind::Cancel | BpmnEventKind::Compensation,
                        BpmnBoundaryIntermediateEventKind::Interrupting
                    )
                ) {
                    problems.push(ValidationProblem::Error {
                        uuid: *r.uuid,
                        text: format!("Boundary Intermediate Event cannot have {} {} type (valid options: Message, Timer, Conditional, Escalation, Signal, Multiple, Parallel Multiple, Interrupting Error, Interrupting Cancel, Interrupting Compensation)", r.subkind.as_str(), r.kind.as_str()),
                    });
                }
            }
            BpmnElement::SequenceEdge(inner) => {
                let r = inner.read();

                if let BpmnSequenceNonFinalElement::Gateway(s) = &r.source
                    && s.read().kind == BpmnGatewayKind::EventBased
                {
                    let is_valid_target = match &r.target {
                        BpmnSequenceNonInitialElement::Task(inner) => {
                            matches!(inner.read().kind, BpmnTaskKind::Receive)
                        }
                        BpmnSequenceNonInitialElement::IntermediateEvent(inner) => {
                            matches!(inner.read().subkind, BpmnIntermediateEventKind::Catching)
                        }
                        _ => false,
                    };
                    if !is_valid_target {
                        problems.push(ValidationProblem::Error {
                            uuid: *r.uuid,
                            text: format!("Sequence Flow edge with source in an Event-Based Gateway must have a Cathing Intermediate Event or Receive Task as its target"),
                        });
                    }
                }

                if r.kind == BpmnSequenceEdgeKind::ConditionalBranch {
                    let may_have_outgoing_conditional_flow = match &r.source {
                        BpmnSequenceNonFinalElement::Gateway(inner) => !matches!(
                            inner.read().kind,
                            BpmnGatewayKind::Parallel | BpmnGatewayKind::EventBased
                        ),
                        _ => true,
                    };
                    if !may_have_outgoing_conditional_flow {
                        problems.push(ValidationProblem::Error {
                            uuid: *r.uuid,
                            text: format!("Parallel/Event Gateway is not a valid source of a conditional sequence flow edge"),
                        });
                    }
                }
                if r.kind == BpmnSequenceEdgeKind::DefaultBranch {
                    let may_have_outgoing_default_flow = match &r.source {
                        BpmnSequenceNonFinalElement::Task(_)
                        | BpmnSequenceNonFinalElement::Subprocess(_) => true,
                        BpmnSequenceNonFinalElement::Gateway(inner) => matches!(
                            inner.read().kind,
                            BpmnGatewayKind::Exclusive
                                | BpmnGatewayKind::Inclusive
                                | BpmnGatewayKind::Complex
                        ),
                        _ => false,
                    };
                    if !may_have_outgoing_default_flow {
                        problems.push(ValidationProblem::Error {
                            uuid: *r.uuid,
                            text: format!("Source element is not a valid source of a default sequence flow edge (valid options: Activity, Exclusive Gateway, Inclusive Gateway, Complex Gateway)"),
                        });
                    }
                }

                if r.kind != BpmnSequenceEdgeKind::DefaultBranch
                    && let BpmnSequenceNonFinalElement::Gateway(s) = &r.source
                    && !matches!(
                        s.read().kind,
                        BpmnGatewayKind::Parallel
                            | BpmnGatewayKind::EventBased
                            | BpmnGatewayKind::ExclusiveEventBased
                            | BpmnGatewayKind::ParallelEventBased
                    )
                    && r.condition.is_empty()
                {
                    problems.push(ValidationProblem::Warning {
                        uuid: *r.uuid,
                        text: format!("Non-Default Sequence Flow edge from a non-Parallel, non-Event-Based Gateway should have a description"),
                    });
                }
            }
            BpmnElement::MessageEdge(inner) => {
                let r = inner.read();

                if r.kind == BpmnMessageEdgeKind::Throwing && r.name.is_empty() {
                    problems.push(ValidationProblem::Warning {
                        uuid: *r.uuid,
                        text: format!("Outgoing Message Flow should have a name"),
                    });
                }

                fn is_black_box(p: &BpmnPool) -> bool {
                    p.swimlanes.len() == 1
                        && p.swimlanes.first().unwrap().read().contained_elements.len() == 0
                }
                let message_source_valid = match &r.source {
                    BpmnMessageableElement::Task(inner) => {
                        matches!(inner.read().kind, BpmnTaskKind::Send)
                    }
                    BpmnMessageableElement::Subprocess(_)
                    | BpmnMessageableElement::StartEvent(_)
                    | BpmnMessageableElement::BoundaryIntermediateEvent(_) => false,
                    BpmnMessageableElement::IntermediateEvent(inner) => {
                        let r = inner.read();
                        matches!(r.subkind, BpmnIntermediateEventKind::Throwing)
                            && matches!(r.kind, BpmnEventKind::Message | BpmnEventKind::Multiple)
                    }
                    BpmnMessageableElement::EndEvent(inner) => matches!(
                        inner.read().kind,
                        BpmnEventKind::Message | BpmnEventKind::Multiple
                    ),
                    BpmnMessageableElement::Pool(inner) => is_black_box(&inner.read()),
                };
                if !message_source_valid {
                    problems.push(ValidationProblem::Error {
                        uuid: *r.uuid,
                        text: format!("Invalid source element (valid options: Message/Multiple Throwing Intermediate/End Event, Message Send Activity, or a Black-Box Pool)"),
                    });
                }

                let message_target_valid = match &r.target {
                    BpmnMessageableElement::Task(inner) => {
                        matches!(inner.read().kind, BpmnTaskKind::Receive)
                    }
                    BpmnMessageableElement::Subprocess(_) | BpmnMessageableElement::EndEvent(_) => {
                        false
                    }
                    BpmnMessageableElement::StartEvent(inner) => matches!(
                        inner.read().kind,
                        BpmnEventKind::Message | BpmnEventKind::Multiple
                    ),
                    BpmnMessageableElement::IntermediateEvent(inner) => {
                        let r = inner.read();

                        matches!(r.subkind, BpmnIntermediateEventKind::Catching)
                            && matches!(r.kind, BpmnEventKind::Message | BpmnEventKind::Multiple)
                    }
                    BpmnMessageableElement::BoundaryIntermediateEvent(inner) => matches!(
                        inner.read().kind,
                        BpmnEventKind::Message | BpmnEventKind::Multiple
                    ),
                    BpmnMessageableElement::Pool(inner) => is_black_box(&inner.read()),
                };
                if !message_target_valid {
                    problems.push(ValidationProblem::Error {
                        uuid: *r.uuid,
                        text: format!("Invalid target element (valid options: Message/Multiple Start/Catching Intermediate/Boundary Event, Message Receive Activity, or a Black-Box Pool)"),
                    });
                }
            }
            BpmnElement::Association(inner) => {
                let r = inner.read();
                let is_valid = match (&r.source, &r.target) {
                    (
                        BpmnAssociableElement::Data(_),
                        BpmnAssociableElement::Task(_) | BpmnAssociableElement::Subprocess(_),
                    )
                    | (
                        BpmnAssociableElement::Task(_) | BpmnAssociableElement::Subprocess(_),
                        BpmnAssociableElement::Data(_),
                    ) => true,
                    (
                        BpmnAssociableElement::BoundaryIntermediateEvent(e),
                        BpmnAssociableElement::Task(_) | BpmnAssociableElement::Subprocess(_),
                    ) if e.read().kind == BpmnEventKind::Compensation => true,
                    _ => false,
                };
                if !is_valid {
                    problems.push(ValidationProblem::Error {
                        uuid: *r.uuid,
                        text: format!("An association must either connect a Data Object with an Activity (or vice versa), or a Compensation Boundary Event with its handler Activity"),
                    });
                }
            }
            _ => {}
        }
    }
    for e in &m.contained_elements {
        r_basic(&mut problems, &e.clone().to_element(), None);
    }

    #[derive(Default)]
    struct RelationalElementInfo {
        incoming_sequence_flows: usize,
        outgoing_sequence_flows: usize,
        outgoing_conditional_sequence_flows: usize,
        outgoing_default_sequence_flows: usize,
        incoming_compensations: usize,
        incoming_message_flows: usize,
        outgoing_message_flows: usize,
    }
    fn r_relational_collect(
        e: &BpmnElement,
        infos: &mut HashMap<ModelUuid, RelationalElementInfo>,
    ) {
        infos.entry(*e.uuid()).or_default();
        match e {
            BpmnElement::Task(inner) => {
                let r = inner.read();
                for e in &r.attached_events {
                    r_relational_collect(&e.clone().into(), infos);
                }
            }
            BpmnElement::Subprocess(inner) => {
                let r = inner.read();
                for e in &r.contained_elements {
                    r_relational_collect(&e.clone().to_element(), infos);
                }
                for e in &r.attached_events {
                    r_relational_collect(&e.clone().into(), infos);
                }
            }
            BpmnElement::StartEvent(_)
            | BpmnElement::IntermediateEvent(_)
            | BpmnElement::BoundaryIntermediateEvent(_)
            | BpmnElement::EndEvent(_)
            | BpmnElement::Gateway(_) => {}
            BpmnElement::Pool(inner) => {
                let r = inner.read();
                for e in &r.swimlanes {
                    r_relational_collect(&e.clone().into(), infos);
                }
            }
            BpmnElement::PoolSwimlane(inner) => {
                let r = inner.read();
                for e in &r.contained_elements {
                    r_relational_collect(&e.clone().to_element(), infos);
                }
            }
            BpmnElement::Data(_) => {}
            BpmnElement::SequenceEdge(inner) => {
                let r = inner.read();
                {
                    let source_entry = infos.entry(*r.source.uuid()).or_default();
                    source_entry.outgoing_sequence_flows += 1;
                    match r.kind {
                        BpmnSequenceEdgeKind::Normal => {}
                        BpmnSequenceEdgeKind::ConditionalBranch => {
                            source_entry.outgoing_conditional_sequence_flows += 1;
                        }
                        BpmnSequenceEdgeKind::DefaultBranch => {
                            source_entry.outgoing_default_sequence_flows += 1;
                        }
                    }
                }
                {
                    let target_entry = infos.entry(*r.target.uuid()).or_default();
                    target_entry.incoming_sequence_flows += 1;
                }
            }
            BpmnElement::MessageEdge(inner) => {
                let r = inner.read();
                {
                    let source_entry = infos.entry(*r.source.uuid()).or_default();
                    source_entry.outgoing_message_flows += 1;
                }
                {
                    let target_entry = infos.entry(*r.target.uuid()).or_default();
                    target_entry.incoming_message_flows += 1;
                }
            }
            BpmnElement::Association(inner) => {
                let r = inner.read();
                if matches!(
                    r.source,
                    BpmnAssociableElement::BoundaryIntermediateEvent(_)
                ) {
                    let target_entry = infos.entry(*r.target.uuid()).or_default();
                    target_entry.incoming_compensations += 1;
                }
            }
            BpmnElement::Annotation(_) => {}
        }
    }
    fn r_relational_check(
        problems: &mut Vec<ValidationProblem>,
        e: &BpmnElement,
        infos: &HashMap<ModelUuid, RelationalElementInfo>,
    ) {
        let uuid = *e.uuid();
        let info = infos.get(&uuid).unwrap();

        if info.outgoing_conditional_sequence_flows == 1 && info.outgoing_sequence_flows == 1 {
            problems.push(ValidationProblem::Error {
                uuid,
                text: format!("A Conditional Sequence Flow edge cannot be the only outgoing Sequence Flow edge"),
            });
        }
        if info.outgoing_default_sequence_flows > 1 {
            problems.push(ValidationProblem::Error {
                uuid,
                text: format!(
                    "An element may not have more than one outgoing Default Sequence Flow edge"
                ),
            });
        }

        match e {
            BpmnElement::Task(inner) => {
                let r = inner.read();
                if matches!(r.kind, BpmnTaskKind::Send) && info.outgoing_message_flows == 0 {
                    problems.push(ValidationProblem::Error {
                        uuid,
                        text: format!("Message Send Activity must have outgoing Message Flow edge"),
                    });
                }
                if matches!(r.kind, BpmnTaskKind::Receive) && info.incoming_message_flows == 0 {
                    problems.push(ValidationProblem::Error {
                        uuid,
                        text: format!(
                            "Message Receive Activity must have incoming Message Flow edge"
                        ),
                    });
                }

                if info.incoming_sequence_flows > 1 || info.outgoing_sequence_flows > 1 {
                    problems.push(ValidationProblem::Warning {
                        uuid,
                        text: format!("An Activity should have exactly 1 incoming and 1 outgoing sequence flow edge"),
                    });
                }

                for e in &r.attached_events {
                    r_relational_check(problems, &e.clone().into(), infos);
                }
            }
            BpmnElement::Subprocess(inner) => {
                let r = inner.read();
                for e in &r.contained_elements {
                    r_relational_check(problems, &e.clone().to_element(), infos);
                }
                for e in &r.attached_events {
                    r_relational_check(problems, &e.clone().into(), infos);
                }
            }
            BpmnElement::Pool(inner) => {
                let r = inner.read();
                for e in &r.swimlanes {
                    r_relational_check(problems, &e.clone().into(), infos);
                }
            }
            BpmnElement::PoolSwimlane(inner) => {
                let r = inner.read();
                for e in &r.contained_elements {
                    r_relational_check(problems, &e.clone().to_element(), infos);
                }
            }
            BpmnElement::StartEvent(inner) => {
                if matches!(inner.read().kind, BpmnEventKind::Message)
                    && info.incoming_message_flows == 0
                {
                    problems.push(ValidationProblem::Error {
                        uuid,
                        text: format!(
                            "Message Start Event must have an incoming Message Flow edge"
                        ),
                    });
                }
            }
            BpmnElement::IntermediateEvent(inner) => {
                let r = inner.read();
                if matches!(r.kind, BpmnEventKind::Message) {
                    if matches!(r.subkind, BpmnIntermediateEventKind::Throwing)
                        && info.outgoing_message_flows == 0
                    {
                        problems.push(ValidationProblem::Error {
                            uuid,
                            text: format!("Intermediate Message Throw Event must have an outgoing Message Flow edge"),
                        });
                    }
                    if matches!(r.subkind, BpmnIntermediateEventKind::Catching)
                        && info.incoming_message_flows == 0
                    {
                        problems.push(ValidationProblem::Error {
                            uuid,
                            text: format!("Intermediate Message Catch Event must have an incoming Message Flow edge"),
                        });
                    }
                }
            }
            BpmnElement::EndEvent(inner) => {
                if matches!(inner.read().kind, BpmnEventKind::Message)
                    && info.outgoing_message_flows == 0
                {
                    problems.push(ValidationProblem::Error {
                        uuid,
                        text: format!("Message End Event must have an outgoing Message Flow edge"),
                    });
                }
            }
            BpmnElement::BoundaryIntermediateEvent(inner) => {
                let r = inner.read();
                match r.kind {
                    BpmnEventKind::Compensation => {
                        if info.outgoing_sequence_flows != 0 {
                            problems.push(ValidationProblem::Error {
                                uuid,
                                text: format!("Compensation Boundary Event must not have any outgoing Message Flow edges (its handler should be connected via an association)"),
                            });
                        }
                    }
                    _ => {
                        if info.outgoing_sequence_flows == 0 {
                            problems.push(ValidationProblem::Error {
                                uuid,
                                text: format!("Non-Compensation Boundary Event must have at least one outgoing Message Flow edge (as per BPMN specification)"),
                            });
                        }
                        if info.outgoing_sequence_flows > 1 {
                            problems.push(ValidationProblem::Warning {
                                uuid,
                                text: format!("Non-Compensation Boundary Event must have exactly one outgoing Message Flow edge (as per BPMN Method & Style)"),
                            });
                        }
                    }
                }
            }
            BpmnElement::Gateway(inner) => {
                let r = inner.read();
                if info.incoming_sequence_flows <= 1 && info.outgoing_sequence_flows <= 1 {
                    problems.push(ValidationProblem::Error {
                        uuid,
                        text: format!("A Gateway must either split (have more than 1 outgoing sequence flow edge) or merge (have more than 1 incoming sequence flow edge)"),
                    });
                }
                if r.kind == BpmnGatewayKind::EventBased
                    && (info.incoming_sequence_flows != 1 || info.outgoing_sequence_flows <= 1)
                {
                    problems.push(ValidationProblem::Error {
                        uuid,
                        text: format!("An Event-Based Gateway must have exactly 1 incoming sequence flow edge and at least 2 outgoing sequence flow edges"),
                    });
                }
                if info.incoming_sequence_flows > 1 && info.outgoing_sequence_flows > 1 {
                    problems.push(ValidationProblem::Warning {
                        uuid,
                        text: format!("A Gateway should not be both converging (more than 1 incoming sequence flow edge) and diverging (more than 1 outgoing sequence flow edge)"),
                    });
                }
            }
            BpmnElement::Data(_)
            | BpmnElement::SequenceEdge(_)
            | BpmnElement::MessageEdge(_)
            | BpmnElement::Association(_)
            | BpmnElement::Annotation(_) => {}
        }
    }

    let mut infos = HashMap::new();
    for e in &m.contained_elements {
        r_relational_collect(&e.clone().to_element(), &mut infos);
    }
    for e in &m.contained_elements {
        r_relational_check(&mut problems, &e.clone().to_element(), &infos);
    }

    // If a process contains any pools, all other (non-connection) elements must be inside pools
    if m.contained_elements
        .iter()
        .any(|e| matches!(e, BpmnStandaloneElement::Pool(_)))
    {
        for e in &m.contained_elements {
            if matches!(
                e,
                BpmnStandaloneElement::Task(_)
                    | BpmnStandaloneElement::Subprocess(_)
                    | BpmnStandaloneElement::StartEvent(_)
                    | BpmnStandaloneElement::IntermediateEvent(_)
                    | BpmnStandaloneElement::EndEvent(_)
                    | BpmnStandaloneElement::Gateway(_)
            ) {
                problems.push(ValidationProblem::Error {
                    uuid: *e.uuid(),
                    text: format!(
                        "Element cannot be outside of a Pool (in a process containing Pools)"
                    ),
                });
            }
        }
    }

    fn check_process(
        problems: &mut Vec<ValidationProblem>,
        uuid: ModelUuid,
        contained_elements: &Vec<BpmnStandaloneElement>,
    ) {
        let mut has_start_event = false;
        let mut has_end_event = false;
        let mut has_activity = false;

        for e in contained_elements {
            match e {
                BpmnStandaloneElement::Task(_) | BpmnStandaloneElement::Subprocess(_) => {
                    has_activity = true;
                }
                BpmnStandaloneElement::StartEvent(_) => {
                    has_start_event = true;
                }
                BpmnStandaloneElement::EndEvent(_) => {
                    has_end_event = true;
                }
                BpmnStandaloneElement::Pool(inner) => {
                    let r = inner.read();
                    for sl in &r.swimlanes {
                        let r = sl.read();
                        for e in &r.contained_elements {
                            match e {
                                BpmnStandaloneElement::Task(_)
                                | BpmnStandaloneElement::Subprocess(_) => {
                                    has_activity = true;
                                }
                                BpmnStandaloneElement::StartEvent(_) => {
                                    has_start_event = true;
                                }
                                BpmnStandaloneElement::EndEvent(_) => {
                                    has_end_event = true;
                                }
                                BpmnStandaloneElement::IntermediateEvent(_)
                                | BpmnStandaloneElement::Pool(_)
                                | BpmnStandaloneElement::Gateway(_)
                                | BpmnStandaloneElement::Data(_)
                                | BpmnStandaloneElement::SequenceEdge(_)
                                | BpmnStandaloneElement::MessageEdge(_)
                                | BpmnStandaloneElement::Association(_)
                                | BpmnStandaloneElement::Annotation(_) => {}
                            }
                        }
                    }
                }
                BpmnStandaloneElement::IntermediateEvent(_)
                | BpmnStandaloneElement::Gateway(_)
                | BpmnStandaloneElement::Data(_)
                | BpmnStandaloneElement::SequenceEdge(_)
                | BpmnStandaloneElement::MessageEdge(_)
                | BpmnStandaloneElement::Association(_)
                | BpmnStandaloneElement::Annotation(_) => {}
            }
        }

        if has_start_event {
            fn r_relational_collect(
                e: &BpmnElement,
                search_pools: bool,
                infos: &mut HashMap<ModelUuid, RelationalElementInfo>,
            ) {
                infos.entry(*e.uuid()).or_default();
                match e {
                    BpmnElement::Pool(inner) if search_pools => {
                        let r = inner.read();
                        for e in &r.swimlanes {
                            r_relational_collect(&e.clone().into(), false, infos);
                        }
                    }
                    BpmnElement::PoolSwimlane(inner) => {
                        let r = inner.read();
                        for e in &r.contained_elements {
                            r_relational_collect(&e.clone().to_element(), search_pools, infos);
                        }
                    }
                    BpmnElement::SequenceEdge(inner) => {
                        let r = inner.read();
                        {
                            let source_entry = infos.entry(*r.source.uuid()).or_default();
                            source_entry.outgoing_sequence_flows += 1;
                        }
                        {
                            let target_entry = infos.entry(*r.target.uuid()).or_default();
                            target_entry.incoming_sequence_flows += 1;
                        }
                    }
                    BpmnElement::Association(inner) => {
                        let r = inner.read();
                        if matches!(
                            r.source,
                            BpmnAssociableElement::BoundaryIntermediateEvent(_)
                        ) {
                            let target_entry = infos.entry(*r.target.uuid()).or_default();
                            target_entry.incoming_compensations += 1;
                        }
                    }
                    _ => {}
                }
            }
            fn r_relational_check(
                problems: &mut Vec<ValidationProblem>,
                e: &BpmnElement,
                search_pools: bool,
                infos: &HashMap<ModelUuid, RelationalElementInfo>,
            ) {
                let uuid = *e.uuid();
                let info = infos.get(&uuid).unwrap();

                if e.as_sequence_noninitial().is_some()
                    && info.incoming_sequence_flows == 0
                    && info.incoming_compensations == 0
                {
                    problems.push(ValidationProblem::Error {
                        uuid,
                        text: format!("In presence of a Start Event, non-Initial Sequence Nodes must have an incoming Sequence Flow edge"),
                    });
                }
                if e.as_sequence_nonfinal().is_some() && info.outgoing_sequence_flows == 0 {
                    problems.push(ValidationProblem::Error {
                        uuid,
                        text: format!("In presence of a Start Event, non-Final Sequence Nodes must have an outgoing Sequence Flow edge"),
                    });
                }

                match e {
                    BpmnElement::Pool(inner) if search_pools => {
                        let r = inner.read();
                        for e in &r.swimlanes {
                            r_relational_check(problems, &e.clone().into(), false, infos);
                        }
                    }
                    BpmnElement::PoolSwimlane(inner) => {
                        let r = inner.read();
                        for e in &r.contained_elements {
                            r_relational_check(
                                problems,
                                &e.clone().to_element(),
                                search_pools,
                                infos,
                            );
                        }
                    }
                    _ => {}
                }
            }

            let mut infos = HashMap::new();
            for e in contained_elements {
                r_relational_collect(&e.clone().to_element(), true, &mut infos);
            }
            for e in contained_elements {
                r_relational_check(problems, &e.clone().to_element(), true, &infos);
            }
        }

        if !has_activity {
            problems.push(ValidationProblem::Error {
                uuid,
                text: format!("A process must contain at least one Activity"),
            });
        }
        if !has_start_event || !has_end_event {
            problems.push(ValidationProblem::Warning {
                uuid,
                text: format!("A process should contain at least one Start and End events"),
            });
        }
    }
    check_process(&mut problems, *m.uuid, &m.contained_elements);

    problems
}
