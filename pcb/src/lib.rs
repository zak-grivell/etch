pub mod footprint;
use footprint::{Footprint, Pad};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::fmt::Write;

use circuit_ir::{CircuitDesign, Component, PcbConfig};
use render_utils::escape_xml;

#[derive(Clone, Copy)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub struct PlacedComponent {
    pub component_index: usize,
    pub center: Point,
    pub width: f64,
    pub height: f64,
    pub rotation: i32,
    pub pads: Vec<Pad>,
    pub footprint: Footprint,
}

pub struct PcbLayout {
    pub components: Vec<PlacedComponent>,
    pub nets: BTreeMap<u64, Vec<Point>>,
    pub traces: Vec<TraceSegment>,
    pub unrouted_connections: usize,
}

pub struct TraceSegment {
    pub root: u64,
    pub layer: usize,
    pub points: Vec<Point>,
}

/// Render the placed and routed board as an SVG preview.
pub fn render(circuit: &CircuitDesign) -> Result<String, String> {
    let config = circuit
        .pcb
        .as_ref()
        .ok_or_else(|| "PCB generation requires pcb_config(...)".to_owned())?;
    let layout = layout(circuit)?;
    Ok(draw(circuit, config, &layout))
}

pub fn layout(circuit: &CircuitDesign) -> Result<PcbLayout, String> {
    let config = circuit
        .pcb
        .as_ref()
        .ok_or_else(|| "PCB generation requires pcb_config(...)".to_owned())?;
    config.validate()?;
    if let Some(component) = circuit
        .components
        .iter()
        .find(|component| component.kicad.is_none())
    {
        return Err(format!(
            "component `{}` has no physical footprint metadata",
            component.kind
        ));
    }
    let roots = circuit.electrical_roots();
    let components = circuit
        .components
        .iter()
        .enumerate()
        .filter(|(_, component)| {
            component
                .kicad
                .as_ref()
                .is_some_and(|link| !link.footprint.is_empty())
        })
        .collect::<Vec<_>>();
    if components.is_empty() {
        return Err("PCB generation requires at least one component symbol".into());
    }
    let placed = place_components(&components, config, &roots)?;
    let nets = collect_nets(&placed, &roots);
    let traces = route_nets(&nets, &placed, &roots, config);
    let required_connections = nets.values().map(|points| points.len() - 1).sum::<usize>();
    let unrouted_connections = required_connections.saturating_sub(traces.len());
    Ok(PcbLayout {
        components: placed,
        nets,
        traces,
        unrouted_connections,
    })
}

#[derive(Clone, Copy)]
struct Hitbox {
    left: f64,
    right: f64,
    bottom: f64,
    top: f64,
}

