use super::*;

#[test]
fn exports_connected_ports_without_installed_libraries() {
    let directory = TempDirectory::new();
    let file = directory.0.join("pins.etch");
    let output = directory.0.join("pins.csv");
    fs::write(
        &file,
        r#"
        let circuit = () -> {
            let a = use_node();
            let b = use_node();
            use_symbol(kind: "sender", label: "A,1", ports: { a }, kicad: {
                symbol: "Fixture:Sender", footprint: "", pins: { a: "A7" },
            });
            use_symbol(kind: "receiver", ports: { b });
            a <- b;
            net(label: "DATA", node: b);
        };
        circuit();
    "#,
    )
    .unwrap();
    let run = || {
        execute(
            Cli::try_parse_from([
                "etch",
                "export",
                "netlist",
                file.to_str().unwrap(),
                "-o",
                output.to_str().unwrap(),
            ])
            .unwrap(),
        )
        .unwrap();
        fs::read_to_string(&output).unwrap()
    };
    let csv = run();
    assert_eq!(csv, run());
    let mut lines = csv.lines();
    assert_eq!(
        lines.next(),
        Some("component,section,kind,label,port,pin,root,net")
    );
    let sender = lines.find(|line| line.contains(",sender,")).unwrap();
    let root = sender.split(',').nth_back(1).unwrap();
    assert!(sender.ends_with(&format!(",sender,\"A,1\",a,A7,{root},DATA")));
    assert!(lines.any(|line| line.ends_with(&format!(",receiver,,b,,{root},DATA"))));
}
