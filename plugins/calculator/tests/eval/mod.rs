use super::*;

#[test]
fn precedence_units_and_input_limits() {
    for (input, output) in [
        ("2 + 3 * 4", "14"),
        ("-2^2", "-4"),
        ("2^3^2", "512"),
        ("sqrt(81) + abs(-2)", "11"),
        ("200 × 15%", "30"),
        ("0,1 + 0.2", "0.3"),
        ("1.5rem", "24 px"),
        ("48 px to em", "3 em"),
        ("48 px в em", "3 em"),
        ("#abc", "rgb(170, 187, 204)"),
        ("rgb(0, 5, 255)", "#0005FF"),
    ] {
        assert_eq!(
            calculate(input, 16., true).as_deref(),
            Some(output),
            "{input}"
        );
    }
    for bad in [
        "12",
        "foo()",
        "1/0",
        "2+",
        "1 2",
        "1e999",
        "sqrt(-2)",
        "rgb(300,0,0)",
        "#ф00",
    ] {
        assert_eq!(calculate(bad, 16., true), None, "{bad}");
    }
    assert!(calculate(&"-".repeat(512), 16., true).is_none());
    assert!(calculate("#ABC", 16., false).is_none());
    assert_eq!(calculate("2em", 18., true).as_deref(), Some("36 px"));
}
