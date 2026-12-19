use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DotDrag {
    pub shift: f32,
    pub to: usize,
}

pub fn dot_drag(widths: &[f32], from: usize, dx: f32) -> DotDrag {
    let starts: Vec<f32> = widths
        .iter()
        .scan(0.0, |sum, w| {
            let start = *sum;
            *sum += w;
            Some(start)
        })
        .collect();
    let width = widths.get(from).copied().unwrap_or(0.0);
    let start = starts.get(from).copied().unwrap_or(0.0);
    let total: f32 = widths.iter().sum();
    let shift = dx.max(-start).min(total - start - width);
    let center = start + width / 2.0 + shift;
    let to = widths
        .iter()
        .enumerate()
        .filter(|(j, w)| {
            *j != from && {
                let mid = starts[*j] + *w / 2.0;
                if *j < from {
                    mid < center
                } else {
                    mid <= center
                }
            }
        })
        .count();
    DotDrag { shift, to }
}

pub fn dot_shifts(widths: &[f32], from: usize, to: usize) -> Vec<f32> {
    let gap = widths.get(from).copied().unwrap_or(0.0);
    (0..widths.len())
        .map(|j| {
            if j == from {
                0.0
            } else if from < j && j <= to {
                -gap
            } else if to <= j && j < from {
                gap
            } else {
                0.0
            }
        })
        .collect()
}

pub fn moved_order(ids: &[ProfileId], from: usize, to: usize) -> Vec<ProfileId> {
    let mut out = ids.to_vec();
    if from >= out.len() || from == to {
        return out;
    }
    let id = out.remove(from);
    out.insert(to.min(out.len()), id);
    out
}