fn route_nets(
    nets: &BTreeMap<u64, Vec<Point>>,
    placed: &[PlacedComponent],
    roots: &BTreeMap<u64, u64>,
    config: &PcbConfig,
) -> Vec<TraceSegment> {
    let mut traces = Vec::new();
    let component_obstacles = placed
        .iter()
        .map(|item| Hitbox {
            left: item.center.x - item.width / 2.0,
            right: item.center.x + item.width / 2.0,
            bottom: item.center.y - item.height / 2.0,
            top: item.center.y + item.height / 2.0,
        })
        .collect::<Vec<_>>();
    let pad_obstacles = placed
        .iter()
        .flat_map(|item| {
            item.pads.iter().map(|pad| {
                let root = pad
                    .node
                    .map(|node| roots.get(&node).copied().unwrap_or(node));
                (root, pad.point, pad.width, pad.height, pad.through)
            })
        })
        .collect::<Vec<_>>();
    let layer_count = config.layers.clamp(1, 32);
    let mut occupied = vec![Vec::<(u64, Hitbox)>::new(); layer_count];
    for (root, points) in nets {
        let mut tree = vec![points[0]];
        let mut remaining = points.iter().copied().skip(1).collect::<Vec<_>>();
        while !remaining.is_empty() {
            let (remaining_index, target, tree_point) = remaining
                .iter()
                .enumerate()
                .flat_map(|(index, target)| tree.iter().map(move |tree| (index, *target, *tree)))
                .min_by(|a, b| manhattan(a.1, a.2).total_cmp(&manhattan(b.1, b.2)))
                .unwrap();
            let mut layers = (0..layer_count).collect::<Vec<_>>();
            layers.sort_by_key(|layer| occupied[*layer].len());
            let mut best = None;
            for layer in layers {
                if layer != 0
                    && [target, tree_point].iter().any(|point| {
                        !pad_obstacles.iter().any(|(_, pad, _, _, through)| {
                            *through && manhattan(*pad, *point) < 1e-6
                        })
                    })
                {
                    continue;
                }
                let mut obstacles = component_obstacles
                    .iter()
                    .copied()
                    .filter(|obstacle| {
                        !contains(*obstacle, target, 0.01) && !contains(*obstacle, tree_point, 0.01)
                    })
                    .map(|obstacle| {
                        inflate(obstacle, config.clearance + config.min_trace_width / 2.0)
                    })
                    .collect::<Vec<_>>();
                obstacles.extend(
                    occupied[layer]
                        .iter()
                        .filter(|(other_root, _)| other_root != root)
                        .map(|(_, obstacle)| *obstacle),
                );
                obstacles.extend(
                    pad_obstacles
                        .iter()
                        .filter(|(pad_root, ..)| *pad_root != Some(*root))
                        .map(|(_, point, width, height, _)| Hitbox {
                            left: point.x
                                - width / 2.0
                                - config.clearance
                                - config.min_trace_width / 2.0,
                            right: point.x
                                + width / 2.0
                                + config.clearance
                                + config.min_trace_width / 2.0,
                            bottom: point.y
                                - height / 2.0
                                - config.clearance
                                - config.min_trace_width / 2.0,
                            top: point.y
                                + height / 2.0
                                + config.clearance
                                + config.min_trace_width / 2.0,
                        }),
                );
                if let Some(path) = route_between(target, tree_point, &obstacles, config) {
                    best = Some((layer, path));
                    break;
                }
            }
            let Some((layer, path)) = best else {
                remaining.remove(remaining_index);
                continue;
            };
            for pair in path.windows(2) {
                occupied[layer].push((
                    *root,
                    segment_hitbox(pair[0], pair[1], config.clearance + config.min_trace_width),
                ));
            }
            traces.push(TraceSegment {
                root: *root,
                layer,
                points: path,
            });
            tree.push(target);
            remaining.remove(remaining_index);
        }
    }
    traces
}

