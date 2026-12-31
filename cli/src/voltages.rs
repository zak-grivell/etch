use evaluator::{EvaluationOutput, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn readings(output: &EvaluationOutput) -> impl Iterator<Item = String> {
    let design = output.design();
    let roots = design.electrical_roots();
    let mut names = BTreeMap::<_, BTreeSet<String>>::new();
    // A label may be on a different node from the one being measured.
    for (label, nodes) in design.net_labels {
        if !label.trim().is_empty() {
            for node in nodes {
                names.entry(roots[&node]).or_default().insert(label.clone());
            }
        }
    }
    if let Some(Value::Object(fields)) = output.rendered_component() {
        for (field, value) in fields {
            if let Value::Node(node) = value {
                names.entry(roots[&node.id()]).or_default().insert(field);
            }
        }
    }
    output
        .circuit
        .node_voltages()
        .into_iter()
        .map(move |(id, voltage)| {
            let mut line = format!("node {id}: {voltage} V");
            if let Some(aliases) = names.get(&roots[&id]) {
                // Debug-quote each name to keep embedded control characters off the terminal.
                line.push_str(&format!(" {:?}", aliases.iter().collect::<Vec<_>>()));
            }
            line
        })
}

#[cfg(test)]
mod tests {
    use crate::{Cli, Command, execute};

    #[test]
    fn names_connected_nodes_without_changing_numeric_readings() {
        let lines = execute(Cli {
            command: Command::Simulate {
                file: concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../examples/voltage_divider.etch"
                )
                .into(),
                steps: 1,
                delta_time: 0.001,
            },
        })
        .unwrap();
        assert_eq!(lines[5], r#"node 5: 2.5 V ["output"]"#);
        assert_eq!(lines[6], r#"node 6: 2.5 V ["output"]"#);
    }

    #[test]
    fn keeps_aliases_distinct_and_unnamed_nodes_plain() {
        struct Bench;
        impl evaluator::SourceProvider for Bench {
            fn main_file(&self) -> &str {
                "main.etch"
            }
            fn get_file(&self, _: &str) -> Option<&str> {
                Some(
                    r#"
                    let Pin = () -> use_node();
                    let signal = Pin();
                    net(label: "out", node: signal);
                    net(label: "line\nbreak", node: signal);
                    render(component: { out: signal })
                "#,
                )
            }
        }
        let output = evaluator::evaluate(&Bench).unwrap();
        let lines: Vec<_> = super::readings(&output).collect();
        assert_eq!(
            lines,
            ["node 1: 0 V", r#"node 2: 0 V ["line\nbreak", "out"]"#]
        );
    }
}
