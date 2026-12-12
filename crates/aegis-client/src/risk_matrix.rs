//! The risk matrix of a methodology as a table to draw.

use aegis_model::Methodology;

use crate::table::Tone;

/// One matrix: the risk for each impact level and feasibility level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiskMatrix {
    /// The impact categories this matrix applies to.
    pub categories: Vec<String>,
    /// The name of the feasibility axis, for example "Likelihood".
    pub axis: String,
    /// The feasibility levels, in the order of the methodology.
    pub columns: Vec<String>,
    /// Each impact level with the risk in every column.
    pub rows: Vec<(String, Vec<(String, Tone)>)>,
}

/// The matrices of `m` with labels in `lang`. Categories that rate risk the
/// same way share one matrix.
#[must_use]
pub fn risk_matrices(m: &Methodology, lang: &str) -> Vec<RiskMatrix> {
    let feasibility: Vec<_> = m.feasibility_levels().map(|(l, _, d)| (l, d)).collect();
    let columns: Vec<String> = feasibility
        .iter()
        .map(|&(l, d)| {
            m.feasibility_level_label_for_lang(l, lang)
                .unwrap_or(d)
                .to_owned()
        })
        .collect();
    let count = m.risk_level_count();
    let mut out: Vec<RiskMatrix> = Vec::new();
    for category in m.impact_categories() {
        let rows: Vec<_> = m
            .levels(category)
            .map(|impact| {
                let cells = feasibility
                    .iter()
                    .map(|&(f, _)| {
                        let risk = m.risk_for(category, impact, f);
                        let label = risk
                            .and_then(|r| m.risk_level_label_for_lang(r, lang))
                            .unwrap_or("\u{2013}")
                            .to_owned();
                        let tone = risk
                            .and_then(|r| m.risk_levels().position(|(l, _, _)| l == r))
                            .map_or(Tone::Unrated, |i| Tone::from_level(i, count));
                        (label, tone)
                    })
                    .collect();
                let label = m
                    .level_label_for_lang(category, impact, lang)
                    .unwrap_or_default()
                    .to_owned();
                (label, cells)
            })
            .collect();
        let name = m
            .impact_category_label_for_lang(category, lang)
            .unwrap_or_default()
            .to_owned();
        if let Some(same) = out.iter_mut().find(|x| x.rows == rows) {
            same.categories.push(name);
        } else {
            out.push(RiskMatrix {
                categories: vec![name],
                axis: m.feasibility_label_for_lang(lang).to_owned(),
                columns: columns.clone(),
                rows,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_matrix_is_complete_and_equal_categories_share_one() {
        for m in Methodology::builtins() {
            for lang in ["en", "ja"] {
                let matrices = risk_matrices(&m, lang);
                let categories: usize = matrices.iter().map(|x| x.categories.len()).sum();
                assert_eq!(categories, m.impact_categories().len());
                for x in &matrices {
                    for (label, cells) in &x.rows {
                        assert!(!label.is_empty());
                        assert_eq!(cells.len(), x.columns.len());
                        assert!(cells.iter().all(|(_, t)| *t != Tone::Unrated));
                    }
                }
                let mut rows: Vec<_> = matrices.iter().map(|x| format!("{:?}", x.rows)).collect();
                rows.dedup();
                assert_eq!(rows.len(), matrices.len());
            }
        }
    }
}
