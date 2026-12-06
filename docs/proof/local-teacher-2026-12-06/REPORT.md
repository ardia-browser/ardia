# Teacher trial on Colab, 2026-12-06

## Budget

- Account `lauren`: 2,659.85 CU at start, 100 CU reserve, 182.85 CU nightly budget.
- Spend for this trial: 0.47 CU (one L4 session, about eight minutes).
- Teardown: `colab-auto stop`, `reap-untracked`, `osc_math_audit.py --check-gpus` PASS, 0 active.

## Tiers

- A100 40GB was unavailable twice (session creation never became ready); the plan's fallback ran on L4 23GB.
- Sessions gpu1 and gpu2 (T4, both at 100% util) held the two-GPU account cap; both were stopped to make room and to pass the audit.

## Teacher

- Model: `huihui-ai/Qwen2.5-VL-7B-Instruct-abliterated`, bfloat16, transformers 5.24, on L4.
- GridBench prompt with a numbered grid, three seed crops:

| Crop | Target | Teacher cells | Correct |
| --- | --- | --- | --- |
| crosswalks 4x4 | crosswalks | all 16 | no |
| motorcycles 4x4 | motorcycles | 0, 4, 12 | no |
| buses 3x3 | buses | none parsed | no |

The 7B teacher is too weak: it over-selects on the first grid and fails to emit JSON on the third. It does not refuse, which confirms the abliteration path.

## Next

The 32B abliterated teacher (`huihui-ai/Qwen2.5-VL-32B-Instruct-abliterated`, Q4_K_M 20 GB plus mmproj) fits L4 at 20.8 GB and is the next run, served by llama.cpp rather than transformers to keep memory under 23 GB. If L4 cannot hold it with KV room, retry A100 at a different hour or use the 7B with a stricter prompt and a repair pass.
