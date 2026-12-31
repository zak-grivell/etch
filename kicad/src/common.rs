use circuit_ir::CircuitDesign;

#[derive(Clone, Copy)]
pub(crate) struct Point {
    pub(crate) x: f64,
    pub(crate) y: f64,
}
pub(crate) fn ensure_links(circuit: &CircuitDesign) -> Result<(), String> {
    let mut issues = Vec::new();
    for (index, component) in circuit.components.iter().enumerate() {
        let mut report = |reason: String| {
            let label = component
                .label
                .as_deref()
                .map(|name| format!(" `{name}`"))
                .unwrap_or_default();
            issues.push(format!(
                "component #{}{label} ({}): {reason}",
                index + 1,
                component.kind
            ));
        };
        let Some(link) = &component.kicad else {
            report("no KiCad link; add kicad: { symbol, footprint, pins } to use_symbol".into());
            continue;
        };
        if !link
            .symbol
            .split_once(':')
            .is_some_and(|(library, name)| !library.is_empty() && !name.is_empty())
        {
            report(format!(
                "invalid KiCad symbol identifier `{}` (expected Library:Symbol)",
                link.symbol
            ));
        }
        let mut numbers = std::collections::BTreeMap::new();
        for port in component.ports.keys() {
            let Some(number) = link.pins.get(port) else {
                report(format!("no KiCad pin mapping for port `{port}`"));
                continue;
            };
            if number.is_empty() {
                report(format!("empty KiCad pin number for port `{port}`"));
            } else if let Some(first) = numbers.get(number) {
                report(format!(
                    "KiCad pin `{number}` maps to both `{first}` and `{port}`"
                ));
            } else {
                numbers.insert(number, port);
            }
        }
    }
    if issues.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "KiCad link errors ({}):\n  - {}",
            issues.len(),
            issues.join("\n  - ")
        ))
    }
}

pub(crate) fn reference_prefix(symbol: &str) -> String {
    let name = symbol.rsplit(':').next().unwrap_or(symbol);
    match name.chars().next().unwrap_or('U').to_ascii_uppercase() {
        'R' => "R",
        'C' => "C",
        'L' => "L",
        'D' => "D",
        'V' => "V",
        'I' => "I",
        'J' => "J",
        _ => "U",
    }
    .into()
}

pub(crate) fn uuid(component: usize, item: usize) -> String {
    format!("00000000-0000-4000-8000-{component:06x}{item:06x}")
}

pub(crate) fn esc(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
}

pub(crate) fn references(circuit: &CircuitDesign) -> Result<Vec<String>, String> {
    let mut counts = std::collections::BTreeMap::new();
    let mut prefixes = std::collections::BTreeMap::new();
    circuit
        .components
        .iter()
        .map(|component| {
            let library = component.kicad.as_ref().map_or("", |link| &link.symbol);
            if !prefixes.contains_key(library) {
                let prefix = if let Some(symbol) = crate::symbol_library::load(library)? {
                    let definition = circuit_ir::sexpr::SExpr::parse(&symbol.definition)?;
                    definition
                        .items()
                        .iter()
                        .find(|item| {
                            item.tag() == Some("property") && item.value(1) == Some("Reference")
                        })
                        .and_then(|item| item.value(2))
                        .map(str::to_owned)
                        .unwrap_or_else(|| reference_prefix(library))
                } else {
                    reference_prefix(library)
                };
                prefixes.insert(library.to_owned(), prefix);
            }
            let prefix = &prefixes[library];
            let count = counts.entry(prefix.clone()).or_insert(0);
            *count += 1;
            Ok(format!("{prefix}{count}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use circuit_ir::{Component, KicadLink};
    use std::collections::BTreeMap;
    #[test]
    fn exporters_reject_missing_pin_mappings_without_panicking() {
        let mut design = CircuitDesign::default();
        design.add_component(Component {
            kind: "resistor".into(),
            label: None,
            value: None,
            ports: BTreeMap::from([("a".into(), 1)]),
            section: None,
            svg: None,
            kicad: Some(KicadLink {
                symbol: "Device:R".into(),
                footprint: String::new(),
                pins: BTreeMap::new(),
            }),
        });
        assert!(
            crate::schematic(&design)
                .unwrap_err()
                .contains("pin mapping")
        );
        assert!(crate::pcb(&design).unwrap_err().contains("pin mapping"));
    }

    #[test]
    fn both_exporters_report_all_missing_pins_in_one_pass() {
        let mut design = CircuitDesign::default();
        design.add_component(Component {
            kind: "connector".into(),
            label: Some("J1".into()),
            value: None,
            ports: (1..=12).map(|n| (format!("p{n:02}"), n)).collect(),
            section: None,
            svg: None,
            kicad: Some(KicadLink {
                symbol: "Connector:Conn_01x12".into(),
                footprint: String::new(),
                pins: BTreeMap::new(),
            }),
        });
        let report = crate::schematic(&design).unwrap_err();
        assert_eq!(crate::pcb(&design).unwrap_err(), report);
        assert_eq!(report.matches("pin mapping").count(), 12, "{report}");
        for n in 1..=12 {
            assert!(report.contains(&format!("port `p{n:02}`")));
        }
        let connector = &mut design.components[0];
        connector.kicad.as_mut().unwrap().pins = connector
            .ports
            .keys()
            .enumerate()
            .map(|(i, port)| (port.clone(), (i + 1).to_string()))
            .collect();
        assert_eq!(ensure_links(&design), Ok(()));
    }

    #[test]
    fn reports_mixed_link_errors_in_component_and_port_order() {
        let mut design = CircuitDesign::default();
        let mut part = Component {
            kind: "header".into(),
            label: None,
            value: None,
            ports: BTreeMap::new(),
            section: None,
            svg: None,
            kicad: None,
        };
        design.add_component(part.clone());
        part.label = Some("J2".into());
        part.ports = [("a", 1), ("b", 2), ("c", 3), ("d", 4)]
            .into_iter()
            .map(|(port, node)| (port.into(), node))
            .collect();
        part.kicad = Some(KicadLink {
            symbol: "bad".into(),
            footprint: String::new(),
            pins: BTreeMap::from([
                ("a".into(), "1".into()),
                ("b".into(), String::new()),
                ("c".into(), "1".into()),
            ]),
        });
        design.add_component(part);
        let report = ensure_links(&design).unwrap_err();
        let lines: Vec<_> = report.lines().collect();
        assert_eq!(lines.len(), 6);
        assert!(lines[1].contains("component #1 (header): no KiCad link"));
        assert!(
            lines[2..]
                .iter()
                .all(|line| line.contains("component #2 `J2` (header)"))
        );
        assert!(lines[2].contains("invalid KiCad symbol identifier `bad`"));
        assert!(lines[3].contains("empty KiCad pin number for port `b`"));
        assert!(lines[4].contains("pin `1` maps to both `a` and `c`"));
        assert!(lines[5].contains("no KiCad pin mapping for port `d`"));
    }
}
