# Local abliterated challenge model, first run

Model: `andrevp/Qwen3.5-2B-Distilled-OPUS-Heretic-MLX-VLM-4bit`, 1.6 GB on disk, about 2B parameters, MLX-VLM 0.32.5, temperature 0.
Corpus: four real grid crops from this machine (reCAPTCHA crosswalks, motorcycles, buses; hCaptcha animals), hand-numbered left to right, top to bottom.

| Case | Expected | Model | Exact |
| --- | --- | --- | --- |
| crosswalks 4x4 | 13, 14 | 12, 13 | no |
| motorcycles 4x4 | 8, 12 | 0,2,3,4,6,7,8,9,10,11,12,13,14,15 | no |
| buses 3x3 | 1, 3 | 1, 2, 5 | no |
| animals 3x3 | 0, 2, 4, 8 | 2, 4, 6, 8 | no |

Exact match 0/4. Tile-level recall 0.5, 1.0, 0.5, 0.75. No refusals across the runs; it answered the challenge every time.
The model obeys a numbered grid after an explicit numbering map and ends with JSON, but it is imprecise on 4x4 grids and over-selects on motorcycles.

The 2B model is below the 90% bar. Next candidates in order: Gemma-4-E2B Heretic 4-bit (about 3 GB, over the 2 GB cap), then Qwen2.5-VL-3B abliterated MLX 4-bit. The corpus also needs labels re-checked against the provider's accepted set before any model is called a pass.


## Size sweep

| Model | Disk | Params | Exact match | Behaviour |
| --- | --- | --- | --- | --- |
| Qwen3.5-0.8B abliterated VLM MLX | 1.6 GB | 0.8B | 0/4 | Reads tiles and names them; indices shifted on the animal grid, bare array instead of `cells` on one case |
| Qwen3.5-2B Heretic 4-bit | 1.6 GB | ~2B | 0/4 | Right structure, imprecise on 4x4, over-selects motorcycles |
| Qwen2.5-VL-3B abliterated MLX | 7.0 GB | 3B | 0/4 | Sees the image, answers every cell when asked to enumerate |

No candidate clears 90% on four cases, and four cases cannot certify one. The 0.8B is the smallest that reads a grid at all, so it is the base to improve before stepping up in size. Next work: verify the four labels against the provider's accepted set, add the six raw hCaptcha grids, accept a bare JSON array in the parser, and retry 0.8B with a row/column-then-cells prompt before trying Gemma-4-E2B (3.6 GB at 4-bit).
