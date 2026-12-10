use super::{Value, value};

#[test]
fn display_and_clipboard_preserve_exact_values() {
    let long = "  текст\n".repeat(100);
    let number = "123456789012345678901234567890.00100";
    for (field, expected) in [
        (Value::Text(long.clone()), long.as_str()),
        (Value::Text(" \t".into()), " \t"),
        (Value::Text(String::new()), ""),
        (Value::Decimal(number.into()), number),
        (Value::Integer("000123".into()), "000123"),
        (Value::Null, "NULL"),
        (Value::Binary(vec![0, 15, 160, 255]), "000fa0ff"),
        (Value::List(vec!["A".into(), "Б".into()]), "A, Б"),
    ] {
        let displayed = value(&field);
        assert_eq!(displayed, expected);
        assert_eq!(displayed.into_owned(), expected);
    }
}
