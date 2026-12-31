use super::{BTreeMap, ValueType};

pub(super) fn missing(name: &str, fields: &BTreeMap<String, ValueType>) -> String {
    let mut message = format!("object has no field `{name}`");
    // Etch identifiers are ASCII. Limit edit distance work on generated names
    // and avoid guessing between short or numbered pins such as RX/TX or PA0/PA1.
    let allow_edit = (3..=64).contains(&name.len()) && !name.bytes().any(|c| c.is_ascii_digit());
    let mut close = fields.keys().filter(|field| {
        field.eq_ignore_ascii_case(name)
            || (allow_edit
                && name.len().abs_diff(field.len()) <= 1
                && !field.bytes().any(|c| c.is_ascii_digit())
                && strsim::osa_distance(field, name) == 1)
    });
    if let (Some(field), None) = (close.next(), close.next()) {
        message.push_str(&format!(". Did you mean `{field}`?"));
    } else if (1..=8).contains(&fields.len()) && fields.keys().all(|key| key.len() <= 64) {
        let available = fields
            .keys()
            .map(|key| format!("`{key}`"))
            .collect::<Vec<_>>();
        message.push_str(&format!(
            ". Available fields include {}",
            available.join(", ")
        ));
    }
    message
}

#[cfg(test)]
mod tests {
    use crate::compile;

    fn error(source: &str) -> String {
        let errors = compile(source).unwrap_err();
        assert_eq!(errors.len(), 1);
        let diagnostic = errors[0].diagnostic();
        assert_eq!(diagnostic.stage, "type checking");
        assert_eq!(
            &source[diagnostic.span],
            source.rsplit_once('.').unwrap().1.trim()
        );
        diagnostic.message
    }

    #[test]
    fn points_at_the_missing_port_in_a_nested_access() {
        let source = "let board = {bus: {clock: @, data: @}}; board.bus. clcok  ";
        assert_eq!(
            error(source),
            "object has no field `clcok`. Did you mean `clock`?"
        );
        assert!(compile(&source.replace("clcok", "clock")).is_ok());
    }

    #[test]
    fn lists_the_interface_instead_of_guessing() {
        assert_eq!(
            error("let bus = {SDA: @, SCL: @}; bus.SEL"),
            "object has no field `SEL`. Did you mean `SCL`?"
        );
        assert_eq!(
            error("let bus = {SDA: @, SCL: @}; bus.SPI"),
            "object has no field `SPI`. Available fields include `SCL`, `SDA`"
        );
        assert_eq!(
            error("let pins = {SDA: @, SCL: @}; pins.SCA"),
            "object has no field `SCA`. Available fields include `SCL`, `SDA`"
        );
        assert!(error("let bus = {TX: @}; bus.RX").ends_with("Available fields include `TX`"));
        assert!(error("let pins = {PA0: @}; pins.PA1").ends_with("Available fields include `PA0`"));
        assert!(error("let pins = {PA0: @}; pins.pa0").ends_with("Did you mean `PA0`?"));
    }

    #[test]
    fn avoids_dumping_large_pin_maps() {
        assert_eq!(
            error(
                "let pins = {a: @, b: @, c: @, d: @, e: @, f: @, g: @, h: @, i: @}; pins.missing"
            ),
            "object has no field `missing`"
        );
    }
}
