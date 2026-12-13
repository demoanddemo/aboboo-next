//! Pure-domain dictation error attribution & phonetic boundary diagnosis (`SPEC-DIAG`).

use el_dictation::{Alignment, TokenStatus, WrongKind};
use serde::{Deserialize, Serialize};

/// Default user vocabulary size (`DIAG-002`).
pub const DEFAULT_VOCAB_SIZE: u32 = 5_000;

/// Four mutually exclusive error categories (`DIAG-001`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCategory {
    /// Spelling error (not another valid dictionary word / homophone).
    Spelling,
    /// Inflection mismatch or closed-class function word.
    MorphologyOrFunction,
    /// Reference word outside user's known vocabulary range.
    Vocab,
    /// Known content word misheard (default phonetic perception class).
    PhoneticPerception,
}

/// Connected-speech phonetic phenomenon tags (`DIAG-003`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PhoneticTag {
    /// Consonant + vowel linking across word boundary.
    Linking,
    /// Intervocalic `/t/` or `/d/` flapping.
    Flapping,
    /// Closed-class function word weak form.
    WeakForm,
    /// Word-final `/t/` or `/d/` elision before consonant.
    Elision,
    /// Palatal assimilation (`/d/ + /j/`, `/t/ + /j/`).
    Assimilation,
}

/// Diagnosed error item (`SPEC-DIAG`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosedItem {
    /// Reference token text.
    pub reference: String,
    /// User-typed token text (`None` if missing).
    pub typed: Option<String>,
    /// Attributed error category.
    pub category: ErrorCategory,
    /// Detected phonetic boundary tags.
    pub phonetic_tags: Vec<PhoneticTag>,
}

/// Full diagnosis summary with counts and one actionable next step (`DIAG-004`, `DIAG-005`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosisReport {
    /// Count of spelling errors.
    pub spelling_count: usize,
    /// Count of morphology / function-word errors.
    pub morphology_count: usize,
    /// Count of unknown vocabulary errors.
    pub vocab_count: usize,
    /// Count of phonetic perception errors.
    pub phonetic_count: usize,
    /// Individual diagnosed error items.
    pub items: Vec<DiagnosedItem>,
    /// Human-readable recommendation message (`DIAG-005`).
    pub recommendation: String,
    /// Action identifier for UI button (`"practice_speaking"` | `"add_vocab"` | `"replay_slow"`).
    pub recommended_action: String,
}

const FUNCTION_WORDS: &[&str] = &[
    "a", "an", "the", "in", "on", "at", "to", "for", "of", "with", "by", "from", "as", "is", "am",
    "are", "was", "were", "be", "been", "being", "have", "has", "had", "do", "does", "did", "will",
    "would", "can", "could", "may", "might", "shall", "should", "must", "i", "you", "he", "she",
    "it", "we", "they", "me", "him", "her", "us", "them", "my", "your", "his", "its", "our",
    "their", "this", "that", "these", "those", "and", "or", "but", "if", "so", "than",
];

fn is_function_word(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    FUNCTION_WORDS.contains(&lower.as_str())
}

fn same_stem(a: &str, b: &str) -> bool {
    let la = a.to_ascii_lowercase();
    let lb = b.to_ascii_lowercase();
    if la == lb {
        return true;
    }
    let strip = |s: &str| -> String {
        for suf in ["ing", "ied", "ies", "ed", "es", "s"] {
            if let Some(stem) = s.strip_suffix(suf) {
                if stem.len() >= 3 {
                    return stem.to_string();
                }
            }
        }
        s.to_string()
    };
    strip(&la) == strip(&lb)
}