fn route_between(
    start: Point,
    goal: Point,
    obstacles: &[Hitbox],
    config: &PcbConfig,
) -> Option<Vec<Point>> {
    let inset = config.clearance + config.min_trace_width / 2.0;
    let on_board = |point: Point| {
        point.x.abs() <= config.width / 2.0 - inset && point.y.abs() <= config.height / 2.0 - inset
    };
    if !on_board(start) || !on_board(goal) {
        return None;
    }
    for corner in [
        Point {
            x: goal.x,
            y: start.y,
        },
        Point {
            x: start.x,
            y: goal.y,
        },
    ] {
        let path = simplify(vec![start, corner, goal]);
        if path
            .windows(2)
            .all(|pair| segment_clear(pair[0], pair[1], obstacles))
        {
            return Some(path);
        }
    }
    let channel = (config.clearance + config.min_trace_width).max(0.25);
    let mut xs = vec![
        start.x,
        goal.x,
        -config.width / 2.0 + channel,
        config.width / 2.0 - channel,
    ];
    let mut ys = vec![
        start.y,
        goal.y,
        -config.height / 2.0 + channel,
        config.height / 2.0 - channel,
    ];
    for obstacle in obstacles {
        xs.extend([obstacle.left - channel, obstacle.right + channel]);
        ys.extend([obstacle.bottom - channel, obstacle.top + channel]);
    }
    xs.retain(|x| x.abs() <= config.width / 2.0 - inset);
    ys.retain(|y| y.abs() <= config.height / 2.0 - inset);
    xs.sort_by(f64::total_cmp);
    ys.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.001);
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.001);
    let index_of = |point: Point| {
        let x = xs
            .iter()
            .position(|value| (*value - point.x).abs() < 0.001)?;
        let y = ys
            .iter()
            .position(|value| (*value - point.y).abs() < 0.001)?;
        Some(y * xs.len() + x)
    };
    let start_index = index_of(start)?;
    let goal_index = index_of(goal)?;
    let mut distance = vec![i64::MAX; xs.len() * ys.len()];
    let mut previous = vec![None; distance.len()];
    let mut queue = BinaryHeap::new();
    distance[start_index] = 0;
    queue.push((Reverse(0_i64), start_index));
    while let Some((Reverse(cost), node)) = queue.pop() {
        if node == goal_index {
            break;
        }
        if cost != distance[node] {
            continue;
        }
        let xi = node % xs.len();
        let yi = node / xs.len();
        let neighbors = [
            (xi > 0).then_some(node.wrapping_sub(1)),
            (xi + 1 < xs.len()).then_some(node + 1),
            (yi > 0).then_some(node.wrapping_sub(xs.len())),
            (yi + 1 < ys.len()).then_some(node + xs.len()),
        ];
        let from = Point {
            x: xs[xi],
            y: ys[yi],
        };
        for next in neighbors.into_iter().flatten() {
            let to = Point {
                x: xs[next % xs.len()],
                y: ys[next / xs.len()],
            };
            if !segment_clear(from, to, obstacles) {
                continue;
            }
            let next_cost = cost + (manhattan(from, to) * 1000.0).round() as i64;
            if next_cost < distance[next] {
                distance[next] = next_cost;
                previous[next] = Some(node);
                queue.push((Reverse(next_cost), next));
            }
        }
    }
    if distance[goal_index] == i64::MAX {
        return None;
    }
    let mut nodes = vec![goal_index];
    while *nodes.last().unwrap() != start_index {
        nodes.push(previous[*nodes.last().unwrap()]?);
    }
    nodes.reverse();
    Some(simplify(
        nodes
            .into_iter()
            .map(|node| Point {
                x: xs[node % xs.len()],
                y: ys[node / xs.len()],
            })
            .collect(),
    ))
}

fn segment_clear(a: Point, b: Point, obstacles: &[Hitbox]) -> bool {
    obstacles.iter().all(|obstacle| {
        if (a.y - b.y).abs() < 0.001 {
            !(a.y > obstacle.bottom
                && a.y < obstacle.top
                && a.x.max(b.x) > obstacle.left
                && a.x.min(b.x) < obstacle.right)
        } else {
            !(a.x > obstacle.left
                && a.x < obstacle.right
                && a.y.max(b.y) > obstacle.bottom
                && a.y.min(b.y) < obstacle.top)
        }
    })
}

fn simplify(path: Vec<Point>) -> Vec<Point> {
    let mut result: Vec<Point> = Vec::new();
    for point in path {
        if result.len() >= 2 {
            let a = result[result.len() - 2];
            let b = result[result.len() - 1];
            if ((a.x - b.x).abs() < 0.001 && (b.x - point.x).abs() < 0.001)
                || ((a.y - b.y).abs() < 0.001 && (b.y - point.y).abs() < 0.001)
            {
                result.pop();
            }
        }
        if result
            .last()
            .is_none_or(|last| manhattan(*last, point) > 0.001)
        {
            result.push(point);
        }
    }
    result
}

fn contains(box_: Hitbox, point: Point, epsilon: f64) -> bool {
    point.x >= box_.left - epsilon
        && point.x <= box_.right + epsilon
        && point.y >= box_.bottom - epsilon
        && point.y <= box_.top + epsilon
}

fn inflate(box_: Hitbox, amount: f64) -> Hitbox {
    Hitbox {
        left: box_.left - amount,
        right: box_.right + amount,
        bottom: box_.bottom - amount,
        top: box_.top + amount,
    }
}

fn segment_hitbox(a: Point, b: Point, amount: f64) -> Hitbox {
    Hitbox {
        left: a.x.min(b.x) - amount,
        right: a.x.max(b.x) + amount,
        bottom: a.y.min(b.y) - amount,
        top: a.y.max(b.y) + amount,
    }
}

