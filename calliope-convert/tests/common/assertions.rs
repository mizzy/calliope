use calliope_convert::Conversion;

pub fn assert_whole_path(result: &Conversion) {
    assert_eq!(
        result
            .segments
            .iter()
            .map(|segment| segment.candidates[0].as_str())
            .collect::<String>(),
        result.candidates[0]
    );
}
