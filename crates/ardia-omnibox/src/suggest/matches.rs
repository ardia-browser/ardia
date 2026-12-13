use super::{Candidate, Query, has};

impl Query {
    pub(super) fn score_word(&self, c: &Candidate, url: bool, title: bool) -> f64 {
        let si = if !url {
            None
        } else if c.shown.lower.as_bytes().starts_with(self.q_finder.needle()) {
            Some(0)
        } else {
            self.q_finder.find(c.shown.lower.as_bytes())
        };
        let ti = if title {
            self.q_finder.find(c.title_lower.as_bytes())
        } else {
            None
        };
        if si.is_none() && ti.is_none() {
            return 0.0;
        }
        let long = self.q_at_least_2_chars;
        let mut s = match si {
            Some(0) => 100.0,
            Some(_) if self.at_segment_start(&c.shown.lower) => 60.0,
            Some(_) if long => 30.0,
            _ => 0.0,
        };
        match ti {
            Some(0) => s += 40.0,
            Some(_) if long => s += 20.0,
            _ if !long && self.word && has(&c.title_words, &self.spaced_q) => s += 20.0,
            _ => {}
        }
        s
    }
}

#[derive(Clone, Debug)]
pub(super) struct Planes {
    url: Box<[Vec<u64>; 128]>,
    title: Box<[Vec<u64>; 128]>,
    initials: Box<[Vec<u64>; 36]>,
}

impl Default for Planes {
    fn default() -> Self {
        Self {
            url: Box::new(std::array::from_fn(|_| Vec::new())),
            title: Box::new(std::array::from_fn(|_| Vec::new())),
            initials: Box::new(std::array::from_fn(|_| Vec::new())),
        }
    }
}

fn initial(byte: u8) -> Option<usize> {
    match byte {
        b'0'..=b'9' => Some(usize::from(byte - b'0')),
        b'a'..=b'z' => Some(usize::from(byte - b'a') + 10),
        _ => None,
    }
}

fn pairs(text: &[u8]) -> u128 {
    text.windows(2).fold(0, |mask, p| {
        mask | (1 << (p[0].wrapping_mul(31).wrapping_add(p[1]) & 127))
    })
}

fn buckets(mut mask: u128) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let at = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        Some(at)
    })
}

impl Planes {
    fn all(&mut self) -> impl Iterator<Item = &mut Vec<u64>> {
        self.url
            .iter_mut()
            .chain(self.title.iter_mut())
            .chain(self.initials.iter_mut())
    }

    pub(super) fn set(&mut self, at: usize, c: &Candidate, append: bool) {
        let word = at / 64;
        let bit = 1u64 << (at % 64);
        if !append {
            for plane in self.all() {
                plane[word] &= !bit;
            }
        } else if at.is_multiple_of(64) {
            for plane in self.all() {
                plane.push(0);
            }
        }
        let url = c.shown.lower.as_bytes();
        let title = c.title_lower.as_bytes();
        for bucket in buckets(pairs(url)) {
            self.url[bucket][word] |= bit;
        }
        for bucket in buckets(pairs(title)) {
            self.title[bucket][word] |= bit;
        }
        let segments = url
            .windows(2)
            .filter(|p| matches!(p[0], b'.' | b'/'))
            .map(|p| p[1]);
        let words = c
            .title_words
            .as_bytes()
            .windows(2)
            .filter(|p| p[0] == b' ')
            .map(|p| p[1]);
        for bucket in url
            .first()
            .into_iter()
            .chain(title.first())
            .copied()
            .chain(segments)
            .chain(words)
            .filter_map(initial)
        {
            self.initials[bucket][word] |= bit;
        }
    }

    pub(super) fn pop(&mut self, at: usize) {
        for plane in self.all() {
            if at.is_multiple_of(64) {
                plane.pop();
            } else {
                plane[at / 64] &= !(1 << (at % 64));
            }
        }
    }

    pub(super) fn matches<'a>(
        &'a self,
        filter: &'a QueryFilter,
        range: std::ops::Range<usize>,
    ) -> impl Iterator<Item = usize> + 'a {
        (range.start / 64..range.end.div_ceil(64)).flat_map(move |word| {
            let base = word * 64;
            let mut mask = match filter {
                QueryFilter::Initial(i) => self.initials[*i][word],
                QueryFilter::Pairs(tokens) => {
                    let mut remaining = u64::MAX;
                    for token in tokens {
                        let (mut url, mut title) = (remaining, remaining);
                        for &i in token {
                            url &= self.url[i][word];
                            title &= self.title[i][word];
                            if url | title == 0 {
                                break;
                            }
                        }
                        remaining = url | title;
                        if remaining == 0 {
                            break;
                        }
                    }
                    remaining
                }
            };
            mask &= u64::MAX << range.start.saturating_sub(base);
            mask &= u64::MAX >> (base + 64).saturating_sub(range.end);
            std::iter::from_fn(move || {
                if mask == 0 {
                    return None;
                }
                let at = base + mask.trailing_zeros() as usize;
                mask &= mask - 1;
                Some(at)
            })
        })
    }
}

pub(super) enum QueryFilter {
    Initial(usize),
    Pairs(Vec<Vec<usize>>),
}

impl QueryFilter {
    pub(super) fn new(query: &Query) -> Self {
        if let [byte] = query.q_finder.needle()
            && let Some(i) = initial(*byte)
        {
            return Self::Initial(i);
        }
        Self::Pairs(
            query
                .tokens
                .iter()
                .filter(|t| t.raw.len() >= 2)
                .map(|t| buckets(pairs(t.raw.as_bytes())).collect())
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtered_scores_match_full_scoring_for_every_initial_and_token_shape() {
        for (url, title) in [
            (
                "https://www.rust-lang.org/a9/path#abc",
                "Rust 0123456789 élan",
            ),
            ("https://xn--mnchen-3ya.de/Ö/3", "Kelvin İSTANBUL"),
            ("https://example.net/9.abc/", "π abc/123-foo"),
            ("about:blank", ""),
            ("https://🦀.example/hi there", "Case\nwith spaces"),
        ] {
            let c = Candidate::new(url, title, None);
            let mut planes = Planes::default();
            planes.set(0, &c, true);
            for q in ('a'..='z').chain('0'..='9').map(|ch| ch.to_string()).chain(
                [
                    "", "abc", "ü", "9.", "a9 path", "rust 01", "12 foo", "?", "/", " ",
                    "hi there", "🦀", "rust", "example", "0123", "k", "3", "www", "foo",
                ]
                .map(str::to_owned),
            ) {
                let query = Query::new(&q);
                assert_eq!(
                    planes
                        .matches(&QueryFilter::new(&query), 0..1)
                        .next()
                        .map_or(0.0, |_| query.score(&c)),
                    query.score(&c),
                    "{url} {q}"
                );
            }
        }
    }
}
