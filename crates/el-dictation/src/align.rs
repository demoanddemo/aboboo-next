//! Myers diff alignment, Patience anchor chunking, Damerau-Levenshtein, and scoring (`SPEC-DCT §1.4`).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::normalize::{normalize, PunctEquivTable, PunctuationPolicy, ScoringPolicy};
use crate::tokenize::{tokenize, Token, TokenKind};

/// Classification of a mismatched word (`SPEC-DCT §1.4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WrongKind {
    /// Edit distance <= `spelling_tolerance(ref_len)`.
    Spelling,
    /// Substituted with a different word.
    WrongWord,
}

/// Comparison status for a single reference token (`SPEC-DCT §1.4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TokenStatus {
    /// Matched reference token.
    Correct,
    /// Reference token omitted by user.
    Missing,
    /// Reference token replaced by `typed`.
    Wrong {
        /// User-typed token text.
        typed: String,
        /// Spelling error vs wrong word.
        kind: WrongKind,
    },
}

/// Per-reference-token alignment entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefAlignmentItem {
    /// Original reference token.
    pub reference: Token,
    /// Alignment outcome.
    pub status: TokenStatus,
}

/// Extra user-typed token not present in the reference (`SPEC-DCT §1.4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtraToken {
    /// Extra token typed by user.
    pub typed: Token,
    /// Reference index after which this extra token appeared (`0` = before first token).
    pub after_index: usize,
}

/// Aggregate dictation scoring metrics (`SPEC-DCT §1.4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignmentStats {
    /// Total scored reference tokens (`N = C + S + D`).
    pub n: usize,
    /// Correct tokens (`C`).
    pub c: usize,
    /// Substituted tokens (`S`).
    pub s: usize,
    /// Missing tokens (`D`).
    pub d: usize,
    /// Extra inserted tokens (`I`).
    pub i: usize,
    /// Integer score `round(100 * C / (N + I))` (`0..=100`).
    pub score: u8,
    /// Accuracy `C / N` (`0.0..=1.0`).
    pub accuracy: f32,
    /// Word Error Rate `(S + D + I) / N`.
    pub wer: f32,
}

/// Complete reference-vs-input alignment result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alignment {
    /// Per-reference-token results.
    pub items: Vec<RefAlignmentItem>,
    /// Extra inserted tokens.
    pub extras: Vec<ExtraToken>,
    /// Aggregate score, accuracy, and WER.
    pub stats: AlignmentStats,
}

/// Maximum Damerau-Levenshtein distance tolerated as a spelling error (`SPEC-DCT §1.3`).
pub fn spelling_tolerance(ref_len: usize) -> usize {
    (ref_len / 4).max(1)
}

