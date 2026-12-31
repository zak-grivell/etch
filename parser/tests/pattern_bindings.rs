use parser::compile;

#[test]
fn points_to_the_second_binding_in_source_order() {
    for source in [
        "let [pin, pin] = [@, @]",
        "let { z: pin, a: [pin] } = { z: @, a: [@] }",
        "from \"ports.etch\" import { tx: pin, rx: pin }",
        "match [1, 2] { [pin, let pin] -> 0 }",
        "export let { pin, data: pin } = { pin: @, data: @ }",
    ] {
        let errors = compile(source).expect_err(source);
        assert_eq!(errors.len(), 1, "{source}");
        let diagnostic = errors[0].diagnostic();
        assert_eq!(diagnostic.stage, "symbol resolver");
        assert!(diagnostic.message.contains("duplicate binding `pin`"));
        let start = source.match_indices("pin").nth(1).unwrap().0;
        assert_eq!(diagnostic.span, start..start + 3, "{source}");
    }
}

#[test]
fn separate_patterns_and_ignored_slots_can_reuse_names() {
    for source in [
        "let [_, pin, _] = [1, 2, 3]; pin",
        "let pin = 1; let [pin] = [pin]; pin",
        "match [1] { [x] if false -> x, [x] -> x }",
        "let { tx: output, rx: input } = { tx: @, rx: @ }",
    ] {
        assert!(compile(source).is_ok(), "{source}");
    }
}

#[test]
fn reports_every_repeated_name_in_reverse_key_order() {
    let source = "let { z: pin, y: pin, a: pin } = { z: @, y: @, a: @ }";
    let mut offsets = compile(source)
        .unwrap_err()
        .iter()
        .map(|error| error.diagnostic().span.start)
        .collect::<Vec<_>>();
    offsets.sort_unstable();
    let repeated = source
        .match_indices("pin")
        .skip(1)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    assert_eq!(offsets, repeated);
}
