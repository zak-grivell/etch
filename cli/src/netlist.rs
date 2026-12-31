use super::{CliError, evaluate_file, validate_output_extension, write_file};
use std::path::Path;

pub(super) fn export(file: &Path, output: &Path) -> Result<Vec<String>, CliError> {
    validate_output_extension(output, "csv", "netlist")?;
    let design = evaluate_file(file)?.design();
    let roots = design.electrical_roots();
    let names = design.net_names();
    let mut csv = String::from("component,section,kind,label,port,pin,root,net\r\n");
    for (index, component) in design.components.iter().enumerate() {
        let id = (index + 1).to_string();
        for (port, node) in &component.ports {
            let root = roots[node];
            let pin = component
                .kicad
                .as_ref()
                .and_then(|link| link.pins.get(port));
            row(
                &mut csv,
                &[
                    &id,
                    component.section.as_deref().unwrap_or_default(),
                    &component.kind,
                    component.label.as_deref().unwrap_or_default(),
                    port,
                    pin.map(String::as_str).unwrap_or_default(),
                    &root.to_string(),
                    &names[&root],
                ],
            );
        }
    }
    write_file(output, &csv)?;
    Ok(vec![format!("wrote netlist to {}", output.display())])
}

fn row(csv: &mut String, fields: &[&str]) {
    for (index, field) in fields.iter().enumerate() {
        if index != 0 {
            csv.push(',');
        }
        if field.contains([',', '"', '\r', '\n']) {
            csv.push('"');
            csv.push_str(&field.replace('"', "\"\""));
            csv.push('"');
        } else {
            csv.push_str(field);
        }
    }
    csv.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_delimiters_and_embedded_lines() {
        let mut csv = String::new();
        row(&mut csv, &["R,1", "a\"b", "x\ny", ""]);
        assert_eq!(csv, "\"R,1\",\"a\"\"b\",\"x\ny\",\r\n");
    }
}
