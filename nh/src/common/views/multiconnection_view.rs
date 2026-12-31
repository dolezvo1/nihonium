use eframe::egui;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::common::{
    canvas::{self, Highlight},
    controller::{
        ColorBundle, DeleteKind, Domain, ElementController, ElementControllerGen2,
        EventHandlingContext, EventHandlingStatus, GlobalDrawingContext, InputEvent,
        InsensitiveCommand, LabelProvider, PropertiesStatus, Queryable, SelectionStatus,
        SnapManager, TargettingStatus, View,
    },
    entity::{Entity, EntityUuid},
    eref::ERef,
    model::{BucketNoT, DiagramModel},
    project_serde::{NhContextDeserialize, NhContextSerialize},
    ufoption::UFOption,
    uuid::{ModelUuid, ViewUuid},
};

#[derive(Clone)]
pub struct ArrowData {
    pub line_type: canvas::LineType,
    pub arrowhead_type: canvas::ArrowheadType,
    pub multiplicity: Option<Arc<str>>,
    pub role: Option<Arc<str>>,
    pub reading: Option<Arc<str>>,
}

impl ArrowData {
    pub fn new_labelless(
        line_type: canvas::LineType,
        arrowhead_type: canvas::ArrowheadType,
    ) -> Self {
        Self {
            line_type,
            arrowhead_type,
            multiplicity: None,
            role: None,
            reading: None,
        }
    }
    pub fn without_text(&self) -> Self {
        Self {
            line_type: self.line_type,
            arrowhead_type: self.arrowhead_type,
            multiplicity: None,
            role: None,
            reading: None,
        }
    }
}

/// Initialize multiconnection points:
/// - detect a loop (by ViewUuid) and create left top loop
/// - detect container-contained relationship (by shape) and create "loop" on top
/// - otherwise use provided center_point
pub fn init_points(
    source_uuids: impl Iterator<Item = (ViewUuid, canvas::NhShape)> + Clone,
    target_uuids: impl Iterator<Item = (ViewUuid, canvas::NhShape)> + Clone,
    center_point: Option<(ViewUuid, egui::Pos2)>,
) -> (
    Vec<Vec<(ViewUuid, egui::Pos2)>>,
    Option<(ViewUuid, egui::Pos2)>,
    Vec<Vec<(ViewUuid, egui::Pos2)>>,
) {
    if let Some(loop_target) = source_uuids
        .clone()
        .find(|e1| target_uuids.clone().any(|e2| e1.0 == e2.0))
    {
        let bb = loop_target.1.bounding_box();
        let (min, quarter_size) = (bb.min, bb.size() / 4.0);

        (
            source_uuids
                .map(|e| {
                    if e.0 == loop_target.0 {
                        vec![
                            (e.0, egui::Pos2::ZERO),
                            (
                                ViewUuid::now_v7(),
                                min + egui::Vec2::new(quarter_size.x, -quarter_size.y),
                            ),
                        ]
                    } else {
                        vec![(e.0, egui::Pos2::ZERO)]
                    }
                })
                .collect(),
            Some((ViewUuid::now_v7(), min - quarter_size)),
            target_uuids
                .map(|e| {
                    if e.0 == loop_target.0 {
                        vec![
                            (e.0, egui::Pos2::ZERO),
                            (
                                ViewUuid::now_v7(),
                                min + egui::Vec2::new(-quarter_size.x, quarter_size.y),
                            ),
                        ]
                    } else {
                        vec![(e.0, egui::Pos2::ZERO)]
                    }
                })
                .collect(),
        )
    } else if let Some((source, target)) = source_uuids
        .clone()
        .flat_map(|e1| {
            target_uuids
                .clone()
                .find(|e2| {
                    e1.1.is_contained_within(e2.1.bounding_box())
                        || e2.1.is_contained_within(e1.1.bounding_box())
                })
                .map(|e2| (e1, e2))
        })
        .next()
    {
        const LOOP_SIZE: f32 = 25.0;
        let center_point = if source.1.is_contained_within(target.1.bounding_box()) {
            egui::Pos2::new(
                source.1.center().x + LOOP_SIZE,
                target.1.bounding_box().top() - LOOP_SIZE,
            )
        } else {
            egui::Pos2::new(
                target.1.center().x,
                source.1.bounding_box().top() - LOOP_SIZE,
            )
        };
        (
            source_uuids
                .map(|e| {
                    if e.0 == source.0 {
                        vec![
                            (e.0, egui::Pos2::ZERO),
                            (ViewUuid::now_v7(), center_point + (-LOOP_SIZE, 0.0).into()),
                        ]
                    } else {
                        vec![(e.0, egui::Pos2::ZERO)]
                    }
                })
                .collect(),
            Some((ViewUuid::now_v7(), center_point)),
            target_uuids
                .map(|e| vec![(e.0, egui::Pos2::ZERO)])
                .collect(),
        )
    } else {
        (
            source_uuids
                .map(|e| vec![(e.0, egui::Pos2::ZERO)])
                .collect(),
            center_point,
            target_uuids
                .map(|e| vec![(e.0, egui::Pos2::ZERO)])
                .collect(),
        )
    }
}

/// Specifies behavior on target move for loops
pub enum LoopTargetMoveBehavior {
    /// Never move vertices when only target is moved
    Never,
    /// Move all vertices if 1:1 relation loop
    OneToOneOnly,
    /// Move all vertices even on a M:N relation loop
    AnyToAny,
}

pub trait MulticonnectionAdapter<DomainT: Domain>:
    serde::Serialize + NhContextSerialize + NhContextDeserialize + Send + Sync
{
    fn model(&self) -> DomainT::CommonElementT;
    fn model_uuid(&self) -> Arc<ModelUuid>;

    fn primary_color(&self, _global_colors: &ColorBundle) -> egui::Color32 {
        egui::Color32::BLACK
    }
    fn detail_color(&self, _global_colors: &ColorBundle) -> egui::Color32 {
        egui::Color32::WHITE
    }

    fn draw_center_or_get_label(
        &self,
        _sources: &Vec<Ending<DomainT::CommonElementViewT>>,
        _targets: &Vec<Ending<DomainT::CommonElementViewT>>,
        _center: egui::Pos2,
        _highlight: canvas::Highlight,
        _q: &DomainT::QueryableT<'_>,
        _context: &GlobalDrawingContext,
        _settings: &DomainT::SettingsT,
        _canvas: &mut dyn canvas::NhCanvas,
        _tool: &Option<(egui::Pos2, &DomainT::ToolT)>,
    ) -> Result<(), Arc<str>> {
        Ok(())
    }
    fn arrow_data(&self) -> &HashMap<(bool, ModelUuid), ArrowData>;
    fn source_uuids(&self) -> &[ModelUuid];
    fn target_uuids(&self) -> &[ModelUuid];
    fn flip_multiconnection(&mut self) -> Result<(), ()> {
        Err(())
    }

    fn show_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &DomainT::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<
                DomainT::OrdinalMovementT,
                DomainT::AddCommandElementT,
                DomainT::PropChangeT,
            >,
        >,
    ) -> PropertiesStatus<DomainT>;
    fn loop_target_move_behavior(&self) -> LoopTargetMoveBehavior {
        LoopTargetMoveBehavior::OneToOneOnly
    }
    fn jettison_ending_data(
        &self,
        _view_uuid: &ViewUuid,
        _ending: (bool, ModelUuid),
    ) -> Vec<
        InsensitiveCommand<
            DomainT::OrdinalMovementT,
            DomainT::AddCommandElementT,
            DomainT::PropChangeT,
        >,
    > {
        Vec::new()
    }
    fn apply_change(
        &mut self,
        view_uuid: &ViewUuid,
        command: &InsensitiveCommand<
            DomainT::OrdinalMovementT,
            DomainT::AddCommandElementT,
            DomainT::PropChangeT,
        >,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<
                DomainT::OrdinalMovementT,
                DomainT::AddCommandElementT,
                DomainT::PropChangeT,
            >,
        >,
    );
    fn refresh_buffers(
        &mut self,
        sources: &Vec<Ending<DomainT::CommonElementViewT>>,
        targets: &Vec<Ending<DomainT::CommonElementViewT>>,
    );

    fn deep_copy_init(
        &self,
        new_uuid: ModelUuid,
        m: &mut HashMap<ModelUuid, DomainT::CommonElementT>,
    ) -> Self
    where
        Self: Sized;
    fn deep_copy_finish(&mut self, m: &HashMap<ModelUuid, DomainT::CommonElementT>);
}

