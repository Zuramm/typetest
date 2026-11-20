#[macro_export]
macro_rules! inputs {
    (@single $c:literal) => {
        inputs!(@literal $c)
    };
    (@single delete_letter) => {
        vec![$crate::input::Input::DeleteLetter]
    };
    (@single delete_word) => {
        inputs!(@delete_word Text, false)
    };
    (@single delete_word_punct) => {
        inputs!(@delete_word Text, true)
    };
    (@single delete_word_expected) => {
        inputs!(@delete_word Expected, false)
    };
    (@single delete_word_expected_punct) => {
        inputs!(@delete_word Expected, true)
    };

    (@delete_word $mode:ident, $stop:literal) => {
        vec![$crate::input::Input::DeleteWord($crate::input::DeleteWord {
            mode: $crate::input::DeleteWordMode::$mode,
            stop_at_punctuation: $stop,
        })]
    };

    (@literal $s:expr) => {{
        let s: &str = $s;
        s.chars()
            .map($crate::input::Input::Character)
            .collect::<Vec<_>>()
    }};

    () => {
        Vec::<$crate::input::Input>::new()
    };

    ($($input:tt),* $(,)?) => {{
        let mut result = Vec::new();
        $(
            result.extend(inputs!(@single $input));
        )*
        result
    }};
}

#[macro_export]
macro_rules! kinds {
    () => {
        Vec::<$crate::input::InputKind>::new()
    };

    ($($symbol:tt)*) => {
        vec![
            $(
                match stringify!($symbol) {
                    "&" => $crate::input::InputKind::Incorrect,
                    "+" => $crate::input::InputKind::Additional,
                    "-" => $crate::input::InputKind::Missed,
                    _ => $crate::input::InputKind::Correct,
                }
            ),*
        ]
    };
}

#[macro_export]
macro_rules! timestamps {
    () => {{
        let start = std::time::Instant::now();
        vec![start]
    }};

    (@build_durations $durations:ident) => {};

    (@build_durations $durations:ident, $count:literal * $duration:literal $(, $($rest:tt)*)?) => {
        for _ in 0..$count {
            $durations.push($duration);
        }
        timestamps!(@build_durations $durations $(, $($rest)*)?);
    };

    (@build_durations $durations:ident, $duration:literal $(, $($rest:tt)*)?) => {
        $durations.push($duration);
        timestamps!(@build_durations $durations $(, $($rest)*)?);
    };

    ($($input:tt)*) => {{
        let start = std::time::Instant::now();
        let mut durations = Vec::new();
        timestamps!(@build_durations durations, $($input)*);
        let mut result = vec![start];
        let mut current = start;
        for duration in durations {
            current += std::time::Duration::from_millis(duration);
            result.push(current);
        }
        result
    }};
}
