use std::ops::Range;

use gpui::{Context, Pixels, Point};

use super::{PointerDrag, TextInput, next_boundary, previous_boundary};

impl TextInput {
    pub(super) fn paragraph_end(&self, from: usize) -> usize {
        if self.wraps() {
            self.text[from..]
                .find('\n')
                .map_or(self.text.len(), |at| from + at)
        } else {
            self.text.len()
        }
    }

    pub(super) fn paragraph_back_from(&self, from: usize) -> usize {
        let start = self.paragraph_start(from);
        if start < from || from == 0 {
            start
        } else {
            self.paragraph_start(previous_boundary(&self.text, from))
        }
    }

    pub(super) fn paragraph_ahead_from(&self, from: usize) -> usize {
        let end = self.paragraph_end(from);
        if end > from || from >= self.text.len() {
            end
        } else {
            self.paragraph_end(next_boundary(&self.text, from))
        }
    }

    pub(super) fn paragraph_start(&self, from: usize) -> usize {
        if self.wraps() {
            self.text[..from].rfind('\n').map_or(0, |at| at + 1)
        } else {
            0
        }
    }

    fn paragraph_around(&self, at: usize) -> Range<usize> {
        self.paragraph_start(at)..self.paragraph_end(at)
    }

    pub(super) fn select_paragraph_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let paragraph = self.paragraph_around(self.character_at(position));
        self.pointer.drag = PointerDrag::Selecting {
            word_anchor: Some(paragraph.clone()),
            position: None,
        };
        self.select_range(paragraph, cx);
    }
}