pub const MULTICONNECTION_SOURCE_BUCKET: BucketNoT = 1;
pub const MULTICONNECTION_TARGET_BUCKET: BucketNoT = 2;
pub const MULTICONNECTION_VERTEX_BUCKET: BucketNoT = 3;

#[derive(Clone, Debug)]
pub struct VertexInformation {
    after: (bool, ViewUuid),
    id: ViewUuid,
    position: egui::Pos2,
}
#[derive(Clone, Copy, Debug)]
pub struct FlipMulticonnection {}

#[derive(
    Clone, serde::Serialize, nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize,
)]
pub struct Ending<T>
where
    T: serde::Serialize + NhContextSerialize + NhContextDeserialize + Clone,
{
    #[nh_context_serde(entity)]
    pub element: T,
    /// Note: The first point (i.e. nearest to given source/target view)
    /// must have the same ViewUuid as its respective view.
    pub points: Vec<(ViewUuid, egui::Pos2)>,
}

impl<T> Ending<T>
where
    T: serde::Serialize + NhContextSerialize + NhContextDeserialize + Clone,
{
    pub fn new(e: T) -> Self {
        Self::new_p(e, vec![(ViewUuid::now_v7(), egui::Pos2::ZERO)])
    }

    pub fn new_p(e: T, p: Vec<(ViewUuid, egui::Pos2)>) -> Self {
        Self {
            element: e,
            points: p,
        }
    }
}

#[derive(nh_derive::NhContextSerialize, nh_derive::NhContextDeserialize)]
#[nh_context_serde(is_entity)]
pub struct MulticonnectionView<DomainT: Domain, AdapterT: MulticonnectionAdapter<DomainT>> {
    uuid: Arc<ViewUuid>,
    #[nh_context_serde(entity)]
    adapter: AdapterT,

    #[nh_context_serde(entity)]
    sources: Vec<Ending<DomainT::CommonElementViewT>>,
    #[nh_context_serde(entity)]
    targets: Vec<Ending<DomainT::CommonElementViewT>>,

    #[nh_context_serde(skip_and_default)]
    dragged_vertex: Option<(ViewUuid, egui::Pos2)>,
    #[nh_context_serde(skip_and_default)]
    highlight: canvas::Highlight,
    #[nh_context_serde(skip_and_default)]
    selected_vertices: HashSet<ViewUuid>,
    center_point: UFOption<(ViewUuid, egui::Pos2)>,
}

impl<DomainT: Domain, AdapterT: MulticonnectionAdapter<DomainT>>
    MulticonnectionView<DomainT, AdapterT>
where
    DomainT::AddCommandElementT: From<VertexInformation> + TryInto<VertexInformation>,
    for<'a> &'a DomainT::PropChangeT: TryInto<FlipMulticonnection>,
{
    pub fn new(
        uuid: Arc<ViewUuid>,
        mut adapter: AdapterT,
        sources: Vec<Ending<DomainT::CommonElementViewT>>,
        targets: Vec<Ending<DomainT::CommonElementViewT>>,
        center_point: Option<(ViewUuid, egui::Pos2)>,
    ) -> ERef<Self> {
        adapter.refresh_buffers(&sources, &targets);

        ERef::new(Self {
            uuid,
            adapter,
            sources,
            targets,
            dragged_vertex: None,
            highlight: canvas::Highlight::NONE,
            selected_vertices: HashSet::new(),

            center_point: center_point.into(),
        })
    }

    const VERTEX_RADIUS: f32 = 5.0;
    fn all_vertices(&self) -> impl Iterator<Item = &(ViewUuid, egui::Pos2)> {
        self.center_point
            .as_ref()
            .into_iter()
            .chain(self.sources.iter().flat_map(|e| e.points.iter()))
            .chain(self.targets.iter().flat_map(|e| e.points.iter()))
    }
    fn owned_vertices(&self) -> impl Iterator<Item = &(ViewUuid, egui::Pos2)> {
        self.center_point
            .as_ref()
            .into_iter()
            .chain(self.sources.iter().flat_map(|e| e.points.iter().skip(1)))
            .chain(self.targets.iter().flat_map(|e| e.points.iter().skip(1)))
    }

    fn draw_multiconnection(
        &self,
        canvas: &mut dyn canvas::NhCanvas,
        central_point: (ViewUuid, egui::Pos2),
        arrow_data: &HashMap<(bool, ModelUuid), ArrowData>,
        primary_color: egui::Color32,
        detail_color: egui::Color32,
    ) {
        let sources = self.sources.iter().map(|e| {
            let ad = arrow_data
                .get(&(false, *e.element.model_uuid()))
                .ok_or(false);
            (e, ad)
        });
        let destinations = self.targets.iter().map(|e| {
            let ad = arrow_data.get(&(true, *e.element.model_uuid())).ok_or(true);
            (e, ad)
        });

        fn a<'a>(
            color: egui::Color32,
            central_point: (ViewUuid, egui::Pos2),
            points: &'a Vec<(ViewUuid, egui::Pos2)>,
            ad: &ArrowData,
        ) -> (
            canvas::ArrowheadType,
            canvas::Stroke,
            egui::Pos2,
            impl Iterator<Item = (ViewUuid, egui::Pos2)> + 'a,
        ) {
            let focal_point = points.first().unwrap();
            let path = std::iter::once((
                ViewUuid::nil(),
                ad.arrowhead_type
                    .get_intersect(focal_point.1, points.get(1).unwrap_or(&central_point).1),
            ))
            .chain(points.iter().skip(1).copied())
            .chain(std::iter::once(central_point));
            (
                ad.arrowhead_type,
                canvas::Stroke {
                    width: 1.0,
                    color,
                    line_type: ad.line_type,
                },
                focal_point.1,
                path,
            )
        }

        let endings: Vec<_> = sources
            .chain(destinations)
            .filter_map(|e| match e.1 {
                Ok(ad) => Some((e.0, ad)),
                Err(b) => {
                    canvas.draw_text(
                        central_point.1,
                        egui::Align2::CENTER_CENTER,
                        &format!(
                            "Error: cannot find {} view for {:?} in {:?}",
                            match b {
                                false => "source",
                                true => "destination",
                            },
                            e.0.element.model_uuid(),
                            *self.uuid,
                            // std::any::type_name::<Self>(),
                        ),
                        canvas::CLASS_MIDDLE_FONT_SIZE,
                        egui::Color32::RED,
                    );
                    None
                }
            })
            .map(|e| a(primary_color, central_point, &e.0.points, e.1))
            .collect();
        for (ah, ls, fp, iter) in endings {
            let mut iter_peekable = iter.peekable();
            let mut first = true;

            while let Some(u) = iter_peekable.next() {
                let v = if let Some(v) = iter_peekable.peek() {
                    *v
                } else {
                    break;
                };
                let (u, v, v_uuid) = (u.1, v.1, v.0);

                if first {
                    ah.draw_in(canvas, fp, v, (primary_color, detail_color), self.highlight);
                }

                canvas.draw_line([u, v], ls, self.highlight);

                // Draw drag handle in the middle of a segment
                if !central_point.0.is_nil() {
                    canvas.draw_ellipse_proximity(
                        (if first { fp } else { u } + v.to_vec2()) / 2.0,
                        egui::Vec2::new(1.0, 1.0),
                        egui::Color32::BLACK,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::MULTICONNECTION_HANDLE_PROXIMITY,
                        Highlight::NONE,
                    );
                }

                // Draw drag handle at the end of the segment
                if self.selected_vertices.contains(&v_uuid) {
                    canvas.draw_ellipse(
                        v,
                        egui::Vec2::new(1.0, 1.0),
                        egui::Color32::BLACK,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        Highlight::SELECTED,
                    );
                } else {
                    canvas.draw_ellipse_proximity(
                        v,
                        egui::Vec2::new(1.0, 1.0),
                        egui::Color32::BLACK,
                        canvas::Stroke::new_solid(1.0, egui::Color32::BLACK),
                        canvas::MULTICONNECTION_HANDLE_PROXIMITY,
                        Highlight::NONE,
                    );
                }

                first = false;
            }
        }
    }
}

