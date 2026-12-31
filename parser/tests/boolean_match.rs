use parser::compile;

#[test]
fn missing_boolean_case_cannot_supply_a_definite_number() {
    let source = "let level = (high: Bool) -> match high { true -> 5 };
                  let consume = (value: Number) -> value;
                  consume(value: level(high: false))";
    let errors = compile(source).unwrap_err();
    assert_eq!(errors.len(), 1);
    let diagnostic = errors[0].diagnostic();
    assert_eq!(diagnostic.stage, "type checking");
    assert_eq!(&source[diagnostic.span], "level(high: false)");
    assert!(
        diagnostic
            .message
            .contains("argument `value` may have no value")
    );
}

#[test]
fn conditional_or_duplicate_arms_do_not_guarantee_coverage() {
    for source in [
        "let x = false; let n = match x { true if false -> 1, false -> 0 }; n + 1",
        "let x = false; let n = match x { if x -> 1, false -> 0 }; n + 1",
        "let n = match 2 > 1 { false -> 0, false -> 1 }; n + 1",
        "let n = match false { true -> 0 }; n + 1",
    ] {
        let errors = compile(source).unwrap_err();
        assert!(errors[0].diagnostic().message.contains("invalid operands"));
    }
}

#[test]
fn partial_matches_allow_side_effects_and_optional_values() {
    for source in [
        "let x = false; match x { true -> use_node() }",
        "let f = (x: Number?) -> x; let high = false; f(x: match high { true -> 5 })",
    ] {
        assert!(compile(source).is_ok(), "{source}");
    }
}

#[test]
fn preserves_complete_matches_and_non_boolean_inference() {
    for source in [
        "let x = false; let n = match x { false -> 0, true -> 1 }; n + 1",
        "let x = false; let n = match x { true if x -> 1, let other -> 0 }; n + 1",
        "let x = true; let n = match x { if true -> 0 }; n + 1",
        "let n = match true { true -> 1 }; n + 1",
        "let n = match 1 { 1 -> 1 }; n + 1",
        "from \"parts.etch\" import { x }; let n = match x { true -> 1 }; n + 1",
    ] {
        assert!(compile(source).is_ok(), "{source}");
    }
}
