//! Token normalization and punctuation equivalence (`SPEC-DCT §1.2`–`§1.3`).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

/// Default punctuation equivalence specification (`SPEC-DCT §1.2`).
pub const DEFAULT_PUNCT_EQUIV: &str = "‘=' | ’=' | `=' | 。=. | “=\" | ”=\"";

/// How punctuation is treated during alignment and scoring (`SPEC-DCT §1.3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PunctuationPolicy {
    /// Punctuation is excluded from comparison and scoring (e.g. Word Dictation).
    Ignore,
    /// Punctuation is compared after applying equivalence mapping (default for Sentence/Free).
    #[default]
    Lenient,
    /// Punctuation must match verbatim (after NFKC).
    Strict,
}

/// Alignment and scoring policy (`SPEC-DCT §1.3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScoringPolicy {
    /// Whether letter case must match (`false` by default).
    pub case_sensitive: bool,
    /// Punctuation handling mode.
    pub punctuation: PunctuationPolicy,
    /// Equivalence rules in `a=b | c=d` format.
    pub punct_equiv: String,
}

impl Default for ScoringPolicy {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            punctuation: PunctuationPolicy::Lenient,
            punct_equiv: DEFAULT_PUNCT_EQUIV.to_string(),
        }
    }
}

/// Parsed punctuation equivalence lookup map.
#[derive(Debug, Clone, Default)]
pub struct PunctEquivTable {
    map: HashMap<String, String>,
}

impl PunctEquivTable {
    /// Parses `a=b | c=d` rules (`SPEC-DCT §1.2`).
    pub fn parse(spec: &str) -> Self {
        let mut map = HashMap::new();
        for group in spec.split('|') {
            let trimmed = group.trim();
            if let Some((lhs, rhs)) = trimmed.split_once('=') {
                let l = lhs.trim();
                let r = rhs.trim();
                if !l.is_empty() && !r.is_empty() {
                    map.insert(l.to_string(), r.to_string());
                }
            }
        }
        Self { map }
    }

    /// Maps `token` to its canonical equivalent if present.
    pub fn map_token<'a>(&'a self, token: &'a str) -> &'a str {
        self.map.get(token).map_or(token, String::as_str)
    }
}

/// Normalizes a single token into a comparison `Key` (`SPEC-DCT §1.2`).
pub fn normalize(token: &str, policy: &ScoringPolicy, equiv: &PunctEquivTable) -> String {
    let nfkc: String = token.nfkc().collect();
    let unified: String = nfkc
        .chars()
        .map(|c| match c {
            '’' | '‘' | '`' | '´' => '\'',
            '‐' | '‑' | '–' => '-',
            _ => c,
        })
        .collect();

    let mapped = if policy.punctuation == PunctuationPolicy::Lenient {
        equiv.map_token(&unified).to_string()
    } else {
        unified
    };

    if policy.case_sensitive {
        mapped
    } else {
        mapped.to_lowercase()
    }
}