impl<DomainT: Domain, AdapterT: MulticonnectionAdapter<DomainT>> Entity
    for MulticonnectionView<DomainT, AdapterT>
{
    fn tagged_uuid(&self) -> EntityUuid {
        (*self.uuid).into()
    }
}

impl<DomainT: Domain, AdapterT: MulticonnectionAdapter<DomainT>> View
    for MulticonnectionView<DomainT, AdapterT>
where
    DomainT::AddCommandElementT: From<VertexInformation> + TryInto<VertexInformation>,
    for<'a> &'a DomainT::PropChangeT: TryInto<FlipMulticonnection>,
{
    fn uuid(&self) -> Arc<ViewUuid> {
        self.uuid.clone()
    }
    fn model_uuid(&self) -> Arc<ModelUuid> {
        self.adapter.model_uuid()
    }
}

impl<DomainT: Domain, AdapterT: MulticonnectionAdapter<DomainT>>
    ElementController<DomainT::CommonElementT> for MulticonnectionView<DomainT, AdapterT>
where
    DomainT::AddCommandElementT: From<VertexInformation> + TryInto<VertexInformation>,
    for<'a> &'a DomainT::PropChangeT: TryInto<FlipMulticonnection>,
{
    fn model(&self) -> DomainT::CommonElementT {
        self.adapter.model()
    }

    fn min_shape(&self) -> canvas::NhShape {
        canvas::NhShape::Rect {
            inner: egui::Rect::NOTHING,
        }
    }
    fn bounding_box(&self) -> egui::Rect {
        let mut r = egui::Rect::NOTHING;

        for e in self.all_vertices() {
            let p = e.1;
            if r == egui::Rect::NOTHING {
                r = egui::Rect::from_min_max(p, p);
            }
            if !r.contains(p) {
                if p.x < r.min.x {
                    r.min.x = p.x;
                } else if p.x > r.max.x {
                    r.max.x = p.x;
                }
                if p.y < r.min.y {
                    r.min.y = p.y;
                } else if p.y > r.max.y {
                    r.max.y = p.y;
                }
            }
        }

        r
    }

    fn position(&self) -> egui::Pos2 {
        match &self.center_point {
            UFOption::Some(point) => point.1,
            UFOption::None => {
                (self.sources[0].points[0].1 + self.targets[0].points[0].1.to_vec2()) / 2.0
            }
        }
    }
}

impl<DomainT: Domain, AdapterT: MulticonnectionAdapter<DomainT>> ElementControllerGen2<DomainT>
    for MulticonnectionView<DomainT, AdapterT>
