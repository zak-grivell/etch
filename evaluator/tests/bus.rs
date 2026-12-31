use evaluator::{RunError, SourceProvider, Value, check, evaluate};

struct Program(&'static str);
impl SourceProvider for Program {
    fn main_file(&self) -> &str {
        "bus.etch"
    }
    fn get_file(&self, _: &str) -> Option<&str> {
        Some(self.0)
    }
}

#[test]
fn wiring_pairs_lanes_and_returns_the_left_bus() {
    let result = evaluate(&Program(
        "
        let a = [@, @]; let b = [@, @]; let c = [@, @];
        a <- b <- c; a; b; c
    ",
    ))
    .unwrap();
    let [joined, a, b, c] = result.values.as_slice() else {
        panic!()
    };
    assert_eq!(joined, a);
    let roots = result.design().electrical_roots();
    let lanes = |bus: &Value| {
        let Value::Array(items) = bus else { panic!() };
        items
            .iter()
            .map(|v| {
                let Value::Node(node) = v else { panic!() };
                roots[&node.id()]
            })
            .collect::<Vec<_>>()
    };
    assert_ne!(lanes(a)[0], lanes(a)[1]);
    assert_eq!(lanes(a), lanes(b));
    assert_eq!(lanes(a), lanes(c));
}

#[test]
fn rejects_bad_shapes_before_evaluation() {
    for (source, reason) in [
        ("[@, @] <- [@]", "left has 2 lanes, right has 1"),
        ("[@] <- @", "two nodes or two flat arrays"),
        ("@ <- [@]", "two nodes or two flat arrays"),
        ("[@, 2] <- [@, @]", "left bus element at index 1"),
        ("[@] <- [[@]]", "right bus element at index 0"),
        ("let f = (a: [Number]) -> a <- [@]", "flat arrays of nodes"),
    ] {
        let error = check(&Program(source)).unwrap_err();
        assert!(
            matches!(error, RunError::Compilation { .. }) && error.to_string().contains(reason),
            "{source}: {error}"
        );
    }
}

#[test]
fn checks_unsized_parameters_when_called() {
    let program = Program("let f = (a: [Node], b: [Node]) -> a <- b; f(a: [@], b: [@, @])");
    check(&program).unwrap();
    let RunError::Evaluation(error) = evaluate(&program).unwrap_err() else {
        panic!()
    };
    assert!(error.message.contains("left has 1 lanes, right has 2"));
    let output = evaluate(&Program(
        "let f = (a: [Node], b: [Node]) -> a <- b; f(a: [], b: [])",
    ))
    .unwrap();
    assert_eq!(output.values, vec![Value::Array(vec![])]);
}
