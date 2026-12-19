use eframe::egui;

use std::io::Write;
use std::ops::{BitAnd, BitOr};
use std::sync::{Arc, RwLock};

/// Shortest distance between a point and a line segment specified by two points
/// ```rust
/// let (a, b, c) = ((0, 0), (0, 1), (1, 0)).into();
/// assert_eq!(point_to_segment_distance(c, a, b), 1.0);
/// assert_eq!(point_to_segment_distance(a, b, c), 2.0.sqrt() / 2.0);
/// ```
fn point_to_segment_distance(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let apx = p.x - a.x;
    let apy = p.y - a.y;

    let ab_len2 = abx * abx + aby * aby;
    if ab_len2 == 0.0 {
        return p.distance(a);
    }

    fn dot(ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
        ax * bx + ay * by
    }

    let t = (dot(apx, apy, abx, aby) / ab_len2).clamp(0.0, 1.0);
    let proj = egui::Pos2 {
        x: a.x + t * abx,
        y: a.y + t * aby,
    };

    p.distance(proj)
}

pub fn nearest_point_on_rect_edge(rect: egui::Rect, p: egui::Pos2) -> egui::Pos2 {
    let x = p.x.clamp(rect.min.x, rect.max.x);
    let y = p.y.clamp(rect.min.y, rect.max.y);

    let candidates = [
        egui::pos2(x, rect.min.y),
        egui::pos2(x, rect.max.y),
        egui::pos2(rect.min.x, y),
        egui::pos2(rect.max.x, y),
    ];

    candidates
        .into_iter()
        .min_by(|a, b| (p - *a).length_sq().total_cmp(&(p - *b).length_sq()))
        .unwrap()
}

// find unique intersection between segments (s1a, s1b) and (s2a, s2b)
// based on https://stackoverflow.com/a/1968345
fn unique_segments_intersection(
    s1a: egui::Pos2,
    s1b: egui::Pos2,
    s2a: egui::Pos2,
    s2b: egui::Pos2,
) -> Option<egui::Pos2> {
    let (s1, s2) = (s1b - s1a, s2b - s2a);

    let s = (-s1.y * (s1a.x - s2a.x) + s1.x * (s1a.y - s2a.y)) / (-s2.x * s1.y + s1.x * s2.y);
    let t = (s2.x * (s1a.y - s2a.y) - s2.y * (s1a.x - s2a.x)) / (-s2.x * s1.y + s1.x * s2.y);

    if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
        Some(s1a + t * egui::Vec2::new(s1.x, s1.y))
    } else {
        None
    }
}

// rect intersection between segment from p to the center of rect
// based on https://stackoverflow.com/a/31254199 by TWiStErRob
fn segment_rect_point(p: egui::Pos2, rect: egui::Rect) -> Option<egui::Pos2> {
    if rect.contains(p) {
        return None;
    }
    let m = (rect.center().y - p.y) / (rect.center().x - p.x);
    if p.x <= rect.center().x {
        // check "left" side
        let min_xy = m * (rect.left() - p.x) + p.y;
        if rect.top() <= min_xy && min_xy <= rect.bottom() {
            return Some(egui::Pos2 {
                x: rect.left(),
                y: min_xy,
            });
        }
    }

    if p.x >= rect.center().x {
        // check "right" side
        let max_xy = m * (rect.right() - p.x) + p.y;
        if rect.top() <= max_xy && max_xy <= rect.bottom() {
            return Some(egui::Pos2 {
                x: rect.right(),
                y: max_xy,
            });
        }
    }

    if p.y <= rect.center().y {
        // check "top" side
        let min_yx = (rect.top() - p.y) / m + p.x;
        if rect.left() <= min_yx && min_yx <= rect.right() {
            return Some(egui::Pos2 {
                x: min_yx,
                y: rect.top(),
            });
        }
    }

    if p.y >= rect.center().y {
        // check "bottom" side
        let max_yx = (rect.bottom() - p.y) / m + p.x;
        if rect.left() <= max_yx && max_yx <= rect.right() {
            return Some(egui::Pos2 {
                x: max_yx,
                y: rect.bottom(),
            });
        }
    }

    None
}

// based on https://stackoverflow.com/a/25704033 by Danial Esmaeili
fn segment_ellipse_point(p: egui::Pos2, (center, radius): (egui::Pos2, egui::Vec2)) -> egui::Pos2 {
    if radius.x == 0.0 || radius.y == 0.0 {
        return center;
    }

    let theta = (center.y - p.y).atan2(center.x - p.x);
    let r = ((center.y - p.y).powf(2.0) + (center.x - p.x).powf(2.0)).sqrt()
        - ((radius.x * radius.y)
            / ((radius.y * theta.cos()).powf(2.0) + (radius.x * theta.sin()).powf(2.0)).sqrt());
    egui::Pos2::new(p.x + r * theta.cos(), p.y + r * theta.sin())
}

fn segment_rhombus_point(
    p: egui::Pos2,
    (center, radius): (egui::Pos2, egui::Vec2),
) -> Option<egui::Pos2> {
    if p.x <= center.x {
        let s1a = center - egui::Vec2::new(radius.x, 0.0);
        if p.y <= center.y {
            let s1b = center - egui::Vec2::new(0.0, radius.y);
            unique_segments_intersection(s1a, s1b, center, p)
        } else {
            let s1b = center + egui::Vec2::new(0.0, radius.y);
            unique_segments_intersection(s1a, s1b, center, p)
        }
    } else {
        let s1a = center + egui::Vec2::new(radius.x, 0.0);
        if p.y <= center.y {
            let s1b = center - egui::Vec2::new(0.0, radius.y);
            unique_segments_intersection(s1a, s1b, center, p)
        } else {
            let s1b = center + egui::Vec2::new(0.0, radius.y);
            unique_segments_intersection(s1a, s1b, center, p)
        }
    }
}

