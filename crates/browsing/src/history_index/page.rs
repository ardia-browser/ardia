use std::collections::BTreeSet;
use std::ops::{Bound, Range};

use omnibox::safety::is_clean_url;

use super::text::{clamp_indexed_text, find_folded, text_matches_terms};
use super::{MAX_INDEXED_TEXT_BYTES, canonical_url, is_eligible_page};

pub const MAX_LINKS_PER_PAGE: usize = 4096;
const MAX_LINK_BYTES: usize = 4 * 1024;
const MAX_LINK_TABLE_BYTES: usize = 256 * 1024;
const RECENT_LINKS: usize = 8;
const NO_LINK: u32 = 0;
const ENTRY_BYTES: usize = 8;
const COUNT_BYTES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Block {
    end: u32,
    link: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageText {
    text: String,
    blocks: Vec<Block>,
    links: Vec<String>,
    link_bytes: usize,
}

impl PageText {
    #[must_use]
    pub fn plain(text: &str) -> Self {
        let mut page = Self::default();
        page.push(text, None);
        page
    }

    pub fn push(&mut self, text: &str, href: Option<&str>) -> bool {
        let text = clamp_indexed_text(text);
        let gap = usize::from(!self.text.is_empty());
        if text.is_empty() || self.text.len() + gap + text.len() > MAX_INDEXED_TEXT_BYTES {
            return false;
        }
        let link = href.map_or(NO_LINK, |href| self.link_number(href));
        if gap == 1 {
            self.text.push(' ');
        }
        self.text.push_str(&text);
        let end = u32::try_from(self.text.len()).unwrap_or(u32::MAX);
        self.blocks.push(Block { end, link });
        true
    }

    fn link_number(&mut self, href: &str) -> u32 {
        let href = canonical_url(href);
        let recent = self.links.iter().enumerate().rev().take(RECENT_LINKS);
        let known = recent.filter(|(_, link)| *link == href).map(|(at, _)| at);
        let at = known.max().or_else(|| self.add_link(href));
        let Some(at) = at else {
            return NO_LINK;
        };
        u32::try_from(at + 1).unwrap_or(NO_LINK)
    }

    fn add_link(&mut self, href: &str) -> Option<usize> {
        let bytes = self.link_bytes + href.len();
        let fits = href.len() <= MAX_LINK_BYTES
            && is_clean_url(href)
            && bytes <= MAX_LINK_TABLE_BYTES
            && self.links.len() < MAX_LINKS_PER_PAGE;
        (fits && is_eligible_page(href, false)).then(|| {
            self.link_bytes = bytes;
            self.links.push(href.to_owned());
            self.links.len() - 1
        })
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn keep_earlier(&mut self, earlier: &PageView<'_>) {
        let seen: BTreeSet<(String, String)> = ranges(self.blocks.iter().copied())
            .filter_map(|(range, link)| {
                let href = link.and_then(|at| self.links.get(at));
                let text = self.text.get(range)?.to_owned();
                Some((href.cloned().unwrap_or_default(), text))
            })
            .collect();
        for (range, href) in earlier.blocks() {
            let text = earlier.text.get(range).unwrap_or_default();
            let same = (href.unwrap_or_default().to_owned(), text.to_owned());
            let grown = seen
                .range((Bound::Included(&same), Bound::Unbounded))
                .next()
                .is_some_and(|(link, later)| *link == same.0 && later.starts_with(text));
            if !grown && !self.push(text, href) {
                break;
            }
        }
    }

    pub fn encode(&self, out: &mut Vec<u8>) {
        let links: usize = self.links.iter().map(|link| COUNT_BYTES + link.len()).sum();
        out.reserve(COUNT_BYTES * 2 + self.blocks.len() * ENTRY_BYTES + links + self.text.len());
        put(out, self.blocks.len());
        put(out, self.links.len());
        for block in &self.blocks {
            out.extend_from_slice(&block.end.to_le_bytes());
            out.extend_from_slice(&block.link.to_le_bytes());
        }
        for link in &self.links {
            put_text(out, link);
        }
        out.extend_from_slice(self.text.as_bytes());
    }
}

fn ranges(
    blocks: impl Iterator<Item = Block>,
) -> impl Iterator<Item = (Range<usize>, Option<usize>)> {
    let mut start = 0;
    blocks.map(move |block| {
        let end = block.end as usize;
        let range = start..end.max(start);
        start = range.end + 1;
        (range, (block.link as usize).checked_sub(1))
    })
}

fn put(out: &mut Vec<u8>, number: usize) {
    out.extend_from_slice(&u32::try_from(number).unwrap_or(u32::MAX).to_le_bytes());
}

pub fn put_text(out: &mut Vec<u8>, text: &str) {
    put(out, text.len());
    out.extend_from_slice(text.as_bytes());
}

fn take_number(bytes: &mut &[u8]) -> Option<usize> {
    let (head, rest) = bytes.split_first_chunk::<COUNT_BYTES>()?;
    *bytes = rest;
    usize::try_from(u32::from_le_bytes(*head)).ok()
}

pub fn take_text<'a>(bytes: &mut &'a [u8]) -> Option<&'a str> {
    let len = take_number(bytes)?;
    let (text, rest) = bytes.split_at_checked(len)?;
    *bytes = rest;
    std::str::from_utf8(text).ok()
}

