use parser::compile;

#[test]
fn checks_guards_and_results_using_the_matched_port_type() {
    let source = "
        type Input = { analog: Number } | { digital: Bool };
        let read = (input: Input) -> match input {
            { analog } if analog > 0 -> analog + 1,
            { digital } if digital -> 1,
            other -> 0,
        }
    ";
    assert!(compile(source).is_ok());
    for (before, after) in [
        ("analog > 0", "analog"),
        ("if digital", "if digital > 0"),
        ("if digital -> 1", "if digital -> digital + 1"),
    ] {
        let invalid = source.replace(before, after);
        let errors = compile(&invalid).unwrap_err();
        assert_eq!(errors[0].diagnostic().stage, "type checking");
    }
}

#[test]
fn keeps_all_declared_types_of_a_shared_field() {
    let source = "
        type Level = { value: Number } | { value: Bool };
        type Input = Level | { missing: String };
        let accept = (value: Number | Bool) -> value;
        let read = (input: Input) -> match input {
            { value: signal } -> accept(value: signal),
            other -> 0,
        }
    ";
    assert!(compile(source).is_ok());
    for ty in ["Number", "Bool"] {
        assert!(compile(&source.replace("Number | Bool", ty)).is_err());
    }
}

#[test]
fn unknown_fields_and_unresolved_inputs_remain_permissive() {
    for source in [
        "from \"sensor.etch\" import sensor; match sensor { { reading } -> reading + 1 }",
        "let f = (x: { a: Number } | { b: Bool }) -> match x { { extra } -> extra + 1 }",
    ] {
        assert!(compile(source).is_ok());
    }
}

#[test]
fn nested_patterns_use_the_inner_field_type() {
    let source = "
        type Input = { sensor: { level: Bool } } | { analog: Number };
        let read = (input: Input) -> match input {
            { sensor: { level } } if level -> 1,
            other -> 0,
        }
    ";
    assert!(compile(source).is_ok());
    assert!(compile(&source.replace("if level", "if level + 1 > 0")).is_err());
}