where
    DomainT::CommonElementViewT: From<ERef<MulticonnectionView<DomainT, AdapterT>>>,
    DomainT::AddCommandElementT: From<VertexInformation> + TryInto<VertexInformation>,
    for<'a> &'a DomainT::PropChangeT: TryInto<FlipMulticonnection>,
{
    fn show_properties(
        &mut self,
        gdc: &GlobalDrawingContext,
        q: &DomainT::QueryableT<'_>,
        ui: &mut egui::Ui,
        commands: &mut Vec<
            InsensitiveCommand<
                DomainT::OrdinalMovementT,
                DomainT::AddCommandElementT,
                DomainT::PropChangeT,
            >,
        >,
    ) -> PropertiesStatus<DomainT> {
        if !self.highlight.selected {
            return PropertiesStatus::NotShown;
        }

        fn display_endings_info<'a, DomainT: Domain>(
            q: &'a DomainT::QueryableT<'_>,
            lp: &'a LabelProvider,
            ui: &mut egui::Ui,
            commands: &mut Vec<
                InsensitiveCommand<
                    DomainT::OrdinalMovementT,
                    DomainT::AddCommandElementT,
                    DomainT::PropChangeT,
                >,
            >,
            models: &'a [ModelUuid],
            views: &'a [Ending<DomainT::CommonElementViewT>],
            self_uuid: ViewUuid,
            b: BucketNoT,
        ) {
            for model_uuid in models {
                let e = views
                    .iter()
                    .find(|e| *e.element.model_uuid() == *model_uuid);

                ui.horizontal(|ui| {
                    let l = ui.label(format!(
                        "{} {}",
                        if e.is_some() { "[x]" } else { "[ ]" },
                        &*lp.get(model_uuid)
                    ));

                    l.context_menu(|ui| {
                        if let Some(e) = e {
                            if ui
                                .add_enabled(views.len() > 1, egui::Button::new("Remove from view"))
                                .clicked()
                            {
                                commands.push(InsensitiveCommand::RemoveDependency {
                                    target: self_uuid,
                                    bucket: b,
                                    element: *e.element.uuid(),
                                    including_model: false,
                                });
                            }
                            if ui
                                .add_enabled(
                                    models.len() > 1,
                                    egui::Button::new("Remove from model"),
                                )
                                .clicked()
                            {
                                commands.push(InsensitiveCommand::RemoveDependency {
                                    target: self_uuid,
                                    bucket: b,
                                    element: *e.element.uuid(),
                                    including_model: true,
                                });
                            }
                        } else {
                            if ui.button("Add to view").clicked()
                                && let Some(v) = q.get_view_for(model_uuid)
                            {
                                commands.push(InsensitiveCommand::AddDependency {
                                    target: self_uuid,
                                    bucket: b,
                                    position: None,
                                    element: v.into(),
                                    into_model: false,
                                });
                            }
                            if ui
                                .add_enabled(
                                    models.len() > 1,
                                    egui::Button::new("Remove from model"),
                                )
                                .clicked()
                            {}
                        }
                    });
                });
            }
        }
        ui.label("Sources:");
        display_endings_info::<DomainT>(
            q,
            &gdc.model_labels,
            ui,
            commands,
            self.adapter.source_uuids(),
            &self.sources,
            *self.uuid,
            MULTICONNECTION_SOURCE_BUCKET,
        );
        ui.label("Targets:");
        display_endings_info::<DomainT>(
            q,
            &gdc.model_labels,
            ui,
            commands,
            self.adapter.target_uuids(),
            &self.targets,
            *self.uuid,
            MULTICONNECTION_TARGET_BUCKET,
        );

        self.adapter.show_properties(gdc, q, ui, commands)
    }

    fn draw_in(
        &mut self,
        q: &DomainT::QueryableT<'_>,
        gdc: &GlobalDrawingContext,
        settings: &DomainT::SettingsT,
        canvas: &mut dyn canvas::NhCanvas,
        tool: &Option<(egui::Pos2, &DomainT::ToolT)>,
    ) -> TargettingStatus {
        let center_point = if let UFOption::Some(center_point) = &self.center_point {
            center_point.1
        } else {
            self.sources[0]
                .element
                .min_shape()
                .nice_midpoint(&self.targets[0].element.min_shape())
        };

        for e in self.sources.iter_mut().chain(self.targets.iter_mut()) {
            let shape = e.element.min_shape();
            let next_point = e.points.get(1).map(|p| p.1).unwrap_or(center_point);
            let intersect = shape
                .orthogonal_intersect(next_point)
                .unwrap_or_else(|| shape.center_intersect(next_point));
            e.points[0].1 = intersect;
        }

        let ad = self.adapter.arrow_data();
        let central_point = match &self.center_point {
            UFOption::Some(point) => *point,
            UFOption::None => (
                ViewUuid::nil(),
                (self.sources[0].points[0].1 + self.targets[0].points[0].1.to_vec2()) / 2.0,
            ),
        };
        self.draw_multiconnection(
            canvas,
            central_point,
            ad,
            self.adapter.primary_color(&gdc.global_colors),
            self.adapter.detail_color(&gdc.global_colors),
        );

        match self.adapter.draw_center_or_get_label(
            &self.sources,
            &self.targets,
            central_point.1,
            self.highlight,
            q,
            gdc,
            settings,
            canvas,
            tool,
        ) {
            Ok(_) => {}
            Err(label) => {
                // TODO: Blur the line around center to make the mid label more readable?
                //       Alternatively labels could have an angle to fit it better.
                canvas.draw_text(
                    central_point.1,
                    egui::Align2::CENTER_CENTER,
                    &label,
                    canvas::CLASS_MIDDLE_FONT_SIZE,
                    egui::Color32::BLACK,
                );
            }
        }

        fn draw_arrow_data(
            canvas: &mut dyn canvas::NhCanvas,
            shape: canvas::NhShape,
            shape_intersect: egui::Pos2,
            next_point: egui::Pos2,
            data: &ArrowData,
        ) {
            fn draw_small_labels(
                canvas: &mut dyn canvas::NhCanvas,
                bounds: canvas::NhShape,
                pos: egui::Pos2,
                labels: [Option<&str>; 2],
            ) {
                let mut m = |e| {
                    canvas
                        .measure_text(
                            pos,
                            egui::Align2::CENTER_CENTER,
                            e,
                            canvas::CLASS_TOP_FONT_SIZE,
                        )
                        .size()
                };
                let sizes = [
                    labels[0].map(&mut m).unwrap_or(egui::Vec2::ZERO),
                    labels[1].map(&mut m).unwrap_or(egui::Vec2::ZERO),
                ];
                for p in bounds
                    .place_labels(pos, sizes, 10.0)
                    .iter()
                    .zip(labels.iter())
                {
                    if let Some(l) = p.1 {
                        canvas.draw_text(
                            *p.0,
                            egui::Align2::CENTER_CENTER,
                            l,
                            canvas::CLASS_TOP_FONT_SIZE,
                            egui::Color32::BLACK,
                        );
                    }
                }
            }
            draw_small_labels(
                canvas,
                shape,
                shape_intersect,
                [data.multiplicity.as_deref(), data.role.as_deref()],
            );

            fn draw_reading(
                canvas: &mut dyn canvas::NhCanvas,
                intersect: egui::Pos2,
                next: egui::Pos2,
                reading_text: &str,
            ) {
                const PADDING: f32 = 10.0;
                const TRIANGLE_LONGEST_SIDE: f32 = 10.0;
                const TRIANGLE_PERPENDICULAR: f32 = 7.0;
                let size = canvas
                    .measure_text(
                        intersect,
                        egui::Align2::CENTER_CENTER,
                        reading_text,
                        canvas::CLASS_TOP_FONT_SIZE,
                    )
                    .size();
                let mid = (intersect + next.to_vec2()) / 2.0;
                let (dx, dy) = (next.x - intersect.x, next.y - intersect.y);
                let angle = f32::atan2(dx, dy);
                let pos = mid
                    + egui::Vec2::new(
                        f32::cos(angle) * (size.x / 2.0 + PADDING),
                        -f32::sin(angle) * (size.y / 2.0 + PADDING),
                    );
                canvas.draw_text(
                    pos,
                    egui::Align2::CENTER_CENTER,
                    reading_text,
                    canvas::CLASS_TOP_FONT_SIZE,
                    egui::Color32::BLACK,
                );

                let points = if dx.abs() > dy.abs() {
                    let sign = if intersect.x < next.x {
                        -1.0 // "◀",
                    } else {
                        1.0 // "▶"
                    };
                    vec![
                        egui::Pos2::new(
                            pos.x + sign * size.x / 2.0 + sign * 2.0,
                            pos.y - TRIANGLE_LONGEST_SIDE / 2.0,
                        ),
                        egui::Pos2::new(
                            pos.x + sign * size.x / 2.0 + sign * (TRIANGLE_PERPENDICULAR + 2.0),
                            pos.y,
                        ),
                        egui::Pos2::new(
                            pos.x + sign * size.x / 2.0 + sign * 2.0,
                            pos.y + TRIANGLE_LONGEST_SIDE / 2.0,
                        ),
                    ]
                } else {
                    let sign = if intersect.y < next.y {
                        -1.0 // "⏶"
                    } else {
                        1.0 // "⏷"
                    };
                    vec![
                        egui::Pos2::new(
                            pos.x - TRIANGLE_LONGEST_SIDE / 2.0,
                            pos.y + sign * size.y / 2.0,
                        ),
                        egui::Pos2::new(
                            pos.x,
                            pos.y + sign * size.y / 2.0 + sign * TRIANGLE_PERPENDICULAR,
                        ),
                        egui::Pos2::new(
                            pos.x + TRIANGLE_LONGEST_SIDE / 2.0,
                            pos.y + sign * size.y / 2.0,
                        ),
                    ]
                };
                canvas.draw_polygon(
                    points,
                    egui::Color32::BLACK,
                    canvas::Stroke::NONE,
                    canvas::Highlight::NONE,
                );
            }
            if let Some(reading) = &data.reading {
                draw_reading(canvas, shape_intersect, next_point, reading);
            }
        }
        for (target, e) in self
            .sources
            .iter()
            .map(|e| (false, e))
            .chain(self.targets.iter().map(|e| (true, e)))
        {
            let Some(data) = ad.get(&(target, *e.element.model_uuid())) else {
                continue;
            };
            draw_arrow_data(
                canvas,
                e.element.min_shape(),
                e.points[0].1,
                e.points
                    .get(1)
                    .map(|e| e.1)
                    .unwrap_or_else(|| self.position()),
                data,
            );
        }

        TargettingStatus::NotDrawn
    }

    fn collect_allignment(&mut self, am: &mut SnapManager) {
        for p in self
            .center_point
            .as_ref()
            .into_iter()
            .chain(self.sources.iter().flat_map(|e| e.points.iter().skip(1)))
            .chain(self.targets.iter().flat_map(|e| e.points.iter().skip(1)))
        {
            am.add_shape(
                p.0,
                canvas::NhShape::Rect {
                    inner: egui::Rect::from_min_size(p.1, egui::Vec2::ZERO),
                },
            );
        }
    }
    fn handle_event(
        &mut self,
        event: InputEvent,
        ehc: &EventHandlingContext,
        _settings: &DomainT::SettingsT,
        q: &DomainT::QueryableT<'_>,
        _tool: &mut Option<DomainT::ToolT>,
        commands: &mut Vec<
            InsensitiveCommand<
                DomainT::OrdinalMovementT,
                DomainT::AddCommandElementT,
                DomainT::PropChangeT,
            >,
        >,
    ) -> EventHandlingStatus {
        let segment_distance_threshold = 3.0 / ehc.ui_scale;
        let is_over = |a: egui::Pos2, b: egui::Pos2| -> bool {
            a.distance(b) <= Self::VERTEX_RADIUS / ehc.ui_scale
        };

        fn dist_to_line_segment(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
            fn dist2(a: egui::Pos2, b: egui::Pos2) -> f32 {
                (a.x - b.x).powf(2.0) + (a.y - b.y).powf(2.0)
            }
            let l2 = dist2(a, b);
            let distance_squared = if l2 == 0.0 {
                dist2(p, a)
            } else {
                let t =
                    (((p.x - a.x) * (b.x - a.x) + (p.y - a.y) * (b.y - a.y)) / l2).clamp(0.0, 1.0);
                dist2(
                    p,
                    egui::Pos2::new(a.x + t * (b.x - a.x), a.y + t * (b.y - a.y)),
                )
            };
            distance_squared.sqrt()
        }

        match event {
            InputEvent::MouseDown(pos) => {
                // Either add a new node and drag it or mark existing node as dragged

                // Check whether over center point
                match self.center_point {
                    UFOption::Some((uuid, pos2)) if is_over(pos, pos2) => {
                        self.dragged_vertex = Some((uuid, pos));
                        return EventHandlingStatus::HandledByContainer;
                    }
                    UFOption::None if is_over(pos, self.position()) => {
                        self.dragged_vertex = Some((ViewUuid::now_v7(), pos));
                        commands.push(InsensitiveCommand::AddDependency {
                            target: *self.uuid,
                            bucket: MULTICONNECTION_VERTEX_BUCKET,
                            position: None,
                            element: VertexInformation {
                                after: (false, ViewUuid::nil()),
                                id: self.dragged_vertex.unwrap().0,
                                position: self.position(),
                            }
                            .into(),
                            into_model: false,
                        });

                        return EventHandlingStatus::HandledByContainer;
                    }
                    _ => {}
                }

                // Check whether over midpoint, if so add a new joint
                macro_rules! check_midpoints {
                    ($target:expr, $v:ident) => {
                        for e in &mut self.$v {
                            // Iterates over 2-windows
                            let mut iter = e
                                .points
                                .iter()
                                .map(|e| *e)
                                .chain(self.center_point.as_ref().cloned())
                                .peekable();
                            while let Some(u) = iter.next() {
                                let v = if let Some(v) = iter.peek() {
                                    *v
                                } else {
                                    break;
                                };

                                let midpoint = (u.1 + v.1.to_vec2()) / 2.0;
                                if is_over(pos, midpoint) {
                                    self.dragged_vertex = Some((ViewUuid::now_v7(), pos));
                                    commands.push(
                                        InsensitiveCommand::AddDependency {
                                            target: *self.uuid,
                                            bucket: MULTICONNECTION_VERTEX_BUCKET,
                                            position: None,
                                            element: VertexInformation {
                                                after: ($target, u.0),
                                                id: self.dragged_vertex.unwrap().0,
                                                position: pos,
                                            }
                                            .into(),
                                            into_model: false,
                                        }
                                        .into(),
                                    );

                                    return EventHandlingStatus::HandledByContainer;
                                }
                            }
                        }
                    };
                }
                check_midpoints!(false, sources);
                check_midpoints!(true, targets);

                // Check whether over a joint, if so drag it
                macro_rules! check_joints {
                    ($v:ident) => {
                        for e in &mut self.$v {
                            let stop_idx = e.points.len();
                            for joint in &mut e.points[1..stop_idx] {
                                if is_over(pos, joint.1) {
                                    self.dragged_vertex = Some((joint.0, pos));

                                    return EventHandlingStatus::HandledByContainer;
                                }
                            }
                        }
                    };
                }
                check_joints!(sources);
                check_joints!(targets);

                EventHandlingStatus::NotHandled
            }
            InputEvent::MouseUp(_) => {
                if self.dragged_vertex.take().is_some() {
                    EventHandlingStatus::HandledByElement
                } else {
                    EventHandlingStatus::NotHandled
                }
            }
            InputEvent::Click(pos) => {
                macro_rules! handle_vertex_click {
                    ($uuid:expr) => {
                        if !ehc.modifiers.command {
                            commands.push(
                                InsensitiveCommand::HighlightAll(false, Highlight::SELECTED).into(),
                            );
                            commands.push(
                                InsensitiveCommand::HighlightSpecific(
                                    std::iter::once(*$uuid).collect(),
                                    true,
                                    Highlight::SELECTED,
                                )
                                .into(),
                            );
                        } else {
                            commands.push(
                                InsensitiveCommand::HighlightSpecific(
                                    std::iter::once(*$uuid).collect(),
                                    !self.selected_vertices.contains($uuid),
                                    Highlight::SELECTED,
                                )
                                .into(),
                            );
                        }
                        return EventHandlingStatus::HandledByContainer;
                    };
                }

                if let Some((uuid, _)) = self.center_point.as_ref().filter(|e| is_over(pos, e.1)) {
                    handle_vertex_click!(uuid);
                }

                macro_rules! check_joints_click {
                    ($pos:expr, $v:ident) => {
                        for e in &self.$v {
                            let stop_idx = e.points.len();
                            for joint in &e.points[1..stop_idx] {
                                if is_over($pos, joint.1) {
                                    handle_vertex_click!(&joint.0);
                                }
                            }
                        }
                    };
                }

                check_joints_click!(pos, sources);
                check_joints_click!(pos, targets);

                // Check segments on paths
                macro_rules! check_path_segments {
                    ($v:ident) => {
                        let p = self.position();
                        for e in &self.$v {
                            // Iterates over 2-windows
                            let mut iter = e
                                .points
                                .iter()
                                .map(|e| e.1)
                                .chain(std::iter::once(p))
                                .peekable();
                            while let Some(u) = iter.next() {
                                let v = if let Some(v) = iter.peek() {
                                    *v
                                } else {
                                    break;
                                };

                                if dist_to_line_segment(pos, u, v) <= segment_distance_threshold {
                                    return EventHandlingStatus::HandledByElement;
                                }
                            }
                        }
                    };
                }
                check_path_segments!(sources);
                check_path_segments!(targets);

                EventHandlingStatus::NotHandled
            }
            InputEvent::Drag { delta, .. } => {
                let Some(dragged_vertex) = self.dragged_vertex else {
                    return EventHandlingStatus::NotHandled;
                };

                let translated_real_pos = dragged_vertex.1 + delta;
                self.dragged_vertex = Some((dragged_vertex.0, translated_real_pos));
                let translated_real_shape = canvas::NhShape::Rect {
                    inner: egui::Rect::from_pos(translated_real_pos),
                };
                let coerced_pos = if self.selected_vertices.contains(&dragged_vertex.0) {
                    ehc.snap_manager.coerce(translated_real_shape, |e| {
                        *e != dragged_vertex.0
                            && !ehc
                                .all_elements
                                .get(e)
                                .is_some_and(|e| *e != SelectionStatus::NotSelected)
                    })
                } else {
                    ehc.snap_manager
                        .coerce(translated_real_shape, |e| *e != dragged_vertex.0)
                };
                let coerced_delta = coerced_pos
                    - self
                        .owned_vertices()
                        .find(|e| e.0 == dragged_vertex.0)
                        .unwrap()
                        .1;

                if self.selected_vertices.contains(&dragged_vertex.0) {
                    commands.push(InsensitiveCommand::MovePositional(
                        q.selected_views(),
                        coerced_delta,
                    ));
                } else {
                    commands.push(InsensitiveCommand::MovePositional(
                        std::iter::once(dragged_vertex.0).collect(),
                        coerced_delta,
                    ));
                }

                EventHandlingStatus::HandledByContainer
            }
        }
    }

    fn apply_command(
        &mut self,
        diagram_model: &ERef<DomainT::DiagramModelT>,
        command: &InsensitiveCommand<
            DomainT::OrdinalMovementT,
            DomainT::AddCommandElementT,
            DomainT::PropChangeT,
        >,
        undo_accumulator: &mut Vec<
            InsensitiveCommand<
                DomainT::OrdinalMovementT,
                DomainT::AddCommandElementT,
                DomainT::PropChangeT,
            >,
        >,
        affected_models: &mut HashSet<ModelUuid>,
    ) {
        macro_rules! owned_vertices_mut {
            () => {
                self.center_point
                    .as_mut()
                    .into_iter()
                    .chain(
                        self.sources
                            .iter_mut()
                            .map(|e| e.points.iter_mut().skip(1))
                            .flatten(),
                    )
                    .chain(
                        self.targets
                            .iter_mut()
                            .map(|e| e.points.iter_mut().skip(1))
                            .flatten(),
                    )
            };
        }
        match command {
            InsensitiveCommand::HighlightAll(set, h) => {
                self.highlight = self.highlight.combine(*set, *h);
                if h.selected {
                    match set {
                        false => self.selected_vertices.clear(),
                        true => {
                            for p in owned_vertices_mut!() {
                                self.selected_vertices.insert(p.0);
                            }
                        }
                    }
                }
            }
            InsensitiveCommand::HighlightSpecific(uuids, set, h) => {
                if uuids.contains(&*self.uuid) {
                    self.highlight = self.highlight.combine(*set, *h);
                }
                if h.selected {
                    match set {
                        false => self.selected_vertices.retain(|e| !uuids.contains(e)),
                        true => {
                            for p in owned_vertices_mut!().filter(|e| uuids.contains(&e.0)) {
                                self.selected_vertices.insert(p.0);
                            }
                        }
                    }
                }
            }
            InsensitiveCommand::SelectByDrag(rect, retain) => {
                self.highlight.selected = (self.highlight.selected && *retain)
                    || self.all_vertices().find(|p| !rect.contains(p.1)).is_none();
            }
            InsensitiveCommand::MovePositional(uuids, delta) => {
                let already_moved_all = match self.adapter.loop_target_move_behavior() {
                    LoopTargetMoveBehavior::OneToOneOnly
                        if self.sources.len() == 1
                            && self.targets.len() == 1
                            && let Some(s) = self.sources.first().map(|e| *e.element.uuid())
                            && uuids.contains(&s)
                            && self.targets.first().is_some_and(|e| *e.element.uuid() == s) =>
                    {
                        for p in owned_vertices_mut!() {
                            p.1 += *delta;
                        }
                        true
                    }
                    LoopTargetMoveBehavior::AnyToAny => {
                        // TODO: implement moving of vertices on M:N multiconnection that involves a loop?
                        false
                    }
                    _ => false,
                };

                if !already_moved_all {
                    let move_all = uuids.contains(&*self.uuid);
                    for p in owned_vertices_mut!().filter(|e| move_all || uuids.contains(&e.0)) {
                        p.1 += *delta;
                        undo_accumulator.push(InsensitiveCommand::MovePositional(
                            std::iter::once(p.0).collect(),
                            -*delta,
                        ));
                    }
                }
            }
            InsensitiveCommand::MovePositionalAll(delta) => {
                // TODO: I'm not sure if this is technically correct, since there is no way to tell whether a loop target was moved
                for p in owned_vertices_mut!() {
                    p.1 += *delta;
                    undo_accumulator.push(InsensitiveCommand::MovePositional(
                        std::iter::once(p.0).collect(),
                        -*delta,
                    ));
                }
            }
            InsensitiveCommand::ResizeElementsBy(..)
            | InsensitiveCommand::ResizeElementTo(..)
            | InsensitiveCommand::ArrangeSpecificElements(..)
            | InsensitiveCommand::MoveOrdinal(..) => {}
            InsensitiveCommand::DeleteSpecificElements(uuids, _) => {
                let self_uuid = *self.uuid;

                // Handle endings
                let mut retain =
                    |b: BucketNoT, target: bool, e: &Ending<DomainT::CommonElementViewT>| {
                        if uuids.contains(&e.element.uuid()) {
                            undo_accumulator.extend(self.adapter.jettison_ending_data(
                                &self_uuid,
                                (target, *e.element.model_uuid()),
                            ));

                            let p0 = e.points.first().unwrap().0;
                            for p in e.points.iter().skip(1) {
                                undo_accumulator.push(InsensitiveCommand::AddDependency {
                                    target: self_uuid,
                                    bucket: MULTICONNECTION_VERTEX_BUCKET,
                                    position: None,
                                    element: VertexInformation {
                                        after: (target, p0),
                                        id: p.0,
                                        position: p.1,
                                    }
                                    .into(),
                                    into_model: false,
                                });
                            }

                            undo_accumulator.push(InsensitiveCommand::AddDependency {
                                target: self_uuid,
                                bucket: b,
                                position: None,
                                element: e.element.clone().into(),
                                into_model: false,
                            });

                            false
                        } else {
                            true
                        }
                    };
                self.sources
                    .retain(|e| retain(MULTICONNECTION_SOURCE_BUCKET, false, e));
                self.targets
                    .retain(|e| retain(MULTICONNECTION_TARGET_BUCKET, true, e));

                // Handle center
                if let Some(center_point) =
                    self.center_point.as_mut().filter(|e| uuids.contains(&e.0))
                {
                    undo_accumulator.push(InsensitiveCommand::AddDependency {
                        target: self_uuid,
                        bucket: MULTICONNECTION_VERTEX_BUCKET,
                        position: None,
                        element: VertexInformation {
                            after: (false, ViewUuid::nil()),
                            id: center_point.0,
                            position: center_point.1,
                        }
                        .into(),
                        into_model: false,
                    });

                    // Move any last point to the center
                    self.center_point = 'a: {
                        macro_rules! try_pop {
                            ($target:expr, $v:ident) => {
                                if let Some(e) = self.$v.iter_mut().find(|p| p.points.len() > 1) {
                                    let popped = e.points.pop().unwrap();
                                    undo_accumulator.push(InsensitiveCommand::AddDependency {
                                        target: self_uuid,
                                        bucket: MULTICONNECTION_VERTEX_BUCKET,
                                        position: None,
                                        element: VertexInformation {
                                            after: ($target, e.points.last().unwrap().0),
                                            id: popped.0,
                                            position: popped.1,
                                        }
                                        .into(),
                                        into_model: false,
                                    });
                                    break 'a UFOption::Some(popped);
                                }
                            };
                        }
                        try_pop!(false, sources);
                        try_pop!(true, targets);

                        None.into()
                    };
                }

                // Handle other vertices
                macro_rules! delete_vertices {
                    ($target:expr, $v:ident) => {
                        for e in self.$v.iter_mut() {
                            // 2-windows over vertices
                            let mut iter = e.points.iter().peekable();
                            while let Some(a) = iter.next() {
                                let Some(b) = iter.peek() else {
                                    break;
                                };
                                if uuids.contains(&b.0) {
                                    undo_accumulator.push(InsensitiveCommand::AddDependency {
                                        target: self_uuid,
                                        bucket: MULTICONNECTION_VERTEX_BUCKET,
                                        position: None,
                                        element: DomainT::AddCommandElementT::from(
                                            VertexInformation {
                                                after: ($target, a.0),
                                                id: b.0,
                                                position: b.1,
                                            },
                                        ),
                                        into_model: false,
                                    });
                                }
                            }

                            e.points.retain(|e| !uuids.contains(&e.0));
                        }
                    };
                }
                delete_vertices!(false, sources);
                delete_vertices!(true, targets);
            }
            InsensitiveCommand::AddDependency {
                target,
                bucket,
                position,
                element,
                into_model,
            } => {
                if *target == *self.uuid {
                    let model_uuid = *self.adapter.model_uuid();
                    // source/target
                    if let Ok(e) = TryInto::<DomainT::CommonElementViewT>::try_into(element.clone())
                    {
                        if *bucket == MULTICONNECTION_SOURCE_BUCKET
                            && (!into_model
                                || diagram_model
                                    .write()
                                    .insert_element_into(model_uuid, *bucket, *position, e.model())
                                    .is_ok())
                        {
                            let e_uuid = *e.uuid();
                            undo_accumulator.push(InsensitiveCommand::RemoveDependency {
                                target: *self.uuid,
                                bucket: *bucket,
                                element: e_uuid,
                                including_model: *into_model,
                            });

                            self.sources.push(Ending {
                                element: e,
                                points: vec![(e_uuid, egui::Pos2::ZERO)],
                            });

                            affected_models.insert(model_uuid);
                        } else if *bucket == MULTICONNECTION_TARGET_BUCKET
                            && (!into_model
                                || diagram_model
                                    .write()
                                    .insert_element_into(model_uuid, *bucket, *position, e.model())
                                    .is_ok())
                        {
                            let e_uuid = *e.uuid();
                            undo_accumulator.push(InsensitiveCommand::RemoveDependency {
                                target: *self.uuid,
                                bucket: *bucket,
                                element: e_uuid,
                                including_model: *into_model,
                            });

                            self.targets.push(Ending {
                                element: e,
                                points: vec![(e_uuid, egui::Pos2::ZERO)],
                            });

                            affected_models.insert(model_uuid);
                        }
                        self.adapter.refresh_buffers(&self.sources, &self.targets);
                    }
                    // vertex
                    if let Ok(VertexInformation {
                        after,
                        id,
                        position,
                    }) = element.clone().try_into()
                    {
                        if after.1.is_nil() {
                            self.center_point = UFOption::Some((id, position));

                            undo_accumulator.push(InsensitiveCommand::DeleteSpecificElements(
                                std::iter::once(id).collect(),
                                DeleteKind::DeleteView,
                            ));
                        } else {
                            macro_rules! insert_vertex {
                                ($v:ident, $b:expr) => {
                                    for e in self.$v.iter_mut() {
                                        for (idx2, p) in e.points.iter().enumerate() {
                                            if p.0 == after.1 {
                                                e.points.insert(idx2 + 1, (id, position));
                                                undo_accumulator.push(
                                                    InsensitiveCommand::DeleteSpecificElements(
                                                        std::iter::once(id).collect(),
                                                        DeleteKind::DeleteView,
                                                    ),
                                                );
                                                return;
                                            }
                                        }
                                    }
                                };
                            }
                            match after.0 {
                                false => insert_vertex!(sources, false),
                                true => insert_vertex!(targets, true),
                            }
                        }
                    }
                }
            }
            InsensitiveCommand::RemoveDependency {
                target,
                bucket,
                element,
                including_model,
            } => {
                if *target == *self.uuid {
                    let model_uuid = *self.adapter.model_uuid();
                    if *bucket == MULTICONNECTION_SOURCE_BUCKET && self.sources.len() > 1 {
                        self.sources.retain(|e| {
                            if *element == *e.element.uuid() {
                                let data = self.adapter.jettison_ending_data(
                                    &self.uuid,
                                    (false, *e.element.model_uuid()),
                                );

                                let position = if !including_model {
                                    None
                                } else if let Some((_, pos)) = diagram_model
                                    .write()
                                    .remove_element_from(model_uuid, &e.element.model_uuid())
                                {
                                    undo_accumulator.extend(data);
                                    Some(pos)
                                } else {
                                    return true;
                                };

                                let p0 = e.points.first().unwrap().0;
                                for p in e.points.iter().skip(1) {
                                    undo_accumulator.push(InsensitiveCommand::AddDependency {
                                        target: *self.uuid,
                                        bucket: MULTICONNECTION_VERTEX_BUCKET,
                                        position: None,
                                        element: VertexInformation {
                                            after: (false, p0),
                                            id: p.0,
                                            position: p.1,
                                        }
                                        .into(),
                                        into_model: false,
                                    });
                                }

                                undo_accumulator.push(InsensitiveCommand::AddDependency {
                                    target: *self.uuid,
                                    bucket: *bucket,
                                    position,
                                    element: e.element.clone().into(),
                                    into_model: *including_model,
                                });

                                false
                            } else {
                                true
                            }
                        });

                        affected_models.insert(model_uuid);
                    } else if *bucket == MULTICONNECTION_TARGET_BUCKET && self.targets.len() > 1 {
                        self.targets.retain(|e| {
                            if *element == *e.element.uuid() {
                                let data = self.adapter.jettison_ending_data(
                                    &self.uuid,
                                    (true, *e.element.model_uuid()),
                                );

                                let position = if !including_model {
                                    None
                                } else if let Some((_, pos)) = diagram_model
                                    .write()
                                    .remove_element_from(model_uuid, &e.element.model_uuid())
                                {
                                    undo_accumulator.extend(data);
                                    Some(pos)
                                } else {
                                    return true;
                                };

                                let p0 = e.points.first().unwrap().0;
                                for p in e.points.iter().skip(1) {
                                    undo_accumulator.push(InsensitiveCommand::AddDependency {
                                        target: *self.uuid,
                                        bucket: MULTICONNECTION_VERTEX_BUCKET,
                                        position: None,
                                        element: VertexInformation {
                                            after: (true, p0),
                                            id: p.0,
                                            position: p.1,
                                        }
                                        .into(),
                                        into_model: false,
                                    });
                                }

                                undo_accumulator.push(InsensitiveCommand::AddDependency {
                                    target: *self.uuid,
                                    bucket: *bucket,
                                    position,
                                    element: e.element.clone().into(),
                                    into_model: *including_model,
                                });

                                false
                            } else {
                                true
                            }
                        });

                        affected_models.insert(model_uuid);
                    }
                }
            }
            InsensitiveCommand::PropertyChange(uuids, property) => {
                if uuids.contains(&*self.uuid) {
                    if let Ok(FlipMulticonnection {}) = property.try_into()
                        && self.adapter.flip_multiconnection().is_ok()
                    {
                        undo_accumulator.push(InsensitiveCommand::PropertyChange(
                            std::iter::once(*self.uuid).collect(),
                            property.clone(),
                        ));
                        std::mem::swap(&mut self.sources, &mut self.targets);
                        self.adapter.refresh_buffers(&self.sources, &self.targets);
                    }
                    self.adapter
                        .apply_change(&self.uuid, command, undo_accumulator);
                    affected_models.insert(*self.adapter.model_uuid());
                }
            }
            InsensitiveCommand::Macro(..) => unreachable!(),
        }
    }
    fn refresh_buffers(&mut self) {
        self.adapter.refresh_buffers(&self.sources, &self.targets);
    }

    fn head_count(
        &mut self,
        _flattened_views: &mut HashMap<ViewUuid, (DomainT::CommonElementViewT, ViewUuid)>,
        flattened_views_status: &mut HashMap<ViewUuid, SelectionStatus>,
        flattened_represented_models: &mut HashMap<ModelUuid, ViewUuid>,
    ) {
        flattened_views_status.insert(*self.uuid, self.highlight.selected.into());
        flattened_represented_models.insert(*self.adapter.model_uuid(), *self.uuid);

        for e in self.owned_vertices() {
            flattened_views_status.insert(
                e.0,
                match self.selected_vertices.contains(&e.0) {
                    true => SelectionStatus::Selected,
                    false if self.highlight.selected => SelectionStatus::TransitivelySelected,
                    false => SelectionStatus::NotSelected,
                },
            );
        }
    }
    fn delete_when(&self, deleting: &HashSet<ViewUuid>) -> bool {
        self.sources
            .iter()
            .all(|e| deleting.contains(&*e.element.uuid()))
            || self
                .targets
                .iter()
                .all(|e| deleting.contains(&*e.element.uuid()))
    }

    fn deep_copy_clone(
        &self,
        uuid_present: &dyn Fn(&ViewUuid) -> bool,
        tlc: &mut HashMap<ViewUuid, DomainT::CommonElementViewT>,
        c: &mut HashMap<ViewUuid, DomainT::CommonElementViewT>,
        m: &mut HashMap<ModelUuid, DomainT::CommonElementT>,
    ) {
        let (view_uuid, model_uuid) = if uuid_present(&self.uuid) {
            (ViewUuid::now_v7(), ModelUuid::now_v7())
        } else {
            (*self.uuid, *self.model_uuid())
        };

        let mut f = |e: &Ending<DomainT::CommonElementViewT>| {
            Ending::new_p(
                e.element.clone(),
                e.points.iter().map(|e| (ViewUuid::now_v7(), e.1)).collect(),
            )
        };
        let sources = self.sources.iter().map(&mut f).collect();
        let targets = self.targets.iter().map(&mut f).collect();
        let center_point = if let UFOption::Some(e) = &self.center_point {
            UFOption::Some((ViewUuid::now_v7(), e.1))
        } else {
            UFOption::None
        };

        let cloneish = ERef::new(Self {
            uuid: view_uuid.into(),
            adapter: self.adapter.deep_copy_init(model_uuid, m),
            sources,
            targets,
            dragged_vertex: None,
            highlight: self.highlight,
            selected_vertices: self.selected_vertices.clone(),
            center_point,
        });
        tlc.insert(view_uuid, cloneish.clone().into());
        c.insert(*self.uuid, cloneish.clone().into());
    }

    fn deep_copy_relink(
        &mut self,
        c: &HashMap<ViewUuid, DomainT::CommonElementViewT>,
        m: &HashMap<ModelUuid, DomainT::CommonElementT>,
    ) {
        self.adapter.deep_copy_finish(m);

        for e in self.sources.iter_mut() {
            if let Some(s) = c.get(&e.element.uuid()) {
                e.element = s.clone();
            }
        }
        for e in self.targets.iter_mut() {
            if let Some(t) = c.get(&e.element.uuid()) {
                e.element = t.clone();
            }
        }
    }
}
