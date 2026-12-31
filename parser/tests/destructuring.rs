use parser::compile;

#[test]
fn points_to_missing_fields_and_checks_nested_tuple_lengths() {
    let source = "let bus = { pins: [1, 2] }; let { pins: [tx], ready } = bus";
    let errors = compile(source).expect_err("two incompatible bindings");
    let details: Vec<_> = errors.iter().map(|e| e.diagnostic()).collect();
    assert_eq!(details.len(), 2, "{details:?}");
    assert!(
        details.iter().any(|d| &source[d.span.clone()] == "[tx]"
            && d.message == "array pattern has length 1 but the value has length 2"),
        "{details:?}"
    );
    assert!(
        details
            .iter()
            .any(|d| &source[d.span.clone()] == "ready"
                && d.message == "object has no field `ready`"),
        "{details:?}"
    );
}

#[test]
fn rejects_missing_positions_and_preserves_partial_objects() {
    assert!(compile("let [tx, rx] = [1]").is_err());
    assert!(compile("let [{tx}] = [{rx: 2}]").is_err());
    assert!(compile("let { pins: [tx, rx] } = { pins: [1, 2], ready: true }; tx + rx").is_ok());
}

#[test]
fn leaves_runtime_choices_to_the_evaluator() {
    for source in [
        "match [1] { [tx, rx] -> tx, [tx] -> tx }",
        "match { a: 1 } { { b } -> b, { a } -> a }",
        "let f = (xs: [Number]) -> { let [a, b] = xs; a + b }",
        r#"from "board.etch" import board; let { tx } = board"#,
    ] {
        assert!(compile(source).is_ok(), "{source}");
    }
}
