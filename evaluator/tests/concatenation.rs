use evaluator::{SourceProvider, Value, evaluate};

struct Program<'a>(&'a str);

impl SourceProvider for Program<'_> {
    fn main_file(&self) -> &str {
        "main.etch"
    }

    fn get_file(&self, _: &str) -> Option<&str> {
        Some(self.0)
    }
}

#[test]
fn composes_signal_names_and_pin_lists_in_order() {
    let source = r#"
        let prefix = "µC";
        let group = (data: [String]) -> [prefix + "_CLK"] + data + ["EN"];
        group(data: ["D0"] + ["D1"]);
        [] + [[1]] + [];
        "a" + "" + "b"
    "#;
    use Value::*;
    assert_eq!(
        evaluate(&Program(source)).unwrap().values,
        vec![
            Array(vec![
                String("µC_CLK".into()),
                String("D0".into()),
                String("D1".into()),
                String("EN".into())
            ]),
            Array(vec![Array(vec![Number(1.0)])]),
            String("ab".into()),
        ]
    );
}

#[test]
fn preserves_position_and_width_of_fixed_arrays() {
    let check = |args: &str| {
        parser::compile(&format!("let f = (x: (String, Bool)) -> x; f(x: {args})")).is_ok()
    };
    assert!(check(r#"["CLK"] + [true]"#));
    assert!(!check(r#"[true] + ["CLK"]"#));
    assert!(!check(r#"["CLK"] + [true, true]"#));
}

#[test]
fn retains_all_possible_element_types_for_dynamic_arrays() {
    let check = |ty: &str| {
        parser::compile(&format!(
            "let pair = (a: [String], b: [Bool]) -> a + b; let f = (x: [{ty}]) -> x; f(x: pair(a: [], b: [true]))"
        )).is_ok()
    };
    assert!(check("String | Bool"));
    assert!(!check("String"));
    assert!(!check("Bool"));
}

#[test]
fn rejects_implicit_conversions() {
    for expr in [r#""pin" + 3"#, r#"[] + "pin""#, "[1] + 2", "[1] - [2]"] {
        assert!(parser::compile(expr).is_err(), "{expr}");
    }
}

#[test]
fn reuses_the_original_nodes_and_keeps_the_input_array() {
    let source = r#"
        let Pin = () -> use_node();
        let clock = Pin();
        let data = [Pin(), Pin()];
        let enable = Pin();
        let pins = [clock] + data + [enable];
        let [c, d0, d1, e] = pins;
        c == clock;
        [d0, d1] == data;
        e == enable
    "#;
    assert_eq!(
        evaluate(&Program(source)).unwrap().values,
        vec![Value::Boolean(true); 3]
    );
}