fn place_components(
    components: &[(usize, &Component)],
    config: &PcbConfig,
    roots: &BTreeMap<u64, u64>,
) -> Result<Vec<PlacedComponent>, String> {
    const MARGIN: f64 = 2.0;
    let mut order = components
        .iter()
        .map(|(index, component)| {
            Footprint::load(component).map(|footprint| (*index, *component, footprint))
        })
        .collect::<Result<Vec<_>, _>>()?;
    order.sort_by(|a, b| {
        (b.2.width * b.2.height)
            .total_cmp(&(a.2.width * a.2.height))
            .then(a.0.cmp(&b.0))
    });
    let mut placed: Vec<PlacedComponent> = Vec::with_capacity(components.len());
    for (component_index, component, footprint) in order {
        let natural_width = footprint.width;
        let natural_height = footprint.height;
        let mut best: Option<(f64, PlacedComponent)> = None;
        for rotation in [0, 90, 180, 270] {
            let (width, height) = if rotation % 180 == 0 {
                (natural_width, natural_height)
            } else {
                (natural_height, natural_width)
            };
            let min_x = -config.width / 2.0 + MARGIN + width / 2.0;
            let max_x = config.width / 2.0 - MARGIN - width / 2.0;
            let min_y = -config.height / 2.0 + MARGIN + height / 2.0;
            let max_y = config.height / 2.0 - MARGIN - height / 2.0;
            let mut candidates = vec![Point { x: 0.0, y: 0.0 }];
            for other in &placed {
                let gap = config.clearance + 1.2;
                let left = other.center.x - other.width / 2.0 - gap - width / 2.0;
                let right = other.center.x + other.width / 2.0 + gap + width / 2.0;
                let below = other.center.y - other.height / 2.0 - gap - height / 2.0;
                let above = other.center.y + other.height / 2.0 + gap + height / 2.0;
                let aligned_x = [
                    other.center.x,
                    other.center.x - other.width / 2.0 + width / 2.0,
                    other.center.x + other.width / 2.0 - width / 2.0,
                ];
                let aligned_y = [
                    other.center.y,
                    other.center.y - other.height / 2.0 + height / 2.0,
                    other.center.y + other.height / 2.0 - height / 2.0,
                ];
                candidates.extend(
                    aligned_y
                        .into_iter()
                        .flat_map(|y| [Point { x: left, y }, Point { x: right, y }]),
                );
                candidates.extend(
                    aligned_x
                        .into_iter()
                        .flat_map(|x| [Point { x, y: below }, Point { x, y: above }]),
                );
            }
            // Completeness fallback for cavities not represented by the
            // rectangular packed outline. A coarse grid keeps this bounded.
            let fallback_grid = 3.0_f64.max(config.clearance + config.min_trace_width);
            let mut grid_y = min_y;
            while grid_y <= max_y + 0.001 {
                let mut grid_x = min_x;
                while grid_x <= max_x + 0.001 {
                    candidates.push(Point {
                        x: grid_x,
                        y: grid_y,
                    });
                    grid_x += fallback_grid;
                }
                grid_y += fallback_grid;
            }
            let mut evaluate = |center: Point| {
                if center.x < min_x || center.x > max_x || center.y < min_y || center.y > max_y {
                    return;
                }
                if placed.iter().any(|other| {
                    boxes_overlap(
                        center,
                        width,
                        height,
                        other.center,
                        other.width,
                        other.height,
                        config.clearance + 1.2,
                    )
                }) {
                    return;
                }
                let pads = component_pads(&footprint, center, rotation);
                let mut connection_cost = 0.0;
                let mut connection_count = 0usize;
                for pad in &pads {
                    let Some(node) = pad.node else {
                        continue;
                    };
                    let root = roots.get(&node).copied().unwrap_or(node);
                    if let Some(distance) = placed
                        .iter()
                        .flat_map(|other| &other.pads)
                        .filter(|other| {
                            other.node.is_some_and(|node| {
                                roots.get(&node).copied().unwrap_or(node) == root
                            })
                        })
                        .map(|other| manhattan(pad.point, other.point))
                        .reduce(f64::min)
                    {
                        connection_cost += distance;
                        connection_count += 1;
                    }
                }
                let center_cost = center.x.abs() + center.y.abs();
                let score = if connection_count == 0 {
                    center_cost
                } else {
                    connection_cost * 20.0 + center_cost
                };
                let candidate = PlacedComponent {
                    component_index,
                    center,
                    width,
                    height,
                    rotation,
                    pads,
                    footprint: footprint.clone(),
                };
                if best
                    .as_ref()
                    .is_none_or(|(best_score, _)| score < *best_score)
                {
                    best = Some((score, candidate));
                }
            };
            for center in candidates {
                evaluate(center);
            }
        }
        let Some((_, candidate)) = best else {
            return Err(format!(
                "component `{}` does not fit on a {} mm by {} mm board with {} mm clearance",
                component.kind, config.width, config.height, config.clearance
            ));
        };
        placed.push(candidate);
    }
    placed.sort_by_key(|item| item.component_index);
    Ok(placed)
}