fn is_vowel(c: char) -> bool {
    matches!(c.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u')
}

fn detect_phonetic_tags(
    prev: Option<&str>,
    cur: &str,
    next: Option<&str>,
    is_func: bool,
) -> Vec<PhoneticTag> {
    let mut tags = Vec::new();
    let cur_l = cur.to_ascii_lowercase();
    if is_func {
        tags.push(PhoneticTag::WeakForm);
    }
    if let (Some(first), Some(prev_last)) = (
        cur_l.chars().next(),
        prev.and_then(|p| p.to_ascii_lowercase().chars().last()),
    ) {
        if !is_vowel(prev_last) && is_vowel(first) {
            tags.push(PhoneticTag::Linking);
        }
        if matches!(prev_last, 't' | 'd') && first == 'y' {
            tags.push(PhoneticTag::Assimilation);
        }
    }
    if let (Some(last), Some(next_first)) = (
        cur_l.chars().last(),
        next.and_then(|n| n.to_ascii_lowercase().chars().next()),
    ) {
        if !is_vowel(last) && is_vowel(next_first) && !tags.contains(&PhoneticTag::Linking) {
            tags.push(PhoneticTag::Linking);
        }
        if matches!(last, 't' | 'd') && is_vowel(next_first) {
            tags.push(PhoneticTag::Flapping);
        }
        if matches!(last, 't' | 'd') && !is_vowel(next_first) {
            tags.push(PhoneticTag::Elision);
        }
        if matches!(last, 't' | 'd')
            && next_first == 'y'
            && !tags.contains(&PhoneticTag::Assimilation)
        {
            tags.push(PhoneticTag::Assimilation);
        }
    }
    tags
}

/// Runs four-category error attribution & phonetic boundary tagging (`DIAG-001`–`DIAG-005`).
pub fn diagnose_alignment<F1, F2, F3>(
    alignment: &Alignment,
    vocab_size: u32,
    freq_rank_of: F1,
    is_dict_word: F2,
    is_low_vocab: F3,
) -> DiagnosisReport
where
    F1: Fn(&str) -> Option<u32>,
    F2: Fn(&str) -> bool,
    F3: Fn(&str) -> bool,
{
    let mut spelling_count = 0_usize;
    let mut morphology_count = 0_usize;
    let mut vocab_count = 0_usize;
    let mut phonetic_count = 0_usize;
    let mut items = Vec::new();
    let mut weak_count = 0_usize;
    let mut link_count = 0_usize;

    for (idx, item) in alignment.items.iter().enumerate() {
        let (typed_opt, wrong_kind) = match &item.status {
            TokenStatus::Correct => continue,
            TokenStatus::Missing => (None, None),
            TokenStatus::Wrong { typed, kind } => (Some(typed.clone()), Some(*kind)),
        };

        let ref_word = item.reference.text.as_str();
        let is_func = is_function_word(ref_word);

        let category = if let (Some(typed), Some(WrongKind::Spelling)) = (&typed_opt, wrong_kind) {
            if !is_dict_word(typed) {
                ErrorCategory::Spelling
            } else if is_func || same_stem(ref_word, typed) {
                ErrorCategory::MorphologyOrFunction
            } else if is_low_vocab(ref_word)
                || freq_rank_of(ref_word).is_some_and(|rank| rank > vocab_size)
            {
                ErrorCategory::Vocab
            } else {
                ErrorCategory::PhoneticPerception
            }
        } else if is_func || typed_opt.as_deref().is_some_and(|t| same_stem(ref_word, t)) {
            ErrorCategory::MorphologyOrFunction
        } else if is_low_vocab(ref_word)
            || freq_rank_of(ref_word).is_some_and(|rank| rank > vocab_size)
        {
            ErrorCategory::Vocab
        } else {
            ErrorCategory::PhoneticPerception
        };

        let phonetic_tags = if matches!(
            category,
            ErrorCategory::MorphologyOrFunction | ErrorCategory::PhoneticPerception
        ) {
            let prev = idx
                .checked_sub(1)
                .and_then(|i| alignment.items.get(i))
                .map(|x| x.reference.text.as_str());
            let next = alignment
                .items
                .get(idx + 1)
                .map(|x| x.reference.text.as_str());
            detect_phonetic_tags(prev, ref_word, next, is_func)
        } else {
            Vec::new()
        };

        if phonetic_tags.contains(&PhoneticTag::WeakForm) {
            weak_count += 1;
        }
        if phonetic_tags.contains(&PhoneticTag::Linking) {
            link_count += 1;
        }

        match category {
            ErrorCategory::Spelling => spelling_count += 1,
            ErrorCategory::MorphologyOrFunction => morphology_count += 1,
            ErrorCategory::Vocab => vocab_count += 1,
            ErrorCategory::PhoneticPerception => phonetic_count += 1,
        }

        items.push(DiagnosedItem {
            reference: item.reference.text.clone(),
            typed: typed_opt,
            category,
            phonetic_tags,
        });
    }

    let (recommendation, recommended_action) = build_recommendation(
        items.is_empty(),
        spelling_count,
        morphology_count,
        vocab_count,
        phonetic_count,
        weak_count,
        link_count,
    );

    DiagnosisReport {
        spelling_count,
        morphology_count,
        vocab_count,
        phonetic_count,
        items,
        recommendation,
        recommended_action,
    }
}

fn build_recommendation(
    no_errors: bool,
    spelling_count: usize,
    morphology_count: usize,
    vocab_count: usize,
    phonetic_count: usize,
    weak_count: usize,
    link_count: usize,
) -> (String, String) {
    if no_errors {
        (
            "本句全部正确，可继续跟读巩固语调。".to_string(),
            "practice_speaking".to_string(),
        )
    } else if vocab_count >= phonetic_count && vocab_count >= morphology_count && vocab_count > 0 {
        (
            format!("有 {vocab_count} 个超出当前词汇量的生词，建议加入生词本并重听。"),
            "add_vocab".to_string(),
        )
    } else if weak_count > 0 && weak_count >= link_count {
        (
            format!("这 {weak_count} 处功能词弱读未听出，建议慢速复听并去口语跟读弱读句。"),
            "practice_speaking".to_string(),
        )
    } else if link_count > 0 {
        (
            format!("检测到 {link_count} 处词边界连读，建议用 0.75x 慢速重听并影子跟读。"),
            "replay_slow".to_string(),
        )
    } else if phonetic_count > 0 {
        (
            format!("有 {phonetic_count} 处认识的词未听出，建议慢速重听并跟读强化语音感知。"),
            "replay_slow".to_string(),
        )
    } else {
        (
            format!(
                "主要为 {spelling_count} 处拼写或 {morphology_count} 处词形细节，建议复核拼写。"
            ),
            "replay_slow".to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use el_dictation::{align, ScoringPolicy};

    #[test]
    fn at_diag_001_004_classifies_errors_and_tags_phenomena() {
        let policy = ScoringPolicy::default();
        // AT-DIAG-001: homophone there/their -> PhoneticPerception, not Spelling
        let al1 = align("there is", "their is", "en", &policy);
        let r1 = diagnose_alignment(
            &al1,
            DEFAULT_VOCAB_SIZE,
            |_| Some(100),
            |w| w.eq_ignore_ascii_case("their"),
            |_| false,
        );
        assert_eq!(r1.items.len(), 1);
        assert_eq!(r1.items[0].category, ErrorCategory::PhoneticPerception);

        // AT-DIAG-002: morphology walk/walked -> MorphologyOrFunction
        let al2 = align("she walked", "she walk", "en", &policy);
        let r2 = diagnose_alignment(&al2, DEFAULT_VOCAB_SIZE, |_| Some(200), |_| true, |_| false);
        assert_eq!(r2.items[0].category, ErrorCategory::MorphologyOrFunction);

        // AT-DIAG-003: rank > 5000 -> Vocab
        let al3 = align("ephemeral", "", "en", &policy);
        let r3 = diagnose_alignment(&al3, 5_000, |_| Some(12_000), |_| true, |_| false);
        assert_eq!(r3.items[0].category, ErrorCategory::Vocab);
        assert_eq!(r3.recommended_action, "add_vocab");

        // AT-DIAG-004: pick it up -> Linking + WeakForm + recommendation
        let al4 = align("pick it up", "pick up", "en", &policy);
        let r4 = diagnose_alignment(&al4, 5_000, |_| Some(50), |_| true, |_| false);
        assert!(r4.items[0].phonetic_tags.contains(&PhoneticTag::Linking));
        assert!(r4.items[0].phonetic_tags.contains(&PhoneticTag::WeakForm));
        assert_ne!(r4.recommendation, "");
    }
}
