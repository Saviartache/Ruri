use super::*;

#[test]
fn exercise_language_is_independent_of_display_language() {
    for (choice, expected) in [("English", EN), ("Русский", RU)] {
        let settings = Settings::from([
            ("language".into(), choice.into()),
            ("custom".into(), "Мой текст · My text".into()),
        ]);
        let samples = exercises(&settings).unwrap();
        assert_eq!(samples[0], "Мой текст · My text");
        assert_eq!(&samples[1..], expected);
    }
}