fn ellipse_orthogonal_intersection(
    point: egui::Pos2,
    (center, radius): (egui::Pos2, egui::Vec2),
) -> Option<egui::Pos2> {
    fn slv_px(px: f32, py: f32, cx: f32, cy: f32, rx: f32, ry: f32) -> f32 {
        let sqrt = ((1.0 - (py - cy).powf(2.0) / ry.powf(2.0)) * rx.powf(2.0)).sqrt();
        px.clamp(cx - sqrt, cx + sqrt)
    }

    if center.x - radius.x < point.x && point.x < center.x + radius.x {
        Some(egui::Pos2::new(
            point.x,
            slv_px(point.y, point.x, center.y, center.x, radius.y, radius.x),
        ))
    } else if center.y - radius.y < point.y && point.y < center.y + radius.y {
        Some(egui::Pos2::new(
            slv_px(point.x, point.y, center.x, center.y, radius.x, radius.y),
            point.y,
        ))
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum NHShape {
    Rect {
        inner: egui::Rect,
    },
    Ellipse {
        position: egui::Pos2,
        bounds_radius: egui::Vec2,
    },
    Rhombus {
        position: egui::Pos2,
        bounds_radius: egui::Vec2,
    },
}

impl NHShape {
    /// Returns copy of a shape translated by delta
    pub fn translate(&self, delta: egui::Vec2) -> Self {
        match self {
            NHShape::Rect { inner } => NHShape::Rect {
                inner: inner.translate(delta),
            },
            NHShape::Ellipse {
                position,
                bounds_radius,
            } => NHShape::Ellipse {
                position: *position + delta,
                bounds_radius: *bounds_radius,
            },
            NHShape::Rhombus {
                position,
                bounds_radius,
            } => NHShape::Rhombus {
                position: *position + delta,
                bounds_radius: *bounds_radius,
            },
        }
    }

    /// Returns the center point of the shape
    pub fn center(&self) -> egui::Pos2 {
        match &self {
            NHShape::Rect { inner } => inner.center(),
            NHShape::Ellipse { position, .. } | NHShape::Rhombus { position, .. } => *position,
        }
    }

    /// Returns the intersection of a segment from given point to shape's center and the shape's border
    pub fn center_intersect(&self, point: egui::Pos2) -> egui::Pos2 {
        match &self {
            NHShape::Rect { inner } => segment_rect_point(point, *inner).unwrap_or(point),
            NHShape::Ellipse {
                position,
                bounds_radius,
            } => segment_ellipse_point(point, (*position, *bounds_radius)),
            NHShape::Rhombus {
                position,
                bounds_radius,
            } => segment_rhombus_point(point, (*position, *bounds_radius)).unwrap_or(point),
        }
    }
    /// Returns a point of intersection between shape's border
    /// and orthogonal segment originating from given point,
    /// or None if the point is not orthogonally aligned
    pub fn orthogonal_intersect(&self, point: egui::Pos2) -> Option<egui::Pos2> {
        match &self {
            NHShape::Rect { inner } => match point {
                egui::Pos2 { x, y } if inner.left() < x && x < inner.right() => Some(egui::Pos2 {
                    x,
                    y: y.clamp(inner.top(), inner.bottom()),
                }),
                egui::Pos2 { x, y } if inner.top() < y && y < inner.bottom() => Some(egui::Pos2 {
                    x: x.clamp(inner.left(), inner.right()),
                    y,
                }),
                _ => None,
            },
            NHShape::Ellipse {
                position,
                bounds_radius,
            } => ellipse_orthogonal_intersection(point, (*position, *bounds_radius)),
            NHShape::Rhombus {
                position,
                bounds_radius,
            } => {
                let (left, right) = (position.x - bounds_radius.x, position.x + bounds_radius.x);
                let (top, bottom) = (position.y - bounds_radius.y, position.y + bounds_radius.y);
                match point {
                    egui::Pos2 { x, y } if left < x && x < right => {
                        let change_y = (position.x - x).abs() / bounds_radius.x * bounds_radius.y;
                        Some(egui::Pos2 {
                            x,
                            y: y.clamp(top + change_y, bottom - change_y),
                        })
                    }
                    egui::Pos2 { x, y } if top < y && y < bottom => {
                        let change_x = (position.y - y).abs() / bounds_radius.y * bounds_radius.x;
                        Some(egui::Pos2 {
                            x: x.clamp(left + change_x, right - change_x),
                            y,
                        })
                    }
                    _ => None,
                }
            }
        }
    }
    /// Returns smallest rectangle that contains given shape
    pub fn bounding_box(&self) -> egui::Rect {
        match self {
            NHShape::Rect { inner } => *inner,
            NHShape::Ellipse {
                position,
                bounds_radius,
            }
            | NHShape::Rhombus {
                position,
                bounds_radius,
            } => egui::Rect::from_center_size(*position, 2.0 * *bounds_radius),
        }
    }
    pub fn nice_midpoint(&self, other: &NHShape) -> egui::Pos2 {
        let (a, b) = (self.bounding_box(), other.bounding_box());

        if a.left() < b.right() && b.left() < a.right() {
            egui::Pos2::new(
                (a.left().clamp(b.left(), b.right()) + a.right().clamp(b.left(), b.right())) / 2.0,
                (a.bottom().min(b.bottom()) + a.top().max(b.top())) / 2.0,
            )
        } else if a.top() < b.bottom() && b.top() < a.bottom() {
            egui::Pos2::new(
                (a.right().min(b.right()) + a.left().max(b.left())) / 2.0,
                (a.top().clamp(b.top(), b.bottom()) + a.bottom().clamp(b.top(), b.bottom())) / 2.0,
            )
        } else {
            let ci_s = self.center_intersect(other.center());
            let ci_o = other.center_intersect(self.center()).to_vec2();
            (ci_s + ci_o) / 2.0
        }
    }
    /// Should return the smallest possible distance from given point to any point on the border
    pub fn border_distance(&self, point: egui::Pos2) -> f32 {
        match &self {
            NHShape::Rect { inner } => {
                if inner.contains(point) {
                    (point.x - inner.left())
                        .abs()
                        .min((point.x - inner.right()).abs())
                        .min((point.y - inner.top()).abs())
                        .min((point.y - inner.bottom()).abs())
                } else {
                    let clamped_point = egui::Pos2::new(
                        point.x.min(inner.right()).max(inner.left()),
                        point.y.min(inner.bottom()).max(inner.top()),
                    );
                    point.distance(clamped_point)
                }
            }
            // TODO: This is actually hard to do for ellipse, so just approximate it as a rhombus
            NHShape::Ellipse {
                position,
                bounds_radius,
            }
            | NHShape::Rhombus {
                position,
                bounds_radius,
            } => {
                let v0 = egui::Pos2 {
                    x: position.x + bounds_radius.x,
                    y: position.y,
                };
                let v1 = egui::Pos2 {
                    x: position.x,
                    y: position.y + bounds_radius.y,
                };
                let v2 = egui::Pos2 {
                    x: position.x - bounds_radius.x,
                    y: position.y,
                };
                let v3 = egui::Pos2 {
                    x: position.x,
                    y: position.y - bounds_radius.y,
                };

                [(v0, v1), (v1, v2), (v2, v3), (v3, v0)]
                    .iter()
                    .map(|&(a, b)| point_to_segment_distance(point, a, b))
                    .fold(f32::INFINITY, f32::min)
            }
        }
    }
    pub fn contains(&self, point: egui::Pos2) -> bool {
        match &self {
            NHShape::Rect { inner } => inner.contains(point),
            NHShape::Ellipse {
                position,
                bounds_radius,
            } => {
                let d = (point.x - position.x).powf(2.0) / (bounds_radius.x).powf(2.0)
                    + (point.y - position.y).powf(2.0) / (bounds_radius.y).powf(2.0);
                d <= 1.0
            }
            NHShape::Rhombus {
                position,
                bounds_radius,
            } => {
                let d = (point.x - position.x).abs() / bounds_radius.x
                    + (point.y - position.y).abs() / bounds_radius.y;
                d <= 1.0
            }
        }
    }
    pub fn is_contained_within(&self, rect: egui::Rect) -> bool {
        match &self {
            NHShape::Rect { inner } => rect.contains_rect(*inner),
            NHShape::Ellipse {
                position,
                bounds_radius,
            }
            | NHShape::Rhombus {
                position,
                bounds_radius,
            } => rect.contains_rect(egui::Rect::from_center_size(
                *position,
                2.0 * *bounds_radius,
            )),
        }
    }

    pub fn guidelines_anchors(&self) -> Vec<(egui::Pos2, egui::Align)> {
        match self {
            NHShape::Rect { inner } => vec![
                (inner.min, egui::Align::Min),
                (inner.center(), egui::Align::Center),
                (inner.max, egui::Align::Max),
            ],
            NHShape::Ellipse {
                position,
                bounds_radius,
            }
            | NHShape::Rhombus {
                position,
                bounds_radius,
            } => vec![
                (*position - *bounds_radius, egui::Align::Min),
                (*position, egui::Align::Center),
                (*position + *bounds_radius, egui::Align::Max),
            ],
        }
    }

    pub fn place_labels(
        &self,
        around: egui::Pos2,
        sizes: [egui::Vec2; 2],
        padding: f32,
    ) -> [egui::Pos2; 2] {
        let [x0, x1, y0, y1] = match self {
            NHShape::Rect { inner } => {
                let [x0, x1] = if around.x <= inner.left() {
                    [
                        around.x - sizes[0].x / 2.0 - padding,
                        around.x - sizes[1].x / 2.0 - padding,
                    ]
                } else if around.x >= inner.right() {
                    [
                        around.x + sizes[0].x / 2.0 + padding,
                        around.x + sizes[1].x / 2.0 + padding,
                    ]
                } else {
                    [
                        around.x - sizes[0].x / 2.0 - padding,
                        around.x + sizes[1].x / 2.0 + padding,
                    ]
                };
                let [y0, y1] = if around.y <= inner.top() {
                    [
                        around.y - sizes[0].y / 2.0 - padding,
                        around.y - sizes[1].y / 2.0 - padding,
                    ]
                } else if around.y >= inner.bottom() {
                    [
                        around.y + sizes[0].y / 2.0 + padding,
                        around.y + sizes[1].y / 2.0 + padding,
                    ]
                } else {
                    [
                        around.y - sizes[0].y / 2.0 - padding,
                        around.y + sizes[1].y / 2.0 + padding,
                    ]
                };
                [x0, x1, y0, y1]
            }
            NHShape::Ellipse { position, .. } | NHShape::Rhombus { position, .. } => {
                // TODO: doesn't actually generate two unique positions, but close enough
                let [x0, x1] = if around.x < position.x {
                    [
                        around.x - sizes[0].x / 2.0 - padding,
                        around.x - sizes[1].x / 2.0 - padding,
                    ]
                } else {
                    [
                        around.x + sizes[0].x / 2.0 + padding,
                        around.x + sizes[1].x / 2.0 + padding,
                    ]
                };
                let [y0, y1] = if around.y < position.y {
                    [
                        around.y - sizes[0].y / 2.0 - padding,
                        around.y - sizes[1].y / 2.0 - padding,
                    ]
                } else {
                    [
                        around.y + sizes[0].y / 2.0 + padding,
                        around.y + sizes[1].y / 2.0 + padding,
                    ]
                };
                [x0, x1, y0, y1]
            }
        };

        [egui::Pos2::new(x0, y0), egui::Pos2::new(x1, y1)]
    }
}

/// roughly speaking, "empty" means white, "full" means black
#[derive(Copy, Clone, PartialEq, Debug, Default)]
pub enum ArrowheadType {
    #[default]
    None,
    HalfOpenTriangle,
    OpenTriangle,
    EmptyTriangle,
    EmptyTriangleWith(char),
    FullTriangle,
    EmptyRhombus,
    FullRhombus,
    EmptyCircleSmall,
    FullCircleSmall,
    FullTriangleSmall,
}

fn atan2(a: egui::Pos2, b: egui::Pos2) -> f32 {
    (b.y - a.y).atan2(b.x - a.x)
}

const ARROWHEAD_SIDE_LENGTH: f32 = 15.0;
const ARROWHEAD_INNER_ANGLE: f32 = 35.0;
const ARROWHEAD_SMALL_SIDE_LENGTH: f32 = 10.0;

impl ArrowheadType {
    /// Get intersection of the line between focal_point and other point
    /// and the arrowhead directed from other point toward focal_point
    pub fn get_intersect(&self, focal_point: egui::Pos2, other: egui::Pos2) -> egui::Pos2 {
        match self {
            ArrowheadType::None | ArrowheadType::HalfOpenTriangle | ArrowheadType::OpenTriangle => {
                focal_point
            }
            ArrowheadType::EmptyTriangle
            | ArrowheadType::EmptyTriangleWith(..)
            | ArrowheadType::FullTriangle
            | ArrowheadType::EmptyRhombus
            | ArrowheadType::FullRhombus => {
                let outward_angle = atan2(focal_point, other);
                let [p1, p2] = [-ARROWHEAD_INNER_ANGLE, ARROWHEAD_INNER_ANGLE]
                    .map(|e| e * std::f32::consts::PI / 180.0 + outward_angle)
                    .map(|a| {
                        focal_point + egui::Vec2::new(a.cos(), a.sin()) * ARROWHEAD_SIDE_LENGTH
                    });
                let p3 = p2 + (p1 - focal_point);

                if *self == ArrowheadType::EmptyRhombus || *self == ArrowheadType::FullRhombus {
                    p3
                } else {
                    (p3 + focal_point.to_vec2()) / 2.0
                }
            }
            ArrowheadType::EmptyCircleSmall | ArrowheadType::FullCircleSmall => {
                let outward_angle = atan2(focal_point, other);
                focal_point
                    + egui::Vec2::new(outward_angle.cos(), outward_angle.sin())
                        * ARROWHEAD_SMALL_SIDE_LENGTH
            }
            ArrowheadType::FullTriangleSmall => {
                let outward_angle = atan2(focal_point, other);
                let [p1, p2] = [-ARROWHEAD_INNER_ANGLE, ARROWHEAD_INNER_ANGLE]
                    .map(|e| e * std::f32::consts::PI / 180.0 + outward_angle)
                    .map(|a| {
                        focal_point
                            + egui::Vec2::new(a.cos(), a.sin()) * ARROWHEAD_SMALL_SIDE_LENGTH
                    });
                let p3 = p2 + (p1 - focal_point);
                (p3 + focal_point.to_vec2()) / 2.0
            }
        }
    }

    pub fn draw_in(
        &self,
        canvas: &mut (impl NHCanvas + ?Sized),
        focal_point: egui::Pos2,
        other: egui::Pos2,
        (primary_color, secondary_color): (egui::Color32, egui::Color32),
        highlight: Highlight,
    ) {
        let outward_angle = atan2(focal_point, other);
        let [p1, p2] = [-ARROWHEAD_INNER_ANGLE, ARROWHEAD_INNER_ANGLE]
            .map(|e| e.to_radians() + outward_angle)
            .map(|a| focal_point + egui::Vec2::new(a.cos(), a.sin()) * ARROWHEAD_SIDE_LENGTH);
        match self {
            ArrowheadType::None => {}
            ArrowheadType::HalfOpenTriangle | ArrowheadType::OpenTriangle => {
                if *self == ArrowheadType::OpenTriangle {
                    canvas.draw_line(
                        [focal_point, p1],
                        Stroke::new_solid(1.0, primary_color),
                        highlight,
                    );
                }
                canvas.draw_line(
                    [focal_point, p2],
                    Stroke::new_solid(1.0, primary_color),
                    highlight,
                );
            }
            ArrowheadType::EmptyTriangle
            | ArrowheadType::EmptyTriangleWith(..)
            | ArrowheadType::FullTriangle => {
                canvas.draw_polygon(
                    vec![focal_point, p1, p2],
                    match self {
                        ArrowheadType::EmptyTriangle | ArrowheadType::EmptyTriangleWith(..) => {
                            secondary_color
                        }
                        ArrowheadType::FullTriangle => primary_color,
                        _ => unreachable!(),
                    },
                    Stroke::new_solid(1.0, primary_color),
                    highlight,
                );
                if let ArrowheadType::EmptyTriangleWith(c) = self {
                    let char_pos = focal_point
                        + egui::Vec2::new(outward_angle.cos(), outward_angle.sin())
                            * ARROWHEAD_SIDE_LENGTH
                            / 2.0;
                    canvas.draw_text(
                        char_pos,
                        egui::Align2::CENTER_CENTER,
                        &c.to_string(),
                        10.0,
                        primary_color,
                    );
                }
            }
            ArrowheadType::EmptyRhombus | ArrowheadType::FullRhombus => {
                let p3 = p2 + (p1 - focal_point);
                canvas.draw_polygon(
                    vec![focal_point, p1, p3, p2],
                    if *self == ArrowheadType::EmptyRhombus {
                        secondary_color
                    } else {
                        primary_color
                    },
                    Stroke::new_solid(1.0, primary_color),
                    highlight,
                );
            }
            ArrowheadType::EmptyCircleSmall | ArrowheadType::FullCircleSmall => {
                let radius = ARROWHEAD_SMALL_SIDE_LENGTH / 2.0;
                let center = focal_point
                    + egui::Vec2::new(outward_angle.cos(), outward_angle.sin()) * radius;
                canvas.draw_ellipse(
                    center,
                    egui::Vec2::splat(radius),
                    if *self == ArrowheadType::EmptyCircleSmall {
                        secondary_color
                    } else {
                        primary_color
                    },
                    Stroke::new_solid(1.0, primary_color),
                    highlight,
                );
            }
            ArrowheadType::FullTriangleSmall => {
                let [p1, p2] = [-ARROWHEAD_INNER_ANGLE, ARROWHEAD_INNER_ANGLE]
                    .map(|e| e.to_radians() + outward_angle)
                    .map(|a| {
                        focal_point
                            + egui::Vec2::new(a.cos(), a.sin()) * ARROWHEAD_SMALL_SIDE_LENGTH
                    });
                canvas.draw_polygon(
                    vec![focal_point, p1, p2],
                    primary_color,
                    Stroke::new_solid(1.0, primary_color),
                    highlight,
                );
            }
        }
    }
}

#[derive(Copy, Clone, PartialEq, Debug)]
pub enum NHIcon {
    ArrowUpLeft,
    ArrowUp,
    ArrowUpRight,
    ArrowLeft,
    ArrowRight,
    ArrowDownLeft,
    ArrowDown,
    ArrowDownRight,
    Move,
}

impl NHIcon {
    pub fn draw(
        &self,
        canvas: &mut dyn NHCanvas,
        position: egui::Pos2,
        size: f32,
        color: egui::Color32,
    ) {
        match self {
            NHIcon::ArrowUpLeft
            | NHIcon::ArrowUp
            | NHIcon::ArrowUpRight
            | NHIcon::ArrowLeft
            | NHIcon::ArrowRight
            | NHIcon::ArrowDownLeft
            | NHIcon::ArrowDown
            | NHIcon::ArrowDownRight => {
                let (source, target) = match self {
                    NHIcon::ArrowUp => (
                        position + egui::Vec2::new(0.0, size / 2.0),
                        position + egui::Vec2::new(0.0, -size / 2.0),
                    ),
                    NHIcon::ArrowDown => (
                        position + egui::Vec2::new(0.0, -size / 2.0),
                        position + egui::Vec2::new(0.0, size / 2.0),
                    ),
                    NHIcon::ArrowLeft => (
                        position + egui::Vec2::new(size / 2.0, 0.0),
                        position + egui::Vec2::new(-size / 2.0, 0.0),
                    ),
                    NHIcon::ArrowRight => (
                        position + egui::Vec2::new(-size / 2.0, 0.0),
                        position + egui::Vec2::new(size / 2.0, 0.0),
                    ),
                    NHIcon::ArrowUpLeft => (
                        position + egui::Vec2::new(size / 2.0, size / 2.0),
                        position + egui::Vec2::new(-size / 2.0, -size / 2.0),
                    ),
                    NHIcon::ArrowDownRight => (
                        position + egui::Vec2::new(-size / 2.0, -size / 2.0),
                        position + egui::Vec2::new(size / 2.0, size / 2.0),
                    ),
                    NHIcon::ArrowUpRight => (
                        position + egui::Vec2::new(-size / 2.0, size / 2.0),
                        position + egui::Vec2::new(size / 2.0, -size / 2.0),
                    ),
                    NHIcon::ArrowDownLeft => (
                        position + egui::Vec2::new(size / 2.0, -size / 2.0),
                        position + egui::Vec2::new(-size / 2.0, size / 2.0),
                    ),
                    _ => unreachable!(),
                };

                canvas.draw_line(
                    [source, target],
                    Stroke::new_solid(1.0, color),
                    Highlight::NONE,
                );
                let outward_angle = atan2(target, source);
                let [p1, p2] = [-ARROWHEAD_INNER_ANGLE, ARROWHEAD_INNER_ANGLE]
                    .map(|e| e * std::f32::consts::PI / 180.0 + outward_angle)
                    .map(|a| target + egui::Vec2::new(a.cos(), a.sin()) * size / 2.0);
                canvas.draw_line([target, p1], Stroke::new_solid(1.0, color), Highlight::NONE);
                canvas.draw_line([target, p2], Stroke::new_solid(1.0, color), Highlight::NONE);
            }

            NHIcon::Move => {
                canvas.draw_line(
                    [
                        position - egui::Vec2::new(0.0, size / 2.0),
                        position + egui::Vec2::new(0.0, size / 2.0),
                    ],
                    Stroke::new_solid(1.0, color),
                    Highlight::NONE,
                );
                canvas.draw_line(
                    [
                        position - egui::Vec2::new(size / 2.0, 0.0),
                        position + egui::Vec2::new(size / 2.0, 0.0),
                    ],
                    Stroke::new_solid(1.0, color),
                    Highlight::NONE,
                );

                for (target, deg_angle) in [
                    (position - egui::Vec2::new(0.0, size / 2.0), 90.0),
                    (position + egui::Vec2::new(0.0, size / 2.0), 270.0),
                    (position - egui::Vec2::new(size / 2.0, 0.0), 0.0),
                    (position + egui::Vec2::new(size / 2.0, 0.0), 180.0),
                ] {
                    let [p1, p2] = [-ARROWHEAD_INNER_ANGLE, ARROWHEAD_INNER_ANGLE]
                        .map(|e| (deg_angle + e) * std::f32::consts::PI / 180.0)
                        .map(|a| target + egui::Vec2::new(a.cos(), a.sin()) * size / 6.0);
                    canvas.draw_line([target, p1], Stroke::new_solid(1.0, color), Highlight::NONE);
                    canvas.draw_line([target, p2], Stroke::new_solid(1.0, color), Highlight::NONE);
                }
            }
        }
    }
}

// TODO: double, squiggly
#[derive(Clone, Copy, PartialEq, Default)]
pub enum LineType {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub color: egui::Color32,
    pub line_type: LineType,
}

impl Stroke {
    pub const NONE: Self = Self {
        width: 0.0,
        color: egui::Color32::TRANSPARENT,
        line_type: LineType::Solid,
    };

    pub fn new_solid(width: f32, color: egui::Color32) -> Self {
        Self {
            width,
            color,
            line_type: LineType::Solid,
        }
    }

    pub fn new_dashed(width: f32, color: egui::Color32) -> Self {
        Self {
            width,
            color,
            line_type: LineType::Dashed,
        }
    }

    pub fn new_dotted(width: f32, color: egui::Color32) -> Self {
        Self {
            width,
            color,
            line_type: LineType::Dotted,
        }
    }
}

impl From<Stroke> for egui::Stroke {
    fn from(value: Stroke) -> egui::Stroke {
        egui::Stroke {
            width: value.width,
            color: value.color,
        }
    }
}

#[derive(
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Hash,
    Debug,
    derive_more::Not,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Highlight {
    pub selected: bool, // "blue"
    pub valid: bool,    // "green"
    pub invalid: bool,  // "red"
    pub warning: bool,  // "yellow"
}

impl Highlight {
    pub const NONE: Self = Self {
        selected: false,
        valid: false,
        invalid: false,
        warning: false,
    };
    pub const ALL: Self = Self {
        selected: true,
        valid: true,
        invalid: true,
        warning: true,
    };
    pub const SELECTED: Self = Self {
        selected: true,
        ..Highlight::NONE
    };
    pub const INVALID: Self = Self {
        invalid: true,
        ..Highlight::NONE
    };
    pub const WARNING: Self = Self {
        warning: true,
        ..Highlight::NONE
    };
    pub const fn from_selected(selected: bool) -> Self {
        Self {
            selected,
            valid: false,
            invalid: false,
            warning: false,
        }
    }

    pub fn count(&self) -> u8 {
        (if self.selected { 1 } else { 0 })
            + (if self.valid { 1 } else { 0 })
            + (if self.invalid { 1 } else { 0 })
            + (if self.warning { 1 } else { 0 })
    }
    pub fn combine(&self, set: bool, other: Self) -> Self {
        if set { self | other } else { self & !other }
    }
}

impl BitOr<Highlight> for &Highlight {
    type Output = Highlight;

    fn bitor(self, rhs: Highlight) -> Self::Output {
        Highlight {
            selected: self.selected | rhs.selected,
            valid: self.valid | rhs.valid,
            invalid: self.invalid | rhs.invalid,
            warning: self.warning | rhs.warning,
        }
    }
}

impl BitAnd<Highlight> for &Highlight {
    type Output = Highlight;

    fn bitand(self, rhs: Highlight) -> Self::Output {
        Highlight {
            selected: self.selected & rhs.selected,
            valid: self.valid & rhs.valid,
            invalid: self.invalid & rhs.invalid,
            warning: self.warning & rhs.warning,
        }
    }
}

pub const COMMENT_INDICATOR: &[egui::Pos2] = &[
    egui::Pos2::new(0.0, 0.0),
    egui::Pos2::new(8.0, 0.0),
    egui::Pos2::new(8.0, 4.0),
    egui::Pos2::new(5.0, 4.0),
    egui::Pos2::new(7.0, 6.0),
    egui::Pos2::new(3.0, 4.0),
    egui::Pos2::new(0.0, 4.0),
];

pub const CLASS_TOP_FONT_SIZE: f32 = 12.0;
pub const CLASS_MIDDLE_FONT_SIZE: f32 = 15.0;
pub const CLASS_BOTTOM_FONT_SIZE: f32 = 12.0;
pub const CLASS_ITEM_FONT_SIZE: f32 = 10.0;

#[derive(Clone)]
pub struct ImageData {
    pub texture_handle: Arc<RwLock<Option<(egui::epaint::TextureHandle, bool)>>>,
    pub uri: std::borrow::Cow<'static, str>,
    pub bytes: egui::load::Bytes,
}

#[derive(Clone, PartialEq, Debug)]
pub enum HeaderLocation {
    Horizontal,
    Vertical,
}

pub const MULTICONNECTION_HANDLE_PROXIMITY: f32 = 20.0;
pub trait NHCanvas {
    // These functions are must haves
    /// None if not interactive
    fn ui_scale(&self) -> Option<f32>;

    fn draw_line(&mut self, points: [egui::Pos2; 2], stroke: Stroke, highlight: Highlight);
    fn draw_rectangle(
        &mut self,
        rect: egui::Rect,
        corner_radius: egui::CornerRadius,
        color: egui::Color32,
        stroke: Stroke,
        highlight: Highlight,
    );
    fn draw_ellipse(
        &mut self,
        position: egui::Pos2,
        radius: egui::Vec2,
        color: egui::Color32,
        stroke: Stroke,
        highlight: Highlight,
    );
    fn draw_ellipse_proximity(
        &mut self,
        _position: egui::Pos2,
        _radius: egui::Vec2,
        _color: egui::Color32,
        _stroke: Stroke,
        _max_distance: f32,
        _highlight: Highlight,
    ) {
    }
    fn draw_polygon(
        &mut self,
        vertices: Vec<egui::Pos2>,
        color: egui::Color32,
        stroke: Stroke,
        highlight: Highlight,
    );

    fn measure_text(
        &mut self,
        position: egui::Pos2,
        anchor: egui::Align2,
        text: &str,
        font_size: f32,
    ) -> egui::Rect;
    fn draw_text(
        &mut self,
        position: egui::Pos2,
        anchor: egui::Align2,
        text: &str,
        font_size: f32,
        text_color: egui::Color32,
    );
    fn draw_image(&mut self, rect: egui::Rect, image: &ImageData);

    fn open_header(
        &mut self,
        _text: &str,
        _location: HeaderLocation,
        _object_rect: egui::Rect,
        _cell: Option<(egui::Color32, egui::Color32)>,
    ) {
    }
    fn close_header(&mut self, _location: HeaderLocation, _object_rect: egui::Rect) {}
    fn max_headers(&self) -> Option<(u8, u8)> {
        None
    }
}
pub trait InitiableNHCanvas: NHCanvas {
    fn clear(&mut self, color: egui::Color32);
    fn draw_gridlines(
        &mut self,
        vertical: Option<(f32, egui::Color32)>,
        horizontal: Option<(f32, egui::Color32)>,
    );
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum HeaderMode {
    Compact,
    Expanding(u8),
}

impl HeaderMode {
    pub fn as_str(&self) -> &str {
        match self {
            HeaderMode::Compact => "Compact",
            HeaderMode::Expanding(0) => "Off",
            HeaderMode::Expanding(_) => "Full",
        }
    }

    fn rows(&self) -> u8 {
        match self {
            HeaderMode::Compact => 1,
            HeaderMode::Expanding(rows) => *rows,
        }
    }
}

pub struct UiCanvas {
    highlight_colors: [egui::Color32; 4],

    top_header_painter: egui::Painter,
    left_header_painter: egui::Painter,
    main_area_painter: egui::Painter,

    canvas: egui::Rect,
    camera_offset: egui::Pos2,
    camera_scale: f32,
    /// ui_scale.is_some() <=> canvas is interactive
    ui_scale: Option<f32>,
    cursor: Option<egui::Pos2>,
    highlight_filter: Highlight,

    horizontal_header: HeaderMode,
    vertical_header: HeaderMode,
    current_horizontal_header_row: u8,
    current_vertical_header_row: u8,
    max_horizontal_header_rows: u8,
    max_vertical_header_rows: u8,
}

impl UiCanvas {
    const HEADER_TEXT_SIZE: f32 = CLASS_MIDDLE_FONT_SIZE;
    const HEADER_SIZE: f32 = CLASS_MIDDLE_FONT_SIZE + 2.0;
    const HEADER_BACKGROUND: egui::Color32 = egui::Color32::LIGHT_GRAY;
    pub const HEADER_CELL_BACKGROUND: egui::Color32 = egui::Color32::from_rgb(190, 190, 190);

    pub fn new(
        main_area_painter: egui::Painter,
        canvas: egui::Rect,
        camera_offset: egui::Pos2,
        camera_scale: f32,
        ui_scale: Option<f32>,
        cursor: Option<egui::Pos2>,
        highlight_filter: Highlight,
        (horizontal_header, vertical_header): (HeaderMode, HeaderMode),
    ) -> Self {
        let horizontal_header_rows = horizontal_header.rows();
        let vertical_header_rows = vertical_header.rows();
        let (top_clip_rect, left_clip_rect, remainder) = {
            let mut remainder = canvas;
            let top_clip = {
                let r = egui::Rect::from_min_size(
                    remainder.min,
                    egui::Vec2::new(
                        remainder.width(),
                        horizontal_header_rows as f32 * Self::HEADER_SIZE,
                    ),
                );
                remainder.min.y += horizontal_header_rows as f32 * Self::HEADER_SIZE;
                r
            };
            let left_clip = {
                let r = egui::Rect::from_min_size(
                    remainder.min,
                    egui::Vec2::new(
                        vertical_header_rows as f32 * Self::HEADER_SIZE,
                        remainder.height(),
                    ),
                );
                remainder.min.x += vertical_header_rows as f32 * Self::HEADER_SIZE;
                r
            };
            (top_clip, left_clip, remainder)
        };
        let top_header_painter = main_area_painter.with_clip_rect(top_clip_rect);
        let left_header_painter = main_area_painter.with_clip_rect(left_clip_rect);
        let main_area_painter = main_area_painter.with_clip_rect(remainder);
        top_header_painter.rect(
            top_clip_rect,
            egui::CornerRadius::ZERO,
            Self::HEADER_BACKGROUND,
            egui::Stroke::new(1.0_f32, egui::Color32::BLACK),
            egui::StrokeKind::Middle,
        );
        left_header_painter.rect(
            left_clip_rect,
            egui::CornerRadius::ZERO,
            Self::HEADER_BACKGROUND,
            egui::Stroke::new(1.0_f32, egui::Color32::BLACK),
            egui::StrokeKind::Middle,
        );

        Self {
            highlight_colors: [
                egui::Color32::BLUE,
                egui::Color32::GREEN,
                egui::Color32::RED,
                egui::Color32::ORANGE,
            ],
            top_header_painter,
            left_header_painter,
            main_area_painter,
            canvas,
            camera_offset,
            camera_scale,
            ui_scale,
            cursor,
            highlight_filter,

            horizontal_header,
            vertical_header,
            current_horizontal_header_row: 0,
            current_vertical_header_row: 0,
            max_horizontal_header_rows: 0,
            max_vertical_header_rows: 0,
        }
    }

    fn sc_tr(&self, pos: egui::Pos2) -> egui::Pos2 {
        (pos * self.camera_scale) + self.canvas.min.to_vec2() + self.camera_offset.to_vec2()
    }

    fn filtered_stroke(&self, stroke: Stroke, h: Highlight) -> Stroke {
        let h = &h & self.highlight_filter;
        if h.count() == 0 {
            stroke
        } else {
            Stroke::new_solid(
                2.0 * stroke.width,
                match h {
                    Highlight { selected, .. } if selected => self.highlight_colors[0],
                    Highlight { valid, .. } if valid => self.highlight_colors[1],
                    Highlight { invalid, .. } if invalid => self.highlight_colors[2],
                    Highlight { warning, .. } if warning => self.highlight_colors[3],
                    _ => unreachable!(),
                },
            )
        }
    }
}

impl NHCanvas for UiCanvas {
    fn ui_scale(&self) -> Option<f32> {
        self.ui_scale.map(|e| self.camera_scale / e)
    }

    fn draw_line(&mut self, points: [egui::Pos2; 2], stroke: Stroke, highlight: Highlight) {
        let offset = self.canvas.min.to_vec2() + self.camera_offset.to_vec2();
        let (p1, p2) = (
            points[0] * self.camera_scale + offset,
            points[1] * self.camera_scale + offset,
        );

        let stroke = self.filtered_stroke(stroke, highlight);

        match stroke.line_type {
            LineType::Solid => {
                self.main_area_painter
                    .line_segment([p1, p2], egui::Stroke::from(stroke));
            }
            LineType::Dashed => {
                self.main_area_painter
                    .add(eframe::epaint::Shape::dashed_line(
                        &[p1, p2],
                        egui::Stroke::from(stroke),
                        10.0,
                        10.0,
                    ));
            }
            LineType::Dotted => {
                self.main_area_painter
                    .add(eframe::epaint::Shape::dotted_line(
                        &[p1, p2],
                        stroke.color,
                        4.0,
                        stroke.width * 0.5,
                    ));
            }
        }
    }

    fn draw_rectangle(
        &mut self,
        rect: egui::Rect,
        corner_radius: egui::CornerRadius,
        color: egui::Color32,
        stroke: Stroke,
        highlight: Highlight,
    ) {
        let stroke = self.filtered_stroke(stroke, highlight);
        let rect = if rect == egui::Rect::EVERYTHING {
            egui::Rect::EVERYTHING
        } else {
            (rect * self.camera_scale)
                .translate(self.canvas.min.to_vec2() + self.camera_offset.to_vec2())
        };
        if !self.canvas.intersects(rect) {
            return;
        }

        self.main_area_painter
            .add(egui::Shape::rect_filled(rect, corner_radius, color));

        match stroke.line_type {
            LineType::Solid => {
                self.main_area_painter.add(egui::Shape::rect_stroke(
                    rect,
                    corner_radius,
                    stroke,
                    egui::StrokeKind::Middle,
                ));
            }
            LineType::Dashed | LineType::Dotted => {
                let nw = f32::from(corner_radius.nw);
                let ne = f32::from(corner_radius.ne);
                let sw = f32::from(corner_radius.sw);
                let se = f32::from(corner_radius.se);

                let mut scale: f32 = 1.0;
                for (available, sum) in [
                    (rect.width(), nw + ne),
                    (rect.width(), sw + se),
                    (rect.height(), nw + sw),
                    (rect.height(), ne + se),
                ] {
                    if sum > 0.0 {
                        scale = scale.min(available / sum);
                    }
                }
                scale = scale.clamp(0.0, 1.0);

                let corners = egui::CornerRadius {
                    nw: (nw * scale).floor() as u8,
                    ne: (ne * scale).floor() as u8,
                    sw: (sw * scale).floor() as u8,
                    se: (se * scale).floor() as u8,
                };

                let corner_arcs = [
                    (
                        egui::pos2(
                            rect.min.x + f32::from(corners.nw),
                            rect.min.y + f32::from(corners.nw),
                        ),
                        f32::from(corners.nw),
                        std::f32::consts::PI,
                    ),
                    (
                        egui::pos2(
                            rect.max.x - f32::from(corners.ne),
                            rect.min.y + f32::from(corners.ne),
                        ),
                        f32::from(corners.ne),
                        1.5 * std::f32::consts::PI,
                    ),
                    (
                        egui::pos2(
                            rect.max.x - f32::from(corners.se),
                            rect.max.y - f32::from(corners.se),
                        ),
                        f32::from(corners.se),
                        0.0,
                    ),
                    (
                        egui::pos2(
                            rect.min.x + f32::from(corners.sw),
                            rect.max.y - f32::from(corners.sw),
                        ),
                        f32::from(corners.sw),
                        0.5 * std::f32::consts::PI,
                    ),
                ];

                const SAMPLES_PER_CORNER: usize = 8;
                let mut points = Vec::with_capacity(4 * (SAMPLES_PER_CORNER + 1) + 1);

                for (center, radius, start_angle) in corner_arcs {
                    for i in 0..=SAMPLES_PER_CORNER {
                        let t = i as f32 / SAMPLES_PER_CORNER as f32;
                        let angle = start_angle + t * std::f32::consts::FRAC_PI_2;
                        points
                            .push(center + egui::vec2(radius * angle.cos(), radius * angle.sin()));
                    }
                }
                points.push(points[0]);

                let outline = match stroke.line_type {
                    LineType::Solid => unreachable!(),
                    LineType::Dashed => egui::Shape::dashed_line(&points, stroke, 10.0, 10.0),
                    LineType::Dotted => {
                        egui::Shape::dotted_line(&points, stroke.color, 10.0, stroke.width * 0.5)
                    }
                };

                self.main_area_painter.extend(outline);
            }
        }
    }

    fn draw_ellipse(
        &mut self,
        position: egui::Pos2,
        radius: egui::Vec2,
        color: egui::Color32,
        stroke: Stroke,
        highlight: Highlight,
    ) {
        let position = self.sc_tr(position);
        let radius = radius * self.camera_scale;
        let stroke = self.filtered_stroke(stroke, highlight);

        self.main_area_painter
            .add(egui::Shape::ellipse_filled(position, radius, color));

        match stroke.line_type {
            LineType::Solid => {
                self.main_area_painter.add(egui::Shape::ellipse_stroke(
                    position,
                    radius,
                    egui::Stroke {
                        width: stroke.width,
                        color: stroke.color,
                    },
                ));
            }
            LineType::Dashed | LineType::Dotted => {
                const SEGMENTS: u32 = 128;
                let points: Vec<_> = (0..=SEGMENTS)
                    .map(|i| {
                        let angle = std::f32::consts::TAU * i as f32 / SEGMENTS as f32;
                        position + egui::Vec2::new(radius.x * angle.cos(), radius.y * angle.sin())
                    })
                    .collect();

                let outline = match stroke.line_type {
                    LineType::Solid => unreachable!(),
                    LineType::Dashed => egui::Shape::dashed_line(&points, stroke, 10.0, 10.0),
                    LineType::Dotted => {
                        egui::Shape::dotted_line(&points, stroke.color, 10.0, stroke.width * 0.5)
                    }
                };

                self.main_area_painter.extend(outline);
            }
        }
    }

    fn draw_ellipse_proximity(
        &mut self,
        position: egui::Pos2,
        radius: egui::Vec2,
        color: egui::Color32,
        stroke: Stroke,
        max_distance: f32,
        highlight: Highlight,
    ) {
        if self
            .cursor
            .filter(|e| e.distance(position) <= max_distance)
            .is_some()
        {
            self.draw_ellipse(position, radius, color, stroke, highlight);
        }
    }

    fn draw_polygon(
        &mut self,
        vertices: Vec<egui::Pos2>,
        color: egui::Color32,
        stroke: Stroke,
        highlight: Highlight,
    ) {
        let stroke = self.filtered_stroke(stroke, highlight);
        let vertices = vertices.into_iter().map(|p| self.sc_tr(p)).collect();
        self.main_area_painter.add(egui::Shape::convex_polygon(
            vertices,
            color,
            egui::Stroke::from(stroke),
        ));
    }

    fn measure_text(
        &mut self,
        position: egui::Pos2,
        anchor: egui::Align2,
        text: &str,
        font_size: f32,
    ) -> egui::Rect {
        self.main_area_painter
            .text(
                self.sc_tr(position),
                anchor,
                text,
                egui::FontId::proportional(font_size * self.camera_scale),
                egui::Color32::TRANSPARENT,
            )
            .translate(-self.canvas.min.to_vec2() - self.camera_offset.to_vec2())
            / self.camera_scale
    }
    fn draw_text(
        &mut self,
        position: egui::Pos2,
        anchor: egui::Align2,
        text: &str,
        font_size: f32,
        text_color: egui::Color32,
    ) {
        if font_size * self.camera_scale >= 4.0 {
            self.main_area_painter.text(
                self.sc_tr(position),
                anchor,
                text,
                egui::FontId::proportional(font_size * self.camera_scale),
                text_color,
            );
        } else {
            macro_rules! to_width {
                ($x:expr) => {
                    $x * font_size / 2.2
                };
            }
            let total_lines = text.lines().count();
            let max_line_len = text.lines().map(|e| e.len()).max().unwrap_or(0);
            let mut left_top_pos = egui::Pos2::new(
                position.x
                    - match anchor.x() {
                        egui::Align::Min => 0.0,
                        egui::Align::Center => to_width!(max_line_len as f32) / 2.0,
                        egui::Align::Max => to_width!(max_line_len as f32),
                    },
                position.y
                    - match anchor.y() {
                        egui::Align::Min => 0.0,
                        egui::Align::Center => total_lines as f32 * font_size / 2.0,
                        egui::Align::Max => total_lines as f32 * font_size,
                    },
            );
            for l in text.lines() {
                let line_size = egui::Vec2::new(font_size * l.len() as f32 / 2.2, font_size);
                self.draw_rectangle(
                    egui::Rect::from_min_size(left_top_pos, line_size),
                    egui::CornerRadius::ZERO,
                    text_color.gamma_multiply(font_size * self.camera_scale / 15.0),
                    Stroke::new_solid(1.0, egui::Color32::TRANSPARENT),
                    Highlight::NONE,
                );
                left_top_pos.y += font_size;
            }
        }
    }

    fn draw_image(&mut self, rect: egui::Rect, image: &ImageData) {
        let translated_rect = if rect == egui::Rect::EVERYTHING {
            egui::Rect::EVERYTHING
        } else {
            (rect * self.camera_scale)
                .translate(self.canvas.min.to_vec2() + self.camera_offset.to_vec2())
        };

        fn create_image(uri: &str, bytes: &[u8]) -> egui::ColorImage {
            if uri.ends_with(".svg") {
                const TEXTURE_SIZE: egui::Vec2 = egui::Vec2::new(256.0, 256.0);
                let mut pixmap =
                    resvg::tiny_skia::Pixmap::new(TEXTURE_SIZE.x as u32, TEXTURE_SIZE.y as u32)
                        .unwrap();
                let mut options = resvg::usvg::Options::default();
                options.fontdb_mut().load_system_fonts();
                if let Ok(rtree) = resvg::usvg::Tree::from_data(bytes, &options) {
                    let source_size = egui::Vec2::new(rtree.size().width(), rtree.size().height());
                    resvg::render(
                        &rtree,
                        resvg::usvg::Transform::from_scale(
                            TEXTURE_SIZE.x / source_size.x,
                            TEXTURE_SIZE.y / source_size.y,
                        ),
                        &mut pixmap.as_mut(),
                    );
                }
                egui::ColorImage::from_rgba_premultiplied(
                    [TEXTURE_SIZE.x as usize, TEXTURE_SIZE.y as usize],
                    pixmap.data(),
                )
            } else {
                let image_buffer = image::load_from_memory(bytes).unwrap().to_rgba8();
                let size = [
                    image_buffer.width() as usize,
                    image_buffer.height() as usize,
                ];
                egui::ColorImage::from_rgba_unmultiplied(size, image_buffer.as_raw())
            }
        }

        let texture_id = if let Some(th) = image.texture_handle.write().unwrap().as_mut() {
            if th.1 {
                let color_image = create_image(&image.uri, &image.bytes);
                th.0.set(color_image, egui::TextureOptions::LINEAR);
                th.1 = false;
            }
            th.0.id()
        } else {
            let color_image = create_image(&image.uri, &image.bytes);
            let th = self.main_area_painter.ctx().load_texture(
                image.uri.clone(),
                color_image,
                egui::TextureOptions::LINEAR,
            );
            let tid = th.id();
            *image.texture_handle.write().unwrap() = Some((th, false));
            tid
        };

        self.main_area_painter.image(
            texture_id,
            translated_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }

    fn open_header(
        &mut self,
        text: &str,
        location: HeaderLocation,
        object_rect: egui::Rect,
        cell: Option<(egui::Color32, egui::Color32)>,
    ) {
        let screen_rect =
            egui::Rect::from_min_max(self.sc_tr(object_rect.min), self.sc_tr(object_rect.max));
        if !screen_rect.intersects(self.canvas) {
            return;
        }

        match location {
            HeaderLocation::Horizontal => {
                let row_offset = self.current_horizontal_header_row as f32 * Self::HEADER_SIZE;
                if let Some((background, foreground)) = cell {
                    let row_top = self.canvas.top() + row_offset;
                    self.top_header_painter.rect(
                        egui::Rect::from_x_y_ranges(
                            screen_rect.x_range(),
                            row_top..=(row_top + Self::HEADER_SIZE),
                        ),
                        egui::CornerRadius::ZERO,
                        background,
                        (1.0, foreground),
                        egui::StrokeKind::Middle,
                    );
                }
                self.top_header_painter.text(
                    egui::Pos2::new(
                        screen_rect.x_range().center(),
                        self.canvas.min.y + row_offset,
                    ),
                    egui::Align2::CENTER_TOP,
                    text,
                    egui::FontId::proportional(Self::HEADER_TEXT_SIZE),
                    egui::Color32::BLACK,
                );
                if self.horizontal_header != HeaderMode::Compact {
                    self.current_horizontal_header_row += 1;
                    self.max_horizontal_header_rows = self
                        .max_horizontal_header_rows
                        .max(self.current_horizontal_header_row);
                }
            }
            HeaderLocation::Vertical => {
                let row_offset = self.current_vertical_header_row as f32 * Self::HEADER_SIZE;
                if let Some((background, foreground)) = cell {
                    let row_left = self.canvas.left() + row_offset;
                    self.left_header_painter.rect(
                        egui::Rect::from_x_y_ranges(
                            row_left..=(row_left + Self::HEADER_SIZE),
                            screen_rect.y_range(),
                        ),
                        egui::CornerRadius::ZERO,
                        background,
                        (1.0, foreground),
                        egui::StrokeKind::Middle,
                    );
                }

                let font_id = egui::FontId::proportional(Self::HEADER_TEXT_SIZE);
                let text_size = self
                    .left_header_painter
                    .text(
                        egui::Pos2::ZERO,
                        egui::Align2::LEFT_BOTTOM,
                        text,
                        font_id.clone(),
                        egui::Color32::TRANSPARENT,
                    )
                    .size();
                let p = egui::Pos2::new(
                    self.canvas.min.x + row_offset,
                    screen_rect.y_range().center(),
                );
                let galley = self.left_header_painter.layout_no_wrap(
                    text.to_string(),
                    font_id,
                    egui::Color32::BLACK,
                );
                self.left_header_painter.add(
                    egui::epaint::TextShape::new(
                        p + (0.0, text_size.x / 2.0).into(),
                        galley,
                        egui::Color32::BLACK,
                    )
                    .with_angle(std::f32::consts::PI * 3.0 / 2.0),
                );

                if self.vertical_header != HeaderMode::Compact {
                    self.current_vertical_header_row += 1;
                    self.max_vertical_header_rows = self
                        .max_vertical_header_rows
                        .max(self.current_vertical_header_row);
                }
            }
        }
    }
    fn close_header(&mut self, location: HeaderLocation, object_rect: egui::Rect) {
        if (location == HeaderLocation::Horizontal && self.horizontal_header == HeaderMode::Compact)
            || (location == HeaderLocation::Vertical && self.vertical_header == HeaderMode::Compact)
        {
            return;
        }

        let screen_rect =
            egui::Rect::from_min_max(self.sc_tr(object_rect.min), self.sc_tr(object_rect.max));
        if !screen_rect.intersects(self.canvas) {
            return;
        }

        match location {
            HeaderLocation::Horizontal => {
                self.current_horizontal_header_row -= 1;
            }
            HeaderLocation::Vertical => {
                self.current_vertical_header_row -= 1;
            }
        }
    }
    fn max_headers(&self) -> Option<(u8, u8)> {
        Some((
            self.max_horizontal_header_rows,
            self.max_vertical_header_rows,
        ))
    }
}
impl InitiableNHCanvas for UiCanvas {
    fn clear(&mut self, color: egui::Color32) {
        self.main_area_painter.rect(
            self.canvas,
            egui::CornerRadius::ZERO,
            color,
            egui::Stroke::NONE,
            egui::StrokeKind::Middle,
        );
    }
    fn draw_gridlines(
        &mut self,
        vertical: Option<(f32, egui::Color32)>,
        horizontal: Option<(f32, egui::Color32)>,
    ) {
        let canvas_size_scaled = (self.canvas.max - self.canvas.min) / self.camera_scale;

        if let Some((distance_x, color)) = vertical {
            for x in
                (0..((canvas_size_scaled.x / distance_x) as u32 + 2)).map(|e| distance_x * e as f32)
            {
                self.main_area_painter.vline(
                    self.canvas.min.x
                        + self.camera_offset.x % (distance_x * self.camera_scale)
                        + x * self.camera_scale,
                    egui::Rangef::new(self.canvas.min.y, self.canvas.max.y),
                    egui::Stroke::new(1.0_f32, color),
                );
            }
        }
        if let Some((distance_y, color)) = horizontal {
            for y in
                (0..((canvas_size_scaled.y / distance_y) as u32 + 2)).map(|e| distance_y * e as f32)
            {
                self.main_area_painter.hline(
                    egui::Rangef::new(self.canvas.min.x, self.canvas.max.x),
                    self.canvas.min.y
                        + self.camera_offset.y % (distance_y * self.camera_scale)
                        + y * self.camera_scale,
                    egui::Stroke::new(1.0_f32, color),
                );
            }
        }
    }
}

pub struct MeasuringCanvas<'a> {
    painter: &'a egui::Painter,
    bounds: egui::Rect,
}

impl<'a> MeasuringCanvas<'a> {
    pub fn new(painter: &'a egui::Painter) -> Self {
        Self {
            painter,
            bounds: egui::Rect::NOTHING,
        }
    }

    pub fn bounds(&self) -> egui::Rect {
        self.bounds
    }

    pub fn scale_offset_to_fit(&self, rect: egui::Vec2) -> (f32, egui::Pos2) {
        let scale_x = rect.x / self.bounds.width();
        let scale_y = rect.y / self.bounds.height();
        let scale_min = scale_x.min(scale_y);
        let offset_x =
            (rect.x - self.bounds().width() * scale_min) / 2.0 - self.bounds.min.x * scale_min;
        let offset_y =
            (rect.y - self.bounds().height() * scale_min) / 2.0 - self.bounds.min.y * scale_min;
        (scale_min, egui::Pos2::new(offset_x, offset_y))
    }
}

impl<'a> NHCanvas for MeasuringCanvas<'a> {
    fn ui_scale(&self) -> Option<f32> {
        None
    }

    fn draw_line(&mut self, points: [egui::Pos2; 2], _stroke: Stroke, _highlight: Highlight) {
        self.bounds.extend_with(points[0]);
        self.bounds.extend_with(points[1]);
    }

    fn draw_rectangle(
        &mut self,
        rect: egui::Rect,
        _corner_radius: egui::CornerRadius,
        _color: egui::Color32,
        _stroke: Stroke,
        _highlight: Highlight,
    ) {
        self.bounds = self.bounds.union(rect);
    }

    fn draw_ellipse(
        &mut self,
        position: egui::Pos2,
        radius: egui::Vec2,
        _color: egui::Color32,
        _stroke: Stroke,
        _highlight: Highlight,
    ) {
        let rect = egui::Rect::from_center_size(position, 2.0 * radius);
        self.bounds = self.bounds.union(rect);
    }

    fn draw_polygon(
        &mut self,
        vertices: Vec<egui::Pos2>,
        _color: egui::Color32,
        _stroke: Stroke,
        _highlight: Highlight,
    ) {
        for p in vertices {
            self.bounds.extend_with(p);
        }
    }

    fn measure_text(
        &mut self,
        position: egui::Pos2,
        anchor: egui::Align2,
        text: &str,
        font_size: f32,
    ) -> egui::Rect {
        self.painter.text(
            position,
            anchor,
            text,
            egui::FontId::proportional(font_size),
            egui::Color32::TRANSPARENT,
        )
    }
    fn draw_text(
        &mut self,
        position: egui::Pos2,
        anchor: egui::Align2,
        text: &str,
        font_size: f32,
        _text_color: egui::Color32,
    ) {
        let rect = self.measure_text(position, anchor, text, font_size);
        self.bounds = self.bounds.union(rect);
    }

    fn draw_image(&mut self, rect: egui::Rect, _image: &ImageData) {
        self.bounds = self.bounds.union(rect);
    }
}
impl<'a> InitiableNHCanvas for MeasuringCanvas<'a> {
    fn clear(&mut self, _color: egui::Color32) {}
    fn draw_gridlines(
        &mut self,
        _vertical: Option<(f32, egui::Color32)>,
        _horizontal: Option<(f32, egui::Color32)>,
    ) {
    }
}

pub struct SVGCanvas<'a> {
    camera_offset: egui::Pos2,
    export_size: egui::Vec2,
    highlight_filter: Highlight,
    highlight_colors: [egui::Color32; 4],
    painter: &'a egui::Painter,
    element_buffer: Vec<String>,
}

fn html_entities(text: &str) -> String {
    text.replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace("'", "&apos;")
        .replace("\"", "&quot;")
}

impl<'a> SVGCanvas<'a> {
    pub fn new(
        camera_offset: egui::Pos2,
        export_size: egui::Vec2,
        highlight_filter: Highlight,
        painter: &'a egui::Painter,
    ) -> Self {
        Self {
            camera_offset,
            export_size,
            highlight_filter,
            highlight_colors: [
                egui::Color32::BLUE,
                egui::Color32::GREEN,
                egui::Color32::RED,
                egui::Color32::ORANGE,
            ],
            painter,
            element_buffer: Vec::new(),
        }
    }

    fn filtered_stroke(&self, stroke: Stroke, h: Highlight) -> Stroke {
        let h = &h & self.highlight_filter;
        if h.count() == 0 {
            stroke
        } else {
            Stroke::new_solid(
                2.0 * stroke.width,
                match h {
                    Highlight { selected, .. } if selected => self.highlight_colors[0],
                    Highlight { valid, .. } if valid => self.highlight_colors[1],
                    Highlight { invalid, .. } if invalid => self.highlight_colors[2],
                    Highlight { warning, .. } if warning => self.highlight_colors[3],
                    _ => unreachable!(),
                },
            )
        }
    }

    pub fn into_bytes(self) -> Result<Vec<u8>, std::io::Error> {
        let mut buffer = Vec::new();

        buffer.write_all(
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<svg font-family="Ubuntu Light,DejaVu Sans Condensed,Liberation Sans Narrow Bold,Arial Light,Calibri,Helvetica Light,sans-serif" width="{}" height="{}" xmlns="http://www.w3.org/2000/svg">
"#,
                self.export_size.x, self.export_size.y
            )
            .as_bytes(),
        )?;

        for line in &self.element_buffer {
            buffer.write_all(line.as_bytes())?;
        }

        buffer.write_all(
            r#"</svg>
"#
            .as_bytes(),
        )?;

        Ok(buffer)
    }
}

impl<'a> NHCanvas for SVGCanvas<'a> {
    fn ui_scale(&self) -> Option<f32> {
        None
    }

    fn draw_line(&mut self, points: [egui::Pos2; 2], stroke: Stroke, highlight: Highlight) {
        let stroke = self.filtered_stroke(stroke, highlight);
        let stroke_dasharray = match stroke.line_type {
            LineType::Solid => "none",
            LineType::Dashed => "10,5",
            LineType::Dotted => "2,2",
        };

        self.element_buffer.push(format!(
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-dasharray="{}"/>
"#,
            points[0].x + self.camera_offset.x,
            points[0].y + self.camera_offset.y,
            points[1].x + self.camera_offset.x,
            points[1].y + self.camera_offset.y,
            stroke.color.to_hex(),
            stroke_dasharray,
        ));
    }

    fn draw_rectangle(
        &mut self,
        rect: egui::Rect,
        corner_radius: egui::CornerRadius,
        color: egui::Color32,
        stroke: Stroke,
        highlight: Highlight,
    ) {
        let stroke = self.filtered_stroke(stroke, highlight);

        let egui::CornerRadius { nw, ne, sw, se } = corner_radius;
        let f = |e: f32| e.min(rect.width() / 2.0).min(rect.height() / 2.0);
        let (nw, ne, sw, se) = (f(nw as f32), f(ne as f32), f(sw as f32), f(se as f32));
        let top_edge_start = rect.left_top() + egui::Vec2::new(nw, 0.0);

        let top_edge = rect.width() - nw - ne;
        let right_edge = rect.height() - ne - se;
        let bottom_edge = rect.width() - se - sw;
        let left_edge = rect.height() - sw - nw;

        self.element_buffer.push(format!(
            r#"<path d="
                M{},{}
                h{top_edge}
                a{ne},{ne} 0 0 1 {ne},{ne}
                v{right_edge}
                a{se},{se} 0 0 1 -{se},{se}
                h-{bottom_edge}
                a{sw},{sw} 0 0 1 -{sw},-{sw}
                v-{left_edge}
                a{nw},{nw} 0 0 1 {nw},-{nw}
                z
                " fill="{}" stroke="{}"/>
"#,
            top_edge_start.x + self.camera_offset.x,
            top_edge_start.y + self.camera_offset.y,
            color.to_hex(),
            stroke.color.to_hex()
        ));
    }

    fn draw_ellipse(
        &mut self,
        position: egui::Pos2,
        radius: egui::Vec2,
        color: egui::Color32,
        stroke: Stroke,
        highlight: Highlight,
    ) {
        let stroke = self.filtered_stroke(stroke, highlight);
        self.element_buffer.push(format!(
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="{}" stroke="{}"/>
"#,
            position.x + self.camera_offset.x,
            position.y + self.camera_offset.y,
            radius.x,
            radius.y,
            color.to_hex(),
            stroke.color.to_hex()
        ));
    }

    fn draw_polygon(
        &mut self,
        vertices: Vec<egui::Pos2>,
        color: egui::Color32,
        stroke: Stroke,
        highlight: Highlight,
    ) {
        let stroke = self.filtered_stroke(stroke, highlight);
        let polygon_points = vertices
            .iter()
            .map(|&p| {
                format!(
                    "{},{}",
                    p.x + self.camera_offset.x,
                    p.y + self.camera_offset.y
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        self.element_buffer.push(format!(
            r#"<polygon points="{}" fill="{}" stroke="{}"/>
"#,
            polygon_points,
            color.to_hex(),
            stroke.color.to_hex()
        ));
    }

    fn measure_text(
        &mut self,
        position: egui::Pos2,
        anchor: egui::Align2,
        text: &str,
        font_size: f32,
    ) -> egui::Rect {
        self.painter.text(
            position,
            anchor,
            text,
            egui::FontId::proportional(font_size),
            egui::Color32::TRANSPARENT,
        )
    }
    fn draw_text(
        &mut self,
        position: egui::Pos2,
        anchor: egui::Align2,
        text: &str,
        font_size: f32,
        text_color: egui::Color32,
    ) {
        // TODO: use SVG alignment to minimize differences in fonts
        let rect = self.painter.text(
            position,
            anchor,
            text,
            egui::FontId::proportional(font_size),
            egui::Color32::TRANSPARENT,
        );

        let escaped = html_entities(text);
        let escaped_lines: Vec<_> = escaped.split("\n").collect();
        let initial_dx = (1.0 - escaped_lines.len() as f32) / 2.0;
        let mut tspans = String::new();
        let mut next_offset_bonus = 0.0;
        for (idx, line) in escaped_lines.into_iter().enumerate() {
            if line.is_empty() {
                next_offset_bonus += 1.0;
            } else {
                tspans += &format!(
                    r#"<tspan x="{}" dy="{}em">{}</tspan>"#,
                    rect.center().x + self.camera_offset.x,
                    if idx == 0 {
                        initial_dx
                    } else {
                        1.0 + next_offset_bonus
                    },
                    line
                );
                next_offset_bonus = 0.0;
            }
        }
        self.element_buffer.push(format!(r#"<text x="{}" y="{}" font-size="{}" fill="{}" text-anchor="middle" dominant-baseline="middle">{}</text>
"#, rect.center().x + self.camera_offset.x, rect.center().y + self.camera_offset.y, font_size, text_color.to_hex(), tspans));
    }

    fn draw_image(&mut self, rect: egui::Rect, image: &ImageData) {
        let mime_type = if image.uri.ends_with(".svg") {
            "svg+xml"
        } else {
            std::path::Path::new(&*image.uri)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap()
        };

        use base64::prelude::*;
        self.element_buffer.push(format!(
            r#"<image x="{}" y="{}" width="{}" height="{}" href="data:image/{};base64,{}"/>"#,
            rect.min.x + self.camera_offset.x,
            rect.min.y + self.camera_offset.y,
            rect.width(),
            rect.height(),
            mime_type,
            BASE64_STANDARD.encode(&image.bytes),
        ));
    }
}
impl<'a> InitiableNHCanvas for SVGCanvas<'a> {
    fn clear(&mut self, color: egui::Color32) {
        self.draw_rectangle(
            egui::Rect::from_min_size(-1.0 * self.camera_offset, self.export_size),
            egui::CornerRadius::ZERO,
            color,
            Stroke::NONE,
            Highlight::NONE,
        );
    }
    fn draw_gridlines(
        &mut self,
        vertical: Option<(f32, egui::Color32)>,
        horizontal: Option<(f32, egui::Color32)>,
    ) {
        if let Some((distance_x, color)) = vertical {
            for x in
                (1..((self.export_size.x / distance_x) as u32 + 2)).map(|e| distance_x * e as f32)
            {
                self.element_buffer.push(format!(
                    r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}"/>
        "#,
                    x,
                    0.0,
                    x,
                    self.export_size.y,
                    color.to_hex(),
                ));
            }
        }
        if let Some((distance_y, color)) = horizontal {
            for y in
                (1..((self.export_size.y / distance_y) as u32 + 2)).map(|e| distance_y * e as f32)
            {
                self.element_buffer.push(format!(
                    r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}"/>
        "#,
                    0.0,
                    y,
                    self.export_size.y,
                    y,
                    color.to_hex(),
                ));
            }
        }
    }
}
