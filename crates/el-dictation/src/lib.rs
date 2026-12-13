//! Pure dictation tokenizer, normalizer, Myers aligner, and scorer (`SPEC-DCT`).

pub mod align;
pub mod normalize;
pub mod sentence_building;
pub mod tokenize;
pub mod word_session;
pub mod word_timing;

pub use align::{
    align, damerau_levenshtein, spelling_tolerance, Alignment, AlignmentStats, ExtraToken,
    RefAlignmentItem, TokenStatus, WrongKind,
};
pub use normalize::{
    normalize, PunctEquivTable, PunctuationPolicy, ScoringPolicy, DEFAULT_PUNCT_EQUIV,
};
pub use sentence_building::{check_sentence_order, scramble_tokens};
pub use tokenize::{tokenize, Token, TokenKind};
pub use word_session::{score_slot, SubmitOutcome, WordDictationState, WordSlot};
pub use word_timing::estimate_word_timings;

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn at_dct_001_tokenizes_contractions_dashes_numbers_and_abbreviations() {
        let toks = tokenize("Don't stop—it's 3,000 U.S. dollars.", "en");
        let texts: Vec<&str> = toks.iter().map(|t| t.text.as_str()).collect();
        let kinds: Vec<TokenKind> = toks.iter().map(|t| t.kind).collect();
        assert_eq!(
            texts,
            vec!["Don't", "stop", "—", "it's", "3,000", "U.S.", "dollars", "."]
        );
        assert_eq!(
            kinds,
            vec![
                TokenKind::Word,
                TokenKind::Word,
                TokenKind::Punct,
                TokenKind::Word,
                TokenKind::Number,
                TokenKind::Word,
                TokenKind::Word,
                TokenKind::Punct,
            ]
        );
    }

    #[test]
    fn at_dct_002_normalizes_apostrophes_and_case() {
        let policy = ScoringPolicy::default();
        let equiv = PunctEquivTable::parse(&policy.punct_equiv);
        assert_eq!(
            normalize("it’s", &policy, &equiv),
            normalize("It's", &policy, &equiv)
        );
    }

    #[test]
    fn at_dct_008_wrong_word_vs_spelling_and_score() {
        let res = align(
            "I have a red apple",
            "I has a red appel",
            "en",
            &ScoringPolicy::default(),
        );
        assert_eq!(res.stats.n, 5);
        assert_eq!(res.stats.c, 3);
        assert_eq!(res.stats.score, 60);
        assert!(matches!(
            res.items[1].status,
            TokenStatus::Wrong {
                kind: WrongKind::WrongWord,
                ..
            }
        ));
        assert!(matches!(
            res.items[4].status,
            TokenStatus::Wrong {
                kind: WrongKind::Spelling,
                ..
            }
        ));
    }

    #[test]
    fn at_dct_009_missing_and_extra_tokens_score() {
        let res = align(
            "she sells sea shells",
            "she sea shells shells",
            "en",
            &ScoringPolicy::default(),
        );
        assert_eq!(res.stats.c, 3);
        assert_eq!(res.stats.d, 1);
        assert_eq!(res.stats.i, 1);
        assert_eq!(res.stats.score, 60);
        assert_eq!(res.items[1].status, TokenStatus::Missing);
        assert_eq!(res.extras.len(), 1);
    }

    #[test]
    fn at_dct_010_and_011_lenient_vs_ignore_punctuation() {
        let lenient = align(
            "“Hello,” she said.",
            "\"Hello,\" she said.",
            "en",
            &ScoringPolicy::default(),
        );
        assert_eq!(lenient.stats.score, 100);

        let lenient_no_punct = align(
            "“Hello,” she said.",
            "Hello she said",
            "en",
            &ScoringPolicy::default(),
        );
        assert!(lenient_no_punct.stats.score < 100);

        let ignore_policy = ScoringPolicy {
            punctuation: PunctuationPolicy::Ignore,
            ..ScoringPolicy::default()
        };
        let ignored = align("“Hello,” she said.", "Hello she said", "en", &ignore_policy);
        assert_eq!(ignored.stats.score, 100);
    }

    #[test]
    fn estimates_proportional_word_timings() {
        let toks = tokenize("hi there", "en");
        let timings = estimate_word_timings(el_model::Ms(1000), el_model::Ms(2400), &toks);
        assert_eq!(timings.len(), 2);
        assert_eq!(timings[0].start, el_model::Ms(1000));
        assert_eq!(timings[0].end, el_model::Ms(1400));
        assert_eq!(timings[1].start, el_model::Ms(1400));
        assert_eq!(timings[1].end, el_model::Ms(2400));
        assert_eq!(timings[0].source, el_model::TimingSource::Estimated);
    }

    #[test]
    fn at_dct_003_and_004_word_dictation_out_of_order_and_mismatch() {
        let policy = ScoringPolicy::default();
        let mut state = WordDictationState::new(
            el_model::Ms(0),
            el_model::Ms(3000),
            "the cat sat on the mat",
            "en",
            &[],
            &policy,
            &|_| true,
        );
        assert_eq!(state.focus_slot, Some(0));

        // AT-DCT-003: typing "mat" fills slot 5, focus remains at 0.
        assert_eq!(
            state.submit("mat", &policy),
            SubmitOutcome::MatchedOutOfOrder { slot_index: 5 }
        );
        assert_eq!(state.focus_slot, Some(0));
        assert_eq!(state.slots[5].filled.as_deref(), Some("mat"));

        // First "the" fills slot 0, focus moves to 1 ("cat").
        assert_eq!(
            state.submit("the", &policy),
            SubmitOutcome::MatchedFocus { slot_index: 0 }
        );
        assert_eq!(state.focus_slot, Some(1));

        // AT-DCT-004: typing "catt" fails on slot 1, attempts=1, wrong_inputs=["catt"].
        assert_eq!(
            state.submit("catt", &policy),
            SubmitOutcome::Mismatch {
                slot_index: 1,
                attempts: 1,
            }
        );
        assert_eq!(state.slots[1].wrong_inputs, vec!["catt".to_string()]);

        // Second "the" fills slot 4 out-of-order.
        assert_eq!(
            state.submit("the", &policy),
            SubmitOutcome::MatchedOutOfOrder { slot_index: 4 }
        );
        assert_eq!(state.slots[4].filled.as_deref(), Some("the"));
    }

    proptest! {
        #[test]
        fn at_dct_017_proptest_alignment_invariants(
            ref_words in proptest::collection::vec("[a-z]{2,8}", 1..25),
            inp_words in proptest::collection::vec("[a-z]{2,8}", 0..25),
        ) {
            let ref_str = ref_words.join(" ");
            let inp_str = inp_words.join(" ");
            let policy = ScoringPolicy::default();

            let res = align(&ref_str, &inp_str, "en", &policy);
            prop_assert_eq!(res.stats.c + res.stats.s + res.stats.d, res.stats.n);
            prop_assert!(res.stats.score <= 100);

            let exact = align(&ref_str, &ref_str, "en", &policy);
            prop_assert_eq!(exact.stats.score, 100);
        }
    }
}