#[derive(Clone, Debug)]
pub struct PageView<'a> {
    pub text: &'a str,
    table: &'a [u8],
    links: Vec<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchedPart<'a> {
    Page,
    Link { text: &'a str, href: &'a str },
}

impl<'a> PageView<'a> {
    #[must_use]
    pub fn decode(mut bytes: &'a [u8]) -> Option<Self> {
        let blocks = take_number(&mut bytes)?;
        let links = take_number(&mut bytes)?;
        let (table, rest) = bytes.split_at_checked(blocks.checked_mul(ENTRY_BYTES)?)?;
        bytes = rest;
        let mut hrefs = Vec::with_capacity(links.min(MAX_LINKS_PER_PAGE));
        for _ in 0..links {
            hrefs.push(take_text(&mut bytes)?);
        }
        Some(Self {
            text: std::str::from_utf8(bytes).ok()?,
            table,
            links: hrefs,
        })
    }

    pub fn blocks(&self) -> impl Iterator<Item = (Range<usize>, Option<&'a str>)> + '_ {
        let blocks =
            self.table
                .as_chunks::<ENTRY_BYTES>()
                .0
                .iter()
                .map(|&[a, b, c, d, e, f, g, h]| Block {
                    end: u32::from_le_bytes([a, b, c, d]),
                    link: u32::from_le_bytes([e, f, g, h]),
                });
        ranges(blocks).map(|(range, link)| (range, link.and_then(|at| self.links.get(at)).copied()))
    }

    #[must_use]
    pub fn matched(&self, title: &str, terms: &[String], most: usize) -> Vec<MatchedPart<'a>> {
        if !text_matches_terms(title, self.text, terms) {
            return Vec::new();
        }
        if self.links.is_empty() || terms.is_empty() {
            return vec![MatchedPart::Page];
        }
        let mut wanted: Vec<&String> = terms
            .iter()
            .filter(|term| find_folded(title, term).is_none())
            .collect();
        let mut linked = Vec::new();
        for (range, href) in self.blocks() {
            let text = self.text.get(range).unwrap_or_default();
            match href {
                None => wanted.retain(|term| find_folded(text, term).is_none()),
                Some(href)
                    if linked.len() < most
                        && !linked.iter().any(|(_, known)| *known == href)
                        && text_matches_terms("", text, terms) =>
                {
                    linked.push((text, href));
                }
                Some(_) => {}
            }
            if wanted.is_empty() {
                break;
            }
        }
        if wanted.is_empty() || linked.is_empty() {
            vec![MatchedPart::Page]
        } else {
            linked
                .into_iter()
                .map(|(text, href)| MatchedPart::Link { text, href })
                .collect()
        }
    }
}
