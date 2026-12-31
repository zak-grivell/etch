use evaluator::{Value, evaluate_typed};
use parser::compile;

#[test]
fn reads_shared_fields_after_a_choice_without_losing_the_specific_fields() {
    let source = r#"
        let read = (enabled: Bool) -> {
            let part = match enabled {
                true -> { bus: { signal: 5, clock: true }, enable: true },
                false -> { bus: { signal: 0, reset: false }, ready: false },
            };
            part.bus.signal + 1
        };
        [read(enabled: true), read(enabled: false)]
    "#;
    let programs = compile(source).unwrap_or_else(|errors| panic!("{:?}", errors[0].diagnostic()));
    assert_eq!(
        evaluate_typed(&programs).unwrap().values,
        [Value::Array(vec![Value::Number(6.0), Value::Number(1.0)])]
    );
}

#[test]
fn preserves_all_possible_types_of_a_shared_field() {
    let source = "
        type Input = { value: Number } | { value: Bool };
        let read = (input: Input) -> input.value;
        let accept = (v: Number | Bool) -> v;
        accept(v: read(input: { value: true }))
    ";
    assert!(compile(source).is_ok());
    assert!(compile(&source.replace("v: Number | Bool", "v: Number")).is_err());
    assert!(compile(&source.replace("v: Number | Bool", "v: Bool")).is_err());
}

#[test]
fn requires_the_field_on_every_alternative() {
    for other in ["{ reset: Node }", "Number", "None"] {
        let source =
            format!("type Part = {{ out: Node }} | {other}; let read = (part: Part) -> part.out");
        let errors = compile(&source).unwrap_err();
        let diagnostic = errors[0].diagnostic();
        assert_eq!(&source[diagnostic.span], "out");
        assert!(diagnostic.message.contains("field `out`"));
        assert!(diagnostic.message.contains("every"));
    }
}

#[test]
fn nested_choices_check_the_inner_alternatives() {
    let source = "
        type Sensor = { output: Node, alert: Node } | { output: Node, reset: Node };
        type Device = Sensor | { output: Node };
        let read = (part: Device) -> part.output
    ";
    assert!(compile(source).is_ok());
    assert!(compile(&source.replace("output: Node, reset", "other: Node, reset")).is_err());
}
