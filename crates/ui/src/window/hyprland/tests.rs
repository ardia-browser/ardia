use std::io::ErrorKind;

use super::{NO_FOCUS_RULES, send_rule};

#[test]
fn every_rule_sequence_stops_at_the_first_success_even_after_a_timeout() {
    for mut outcomes in 0..3_usize.pow(NO_FOCUS_RULES.len() as u32) {
        let answers = NO_FOCUS_RULES.map(|_| {
            let answer = outcomes % 3;
            outcomes /= 3;
            answer
        });
        let mut calls = 0;
        let result = send_rule(|rule| {
            assert_eq!(rule, NO_FOCUS_RULES[calls]);
            let answer = answers[calls];
            calls += 1;
            match answer {
                0 => Err(ErrorKind::TimedOut.into()),
                1 => Ok(false),
                _ => Ok(true),
            }
        });
        let success = answers.iter().position(|answer| *answer == 2);
        assert_eq!(result.is_ok(), success.is_some(), "{answers:?}");
        assert_eq!(calls, success.map_or(answers.len(), |index| index + 1));
        if let Err(message) = result {
            assert_eq!(message.split("; ").count(), answers.len());
        }
    }
}

#[test]
fn the_signature_names_one_runtime_subdirectory() {
    for invalid in ["", ".", "..", "/tmp", "a/", "a/b", "../other"] {
        assert!(!super::valid_signature(invalid.as_ref()));
    }
    assert!(super::valid_signature("abc123_12345_67890".as_ref()));
}