fn component_pads(footprint: &Footprint, center: Point, rotation: i32) -> Vec<Pad> {
    footprint
        .pads
        .iter()
        .map(|pad| {
            let mut pad = pad.clone();
            let point = rotate(pad.point, rotation);
            pad.point = Point {
                x: center.x + point.x,
                y: center.y + point.y,
            };
            if rotation % 180 != 0 {
                std::mem::swap(&mut pad.width, &mut pad.height);
            }
            pad
        })
        .collect()
}

fn rotate(point: Point, rotation: i32) -> Point {
    match rotation.rem_euclid(360) {
        90 => Point {
            x: -point.y,
            y: point.x,
        },
        180 => Point {
            x: -point.x,
            y: -point.y,
        },
        270 => Point {
            x: point.y,
            y: -point.x,
        },
        _ => point,
    }
}

fn boxes_overlap(a: Point, aw: f64, ah: f64, b: Point, bw: f64, bh: f64, clearance: f64) -> bool {
    (a.x - b.x).abs() < (aw + bw) / 2.0 + clearance
        && (a.y - b.y).abs() < (ah + bh) / 2.0 + clearance
}

fn manhattan(a: Point, b: Point) -> f64 {
    (a.x - b.x).abs() + (a.y - b.y).abs()
}

fn collect_nets(
    placed: &[PlacedComponent],
    roots: &BTreeMap<u64, u64>,
) -> BTreeMap<u64, Vec<Point>> {
    let mut nets = BTreeMap::<u64, Vec<Point>>::new();
    for item in placed {
        for pad in &item.pads {
            let Some(node) = pad.node else {
                continue;
            };
            nets.entry(roots.get(&node).copied().unwrap_or(node))
                .or_default()
                .push(pad.point);
        }
    }
    nets.retain(|_, points| points.len() > 1);
    nets
}

