#!/usr/bin/env python3
"""Find the challenge grid inside a screenshot, without the page telling us.

The dialog is a coloured header over a square of photo tiles separated by thin
light gaps. Counting the gaps gives the row and column count, and the square
gives the exact crop the model should see.
"""

from __future__ import annotations

import numpy as np
from PIL import Image


def _gaps(profile: np.ndarray, limit: float = 0.10) -> list[int]:
    return [index for index, value in enumerate(profile) if value < limit]


def detect_grid(image: Image.Image, box: tuple[float, float, float, float], scale: float):
    crop = image.crop(
        (
            int(box[0] * scale),
            int(box[1] * scale),
            int((box[0] + box[2]) * scale),
            int((box[1] + box[3]) * scale),
        )
    ).convert("RGB")
    pixels = np.asarray(crop).astype(int)
    is_blue = ((pixels[:, :, 2] > 200) & (pixels[:, :, 0] < 150) & (pixels[:, :, 1] < 200)).mean(axis=1)
    header = np.where(is_blue > 0.5)[0]
    if len(header) == 0:
        return None
    top = int(header.max() + 6)
    side = int((box[2] - 12) * scale)
    left = int(6 * scale)
    square = pixels[top : top + side, left : left + side]
    if square.shape[0] < side * 0.9 or square.shape[1] < side * 0.9:
        return None
    dark = (square.sum(axis=2) < 690)
    columns = _gaps(dark.mean(axis=0))
    rows = _gaps(dark.mean(axis=1))
    if not columns or not rows:
        return None
    def interior(values, size):
        if not values:
            return 0
        count = 0
        index = 0
        while index < len(values):
            start = values[index]
            end = start
            while end + 1 < size and (end + 1) in values:
                end += 1
            if start > 0 and end < size - 1:
                count += 1
            index = end + 1
        return count

    column_starts = [None] * interior(columns, side)
    row_starts = [None] * interior(rows, side)
    return {
        "crop": (
            box[0] + left / scale,
            box[1] + top / scale,
            box[0] + (left + side) / scale,
            box[1] + (top + side) / scale,
        ),
        "cols": len(column_starts),
        "rows": len(row_starts),
        "cut": (left, top, side, scale),
    }
