use super::Span;

#[derive(Clone)]
pub(super) struct Heard {
    pub key: String,
    pub span: Option<Span>,
}

pub(super) fn key(token: &str) -> String {
    token
        .trim_matches(|c: char| !c.is_alphanumeric())
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| {
            if matches!(c, '\u{2018}' | '\u{2019}') {
                '\''
            } else {
                c
            }
        })
        .collect()
}

// Match only words fixed across all optimal monotonic alignments. A repeated
// word that could be skipped or matched to two positions gets neither clock.
pub(super) fn match_words(expected: &[String], heard: &[Heard]) -> Vec<Option<Span>> {
    let (n, m) = (expected.len(), heard.len());
    let stride = m + 1;
    let idx = |i, j| i * stride + j;
    let same = |i: usize, j: usize| {
        !expected[i].is_empty() && expected[i] == heard[j].key && heard[j].span.is_some()
    };
    let mut fwd = vec![0u16; (n + 1) * stride];
    let mut rev = fwd.clone();
    for i in 0..n {
        for j in 0..m {
            fwd[idx(i + 1, j + 1)] = fwd[idx(i, j + 1)]
                .max(fwd[idx(i + 1, j)])
                .max(if same(i, j) { fwd[idx(i, j)] + 1 } else { 0 });
        }
    }
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            rev[idx(i, j)] = rev[idx(i + 1, j)]
                .max(rev[idx(i, j + 1)])
                .max(if same(i, j) {
                    rev[idx(i + 1, j + 1)] + 1
                } else {
                    0
                });
        }
    }
    let best = fwd[idx(n, m)];
    (0..n)
        .map(|i| {
            if (0..=m).any(|j| fwd[idx(i, j)] + rev[idx(i + 1, j)] == best) {
                return None;
            }
            let mut choices = (0..m)
                .filter(|&j| same(i, j) && fwd[idx(i, j)] + 1 + rev[idx(i + 1, j + 1)] == best);
            let one = choices.next()?;
            if choices.next().is_some() {
                None
            } else {
                heard[one].span
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_unique_anchors_but_not_insertions_or_repeated_words() {
        let text = |s: &str| s.split_whitespace().map(key).collect::<Vec<_>>();
        let heard = text("hola dijo dijo música y adiós")
            .into_iter()
            .enumerate()
            .map(|(i, key)| Heard {
                key,
                span: Some(Span {
                    start: i as u32 * 100,
                    end: i as u32 * 100 + 70,
                }),
            })
            .collect::<Vec<_>>();
        let out = match_words(&text("¡Hola! dijo silencio música y adiós."), &heard);
        assert_eq!(
            out.iter().map(|w| w.map(|s| s.start)).collect::<Vec<_>>(),
            [Some(0), None, None, Some(300), Some(400), Some(500)]
        );
        let out = match_words(&text("Hola Hola música"), &heard);
        assert_eq!(
            out.iter().map(|w| w.map(|s| s.start)).collect::<Vec<_>>(),
            [None, None, Some(300)]
        );
    }
}