fn draw(circuit: &CircuitDesign, config: &PcbConfig, layout: &PcbLayout) -> String {
    const SCALE: f64 = 18.0;
    const BORDER: f64 = 24.0;
    let width = config.width * SCALE + BORDER * 2.0;
    let height = config.height * SCALE + BORDER * 2.0;
    let map = |point: Point| Point {
        x: BORDER + (point.x + config.width / 2.0) * SCALE,
        y: BORDER + (config.height / 2.0 - point.y) * SCALE,
    };
    let mut svg = String::new();
    writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" class="etch-pcb" width="{width}" height="{height}" viewBox="0 0 {width} {height}">"#
    )
    .unwrap();
    svg.push_str(r##"<rect width="100%" height="100%" fill="#111827"/>"##);
    writeln!(
        svg,
        r##"<rect x="{BORDER}" y="{BORDER}" width="{}" height="{}" rx="5" fill="#166534" stroke="#d1fae5" stroke-width="2"/>"##,
        config.width * SCALE,
        config.height * SCALE
    )
    .unwrap();

    // Use numeric roots as selectors. Net names are arbitrary user text.
    let roots = circuit.electrical_roots();
    let names = circuit.net_names();
    let pad_root = |pad: &Pad| {
        pad.node
            .map(|node| roots.get(&node).copied().unwrap_or(node))
    };
    let visible = layout
        .components
        .iter()
        .flat_map(|item| &item.pads)
        .filter_map(pad_root)
        .chain(layout.traces.iter().map(|trace| trace.root))
        .collect::<std::collections::BTreeSet<_>>();
    svg.push_str("<style>.etch-pcb text { pointer-events: none }\n");
    for root in &visible {
        // Hover temporarily overrides a keyboard selection. Keep paths and pads
        // in their original paint order rather than grouping them by net.
        writeln!(svg, ".etch-pcb:has(.net-{root}:hover) .net-{root}, .etch-pcb:not(:has([tabindex]:hover)):has(.net-{root}:focus) .net-{root} {{ stroke: white; opacity: 1; visibility: visible }}").unwrap();
    }
    svg.push_str("</style>\n");
    let name = |root: u64| {
        names
            .get(&root)
            .map(|n| escape_xml(n))
            .unwrap_or_else(|| format!("Net-{root}"))
    };
    for root in visible {
        writeln!(svg, r#"<text class="net-{root}" x="{BORDER}" y="{}" visibility="hidden" font-family="monospace" font-size="12" fill="white" stroke-width="0">Net: {}</text>"#, height - 8.0, name(root)).unwrap();
    }

    let colors = ["#fbbf24", "#38bdf8", "#fb7185", "#c084fc"];
    for trace in &layout.traces {
        let color = colors[trace.layer % colors.len()];
        let points = trace.points.iter().copied().map(map).collect::<Vec<_>>();
        let Some(first) = points.first() else {
            continue;
        };
        let path =
            points
                .iter()
                .skip(1)
                .fold(format!("M {} {}", first.x, first.y), |mut path, point| {
                    write!(path, " L {} {}", point.x, point.y).unwrap();
                    path
                });
        writeln!(
            svg,
            r#"<path d="{path}" fill="none" stroke="{color}" stroke-width="{}" stroke-linejoin="round" opacity="0.9" class="net-{}" tabindex="0"><title>{} · Layer {}</title></path>"#,
            (config.min_trace_width * SCALE).max(1.5), trace.root, name(trace.root), trace.layer + 1
        )
        .unwrap();
    }

    for item in &layout.components {
        let component = &circuit.components[item.component_index];
        let center = map(item.center);
        writeln!(
            svg,
            r##"<rect x="{}" y="{}" width="{}" height="{}" rx="2" fill="#1f2937" stroke="#f8fafc" stroke-width="1.5"/>"##,
            center.x - item.width * SCALE / 2.0,
            center.y - item.height * SCALE / 2.0,
            item.width * SCALE,
            item.height * SCALE
        )
        .unwrap();
        for pad in &item.pads {
            let point = map(pad.point);
            write!(
                svg,
                r##"<circle cx="{}" cy="{}" r="4" fill="#fbbf24" stroke="#111827""##,
                point.x, point.y
            )
            .unwrap();
            if let Some(root) = pad_root(pad) {
                writeln!(
                    svg,
                    r#" class="net-{root}" tabindex="0"><title>{} · Pad {}</title></circle>"#,
                    name(root),
                    escape_xml(&pad.number)
                )
                .unwrap();
            } else {
                svg.push_str("/>\n");
            }
        }
        let label = component
            .label
            .as_deref()
            .unwrap_or(component.kind.as_str());
        writeln!(
            svg,
            r#"<text x="{}" y="{}" fill="white" font-family="monospace" font-size="11" text-anchor="middle">{}</text>"#,
            center.x,
            center.y + 4.0,
            escape_xml(label)
        )
        .unwrap();
    }
    writeln!(
        svg,
        r##"<text x="{BORDER}" y="16" fill="#cbd5e1" font-family="sans-serif" font-size="11">{} × {} mm · {} layer(s) · {} routed connection(s) · {} unrouted</text>"##,
        config.width,
        config.height,
        config.layers,
        layout.traces.len(),
        layout.unrouted_connections
    )
    .unwrap();
    svg.push_str("</svg>\n");
    svg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn net_preview_links_twelve_pads_across_two_layers() {
        let mut circuit = CircuitDesign::default();
        circuit.add_net_label("A<&\"".into(), 1);
        for i in 2..=12 {
            circuit.connect(1, i);
        }
        circuit.add_node(13);
        circuit.components.push(Component {
            kind: "header".into(),
            label: None,
            value: None,
            ports: BTreeMap::new(),
            section: None,
            svg: None,
            kicad: None,
        });
        let point = |i: u64| Point {
            x: i as f64 - 7.5,
            y: 0.0,
        };
        let pads = (1..=14)
            .map(|i| Pad {
                number: format!("<{i}>"),
                node: (i < 14).then_some(i),
                point: point(i),
                width: 0.5,
                height: 0.5,
                through: true,
            })
            .collect();
        let layout = PcbLayout {
            components: vec![PlacedComponent {
                component_index: 0,
                center: Point { x: 0.0, y: 0.0 },
                width: 14.,
                height: 1.,
                rotation: 0,
                pads,
                footprint: Footprint {
                    definition: circuit_ir::sexpr::SExpr::atom("fixture"),
                    pads: vec![],
                    width: 14.,
                    height: 1.,
                },
            }],
            nets: BTreeMap::new(),
            unrouted_connections: 0,
            traces: (1..12)
                .map(|i| TraceSegment {
                    root: 1,
                    layer: (i % 2) as usize,
                    points: vec![
                        point(i),
                        Point { y: 2., ..point(i) },
                        Point {
                            y: 2.,
                            ..point(i + 1)
                        },
                        point(i + 1),
                    ],
                })
                .collect(),
        };
        let config = PcbConfig {
            width: 30.,
            height: 10.,
            layers: 2,
            min_trace_width: 0.2,
            clearance: 0.2,
        };
        let svg = draw(&circuit, &config, &layout);
        assert_eq!(svg.matches(r#"class="net-1" tabindex="0""#).count(), 23);
        assert_eq!(svg.matches(r#"class="net-13" tabindex="0""#).count(), 1);
        assert_eq!(svg.matches(r#"tabindex="0""#).count(), 24);
        assert!(svg.contains("Net: A&lt;&amp;&quot;"));
        assert!(svg.contains("Pad &lt;12&gt;"));
        assert!(svg.contains("Layer 1") && svg.contains("Layer 2"));
        assert!(svg.contains(":has(.net-1:hover) .net-1"));
        assert!(svg.contains(":has(.net-1:focus) .net-1"));
    }

    #[test]
    fn obstacle_router_does_not_cross_component_body() {
        let config = PcbConfig {
            width: 30.0,
            height: 20.0,
            layers: 2,
            min_trace_width: 0.2,
            clearance: 0.2,
        };
        let obstacle = Hitbox {
            left: -2.0,
            right: 2.0,
            bottom: -2.0,
            top: 2.0,
        };
        let path = route_between(
            Point { x: -8.0, y: 0.0 },
            Point { x: 8.0, y: 0.0 },
            &[obstacle],
            &config,
        )
        .unwrap();
        assert!(path.len() >= 4);
        assert!(
            path.windows(2)
                .all(|pair| segment_clear(pair[0], pair[1], &[obstacle]))
        );
    }

    #[test]
    fn component_clearance_is_symmetric() {
        assert!(boxes_overlap(
            Point { x: 0.0, y: 0.0 },
            4.0,
            4.0,
            Point { x: 4.1, y: 0.0 },
            4.0,
            4.0,
            0.2,
        ));
        assert!(!boxes_overlap(
            Point { x: 0.0, y: 0.0 },
            4.0,
            4.0,
            Point { x: 4.2, y: 0.0 },
            4.0,
            4.0,
            0.2,
        ));
    }
}

#[cfg(test)]
#[test]
fn routing_cannot_escape_the_board_to_bypass_an_obstacle() {
    let config = PcbConfig {
        width: 10.0,
        height: 10.0,
        layers: 2,
        min_trace_width: 0.25,
        clearance: 0.2,
    };
    let obstacle = Hitbox {
        left: -1.0,
        right: 1.0,
        bottom: -5.0,
        top: 5.0,
    };
    assert!(
        route_between(
            Point { x: -3.0, y: 0.0 },
            Point { x: 3.0, y: 0.0 },
            &[obstacle],
            &config
        )
        .is_none()
    );
}