/// Optimal String Alignment (restricted Damerau-Levenshtein) distance on Unicode scalar values.
pub fn damerau_levenshtein(left: &str, right: &str) -> usize {
    let a_chars: Vec<char> = left.chars().collect();
    let b_chars: Vec<char> = right.chars().collect();
    let rows = a_chars.len();
    let cols = b_chars.len();
    if rows == 0 {
        return cols;
    }
    if cols == 0 {
        return rows;
    }

    let mut dp = vec![vec![0_usize; cols + 1]; rows + 1];
    for (i, row) in dp.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate() {
        *cell = j;
    }

    for i in 1..=rows {
        for j in 1..=cols {
            let cost = usize::from(a_chars[i - 1] != b_chars[j - 1]);
            let mut best = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
            if i > 1
                && j > 1
                && a_chars[i - 1] == b_chars[j - 2]
                && a_chars[i - 2] == b_chars[j - 1]
            {
                best = best.min(dp[i - 2][j - 2] + 1);
            }
            dp[i][j] = best;
        }
    }
    dp[rows][cols]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffOp {
    Equal(usize, usize),
    Delete(usize),
    Insert(usize),
}

/// Aligns `reference` and `input` text under `policy` and `lang` (`SPEC-DCT §1.4`).
pub fn align(reference: &str, input: &str, lang: &str, policy: &ScoringPolicy) -> Alignment {
    let equiv = PunctEquivTable::parse(&policy.punct_equiv);

    let ref_tokens: Vec<(Token, String)> = tokenize(reference, lang)
        .into_iter()
        .filter(|t| {
            !(policy.punctuation == PunctuationPolicy::Ignore && t.kind == TokenKind::Punct)
        })
        .map(|t| {
            let k = normalize(&t.text, policy, &equiv);
            (t, k)
        })
        .collect();

    let inp_tokens: Vec<(Token, String)> = tokenize(input, lang)
        .into_iter()
        .filter(|t| {
            !(policy.punctuation == PunctuationPolicy::Ignore && t.kind == TokenKind::Punct)
        })
        .map(|t| {
            let k = normalize(&t.text, policy, &equiv);
            (t, k)
        })
        .collect();

    let ref_keys: Vec<&str> = ref_tokens.iter().map(|(_, k)| k.as_str()).collect();
    let inp_keys: Vec<&str> = inp_tokens.iter().map(|(_, k)| k.as_str()).collect();

    let ops = if ref_keys.len() > 2000 || inp_keys.len() > 2000 {
        patience_diff(&ref_keys, &inp_keys)
    } else {
        myers_diff(&ref_keys, &inp_keys, 0, 0)
    };

    build_alignment_result(&ops, &ref_tokens, &inp_tokens, &ref_keys, &inp_keys)
}

fn build_alignment_result(
    ops: &[DiffOp],
    ref_tokens: &[(Token, String)],
    inp_tokens: &[(Token, String)],
    ref_keys: &[&str],
    inp_keys: &[&str],
) -> Alignment {
    // Post-process: pair adjacent Delete + Insert runs into Wrong, remaining Delete -> Missing, Insert -> Extra.
    let mut items = Vec::with_capacity(ref_tokens.len());
    let mut extras = Vec::new();
    let mut c = 0_usize;
    let mut s = 0_usize;
    let mut d = 0_usize;
    let mut i_extra = 0_usize;

    let mut idx = 0_usize;
    while idx < ops.len() {
        match ops[idx] {
            DiffOp::Equal(ri, _) => {
                c += 1;
                items.push(RefAlignmentItem {
                    reference: ref_tokens[ri].0.clone(),
                    status: TokenStatus::Correct,
                });
                idx += 1;
            }
            DiffOp::Delete(_) | DiffOp::Insert(_) => {
                let mut del_indices = Vec::new();
                let mut ins_indices = Vec::new();
                while idx < ops.len() {
                    match ops[idx] {
                        DiffOp::Delete(ri) => {
                            del_indices.push(ri);
                            idx += 1;
                        }
                        DiffOp::Insert(ii) => {
                            ins_indices.push(ii);
                            idx += 1;
                        }
                        DiffOp::Equal(_, _) => break,
                    }
                }

                let paired = del_indices.len().min(ins_indices.len());
                for p in 0..paired {
                    let ri = del_indices[p];
                    let ii = ins_indices[p];
                    let ref_key = ref_keys[ri];
                    let inp_key = inp_keys[ii];
                    let dist = damerau_levenshtein(ref_key, inp_key);
                    let tol = spelling_tolerance(ref_key.chars().count());
                    let kind = if dist <= tol {
                        WrongKind::Spelling
                    } else {
                        WrongKind::WrongWord
                    };
                    s += 1;
                    items.push(RefAlignmentItem {
                        reference: ref_tokens[ri].0.clone(),
                        status: TokenStatus::Wrong {
                            typed: inp_tokens[ii].0.text.clone(),
                            kind,
                        },
                    });
                }

                for &ri in &del_indices[paired..] {
                    d += 1;
                    items.push(RefAlignmentItem {
                        reference: ref_tokens[ri].0.clone(),
                        status: TokenStatus::Missing,
                    });
                }

                let after_index = items.len();
                for &ii in &ins_indices[paired..] {
                    i_extra += 1;
                    extras.push(ExtraToken {
                        typed: inp_tokens[ii].0.clone(),
                        after_index,
                    });
                }
            }
        }
    }

    let stats = compute_stats(ref_tokens.len(), c, s, d, i_extra);

    Alignment {
        items,
        extras,
        stats,
    }
}

fn compute_stats(n: usize, c: usize, s: usize, d: usize, i_extra: usize) -> AlignmentStats {
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let score = if n + i_extra == 0 {
        100
    } else {
        ((100.0 * (c as f64)) / ((n + i_extra) as f64))
            .round()
            .clamp(0.0, 100.0) as u8
    };
    #[allow(clippy::cast_precision_loss)]
    let accuracy = if n == 0 { 1.0 } else { (c as f32) / (n as f32) };
    #[allow(clippy::cast_precision_loss)]
    let wer = if n == 0 {
        0.0
    } else {
        ((s + d + i_extra) as f32) / (n as f32)
    };
    AlignmentStats {
        n,
        c,
        s,
        d,
        i: i_extra,
        score,
        accuracy,
        wer,
    }
}

/// Patience anchor chunking for long texts (`> 2000` tokens, `SPEC-DCT §1.4`).
fn patience_diff(a: &[&str], b: &[&str]) -> Vec<DiffOp> {
    let anchors = find_unique_anchors(a, b);
    if anchors.is_empty() {
        return myers_diff(a, b, 0, 0);
    }

    let mut out = Vec::with_capacity(a.len() + b.len());
    let mut prev_a = 0_usize;
    let mut prev_b = 0_usize;

    for (ai, bi) in anchors {
        out.extend(myers_diff(&a[prev_a..ai], &b[prev_b..bi], prev_a, prev_b));
        out.push(DiffOp::Equal(ai, bi));
        prev_a = ai + 1;
        prev_b = bi + 1;
    }
    out.extend(myers_diff(&a[prev_a..], &b[prev_b..], prev_a, prev_b));
    out
}

fn find_unique_anchors(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let mut count_a: HashMap<&str, (usize, usize)> = HashMap::new();
    for (i, &tok) in a.iter().enumerate() {
        count_a
            .entry(tok)
            .and_modify(|e| e.0 += 1)
            .or_insert((1, i));
    }
    let mut count_b: HashMap<&str, (usize, usize)> = HashMap::new();
    for (j, &tok) in b.iter().enumerate() {
        count_b
            .entry(tok)
            .and_modify(|e| e.0 += 1)
            .or_insert((1, j));
    }

    let mut pairs: Vec<(usize, usize)> = count_a
        .into_iter()
        .filter_map(|(tok, (ca, ai))| {
            if ca != 1 {
                return None;
            }
            let &(cb, bi) = count_b.get(tok)?;
            (cb == 1).then_some((ai, bi))
        })
        .collect();
    pairs.sort_by_key(|p| p.0);

    // Longest increasing subsequence on `bi` to preserve monotonicity.
    let mut lis: Vec<(usize, usize)> = Vec::new();
    for pair in pairs {
        if lis.last().is_none_or(|last| pair.1 > last.1) {
            lis.push(pair);
        }
    }
    lis
}

/// Classic Myers `O((N+M)D)` shortest-edit-script diff.
fn myers_diff(left: &[&str], right: &[&str], base_a: usize, base_b: usize) -> Vec<DiffOp> {
    let len_a = left.len();
    let len_b = right.len();
    if len_a == 0 {
        return (0..len_b).map(|j| DiffOp::Insert(base_b + j)).collect();
    }
    if len_b == 0 {
        return (0..len_a).map(|i| DiffOp::Delete(base_a + i)).collect();
    }

    let max = len_a + len_b;
    let offset = isize::try_from(max).unwrap_or(isize::MAX);
    let mut frontier = vec![0_isize; 2 * max + 1];
    let mut trace: Vec<Vec<isize>> = Vec::new();

    'outer: for dist in 0..=max {
        trace.push(frontier.clone());
        let dist_i = isize::try_from(dist).unwrap_or(isize::MAX);
        let mut diag = -dist_i;
        while diag <= dist_i {
            let idx = usize::try_from(diag + offset).unwrap_or(0);
            let mut pos_x =
                if diag == -dist_i || (diag != dist_i && frontier[idx - 1] < frontier[idx + 1]) {
                    frontier[idx + 1]
                } else {
                    frontier[idx - 1] + 1
                };
            let mut pos_y = pos_x - diag;

            while pos_x < isize::try_from(len_a).unwrap_or(isize::MAX)
                && pos_y < isize::try_from(len_b).unwrap_or(isize::MAX)
                && left[usize::try_from(pos_x).unwrap_or(0)]
                    == right[usize::try_from(pos_y).unwrap_or(0)]
            {
                pos_x += 1;
                pos_y += 1;
            }
            frontier[idx] = pos_x;

            if pos_x >= isize::try_from(len_a).unwrap_or(isize::MAX)
                && pos_y >= isize::try_from(len_b).unwrap_or(isize::MAX)
            {
                break 'outer;
            }
            diag += 2;
        }
    }

    // Backtrack edit script.
    let mut ops = Vec::with_capacity(max);
    let mut pos_x = isize::try_from(len_a).unwrap_or(0);
    let mut pos_y = isize::try_from(len_b).unwrap_or(0);

    for (dist, prev_v) in trace.iter().enumerate().rev() {
        let dist_i = isize::try_from(dist).unwrap_or(0);
        let diag = pos_x - pos_y;
        let idx = usize::try_from(diag + offset).unwrap_or(0);
        let prev_diag = if diag == -dist_i || (diag != dist_i && prev_v[idx - 1] < prev_v[idx + 1])
        {
            diag + 1
        } else {
            diag - 1
        };
        let prev_idx = usize::try_from(prev_diag + offset).unwrap_or(0);
        let prev_x = prev_v[prev_idx];
        let prev_y = prev_x - prev_diag;

        while pos_x > prev_x && pos_y > prev_y {
            pos_x -= 1;
            pos_y -= 1;
            ops.push(DiffOp::Equal(
                base_a + usize::try_from(pos_x).unwrap_or(0),
                base_b + usize::try_from(pos_y).unwrap_or(0),
            ));
        }

        if dist > 0 {
            if pos_x > prev_x {
                ops.push(DiffOp::Delete(
                    base_a + usize::try_from(prev_x).unwrap_or(0),
                ));
            } else if pos_y > prev_y {
                ops.push(DiffOp::Insert(
                    base_b + usize::try_from(prev_y).unwrap_or(0),
                ));
            }
            pos_x = prev_x;
            pos_y = prev_y;
        }
    }

    ops.reverse();
    ops
}
