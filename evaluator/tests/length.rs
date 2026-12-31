use evaluator::{SourceProvider, Value, evaluate};

struct Program<'a>(&'a str);
impl SourceProvider for Program<'_> {
    fn main_file(&self) -> &str {
        "width.etch"
    }
    fn get_file(&self, _: &str) -> Option<&str> {
        Some(self.0)
    }
}

#[test]
fn counts_top_level_elements_and_typed_bus_widths() {
    let source = r#"
        let check_bus = (pins: [Node], expected: Number) -> {
            assert(condition: len(values: pins) == expected);
            return len(values: pins)
        };
        let pins = [@, @, @, @];
        check_bus(pins: pins, expected: 4);
        len(values: []);
        len(values: [true, 3, "a", [1, 2]]);
        len(values: [ground, ground])
    "#;
    assert_eq!(
        evaluate(&Program(source)).unwrap().values,
        vec![
            Value::Number(4.0),
            Value::Number(0.0),
            Value::Number(4.0),
            Value::Number(2.0)
        ]
    );
}

#[test]
fn aliases_and_shadowing_use_the_resolved_function() {
    let source = r#"
        let width = len;
        let len = (name: String) -> name;
        width(values: [1, 2]);
        len(name: "local")
    "#;
    assert_eq!(
        evaluate(&Program(source)).unwrap().values,
        vec![Value::Number(2.0), Value::String("local".into())]
    );
}

#[test]
fn checks_the_signature_before_evaluation() {
    for source in [
        "len()",
        "len(value: [])",
        "len(values: [], other: 1)",
        "len(values: 42)",
        "len(values: \"text\")",
        "let width = len; width(values: true)",
        "!len(values: [])",
    ] {
        assert!(parser::compile(source).is_err(), "{source}");
    }
}

#[test]
fn dynamically_typed_non_arrays_still_fail_at_runtime() {
    let result = evaluate(&Program("len(values: use_node)"));
    assert!(matches!(result, Err(evaluator::RunError::Evaluation(e))
        if e.message.contains("must be an array")));
}
