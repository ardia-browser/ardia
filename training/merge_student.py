#!/usr/bin/env python3
"""Merge a LoRA into the base weights and quantize the result for shipping."""

from __future__ import annotations

import argparse
import json
import shutil
from pathlib import Path

COPY = (
    "chat_template.jinja",
    "preprocessor_config.json",
    "processor_config.json",
    "tokenizer.json",
    "tokenizer_config.json",
    "vocab.json",
    "special_tokens_map.json",
    "generation_config.json",
    "video_preprocessor_config.json",
    "merges.txt",
)


def fuse(value, LoRALinear, nn):
    """Replace every LoRA wrapper with the plain linear it fuses into."""
    if isinstance(value, LoRALinear):
        return value.fuse()
    if isinstance(value, nn.Module):
        for name, child in value.children().items():
            fused = fuse(child, LoRALinear, nn)
            if fused is not None:
                value[name] = fused
        return None
    if isinstance(value, list):
        for index, child in enumerate(value):
            fused = fuse(child, LoRALinear, nn)
            if fused is not None:
                value[index] = fused
        return None
    if isinstance(value, dict):
        for name, child in list(value.items()):
            fused = fuse(child, LoRALinear, nn)
            if fused is not None:
                value[name] = fused
    return None


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", required=True)
    parser.add_argument("--adapter", required=True)
    parser.add_argument("--merged", required=True)
    parser.add_argument("--quantized", required=True)
    parser.add_argument("--bits", type=int, default=4)
    parser.add_argument("--group-size", type=int, default=64)
    parser.add_argument("--skip-quantize", action="store_true")
    args = parser.parse_args()

    import mlx.nn as nn
    from mlx_vlm.trainer.peft.utils import LoRALinear
    from mlx_vlm.utils import load, load_config

    base = Path(args.base)
    merged = Path(args.merged)
    merged.mkdir(parents=True, exist_ok=True)
    model, _processor = load(str(base), adapter_path=args.adapter)
    fuse(model, LoRALinear, nn)
    model.save_weights(str(merged / "model.safetensors"))
    config = load_config(base)
    for name in COPY:
        source = base / name
        if source.exists():
            shutil.copy(source, merged / name)
    (merged / "config.json").write_text(json.dumps(config, indent=2))
    size = (merged / "model.safetensors").stat().st_size
    print(f"merged {merged} {size / 1e9:.2f} GB", flush=True)
    if args.skip_quantize:
        return

    quantized = Path(args.quantized)
    quantized.mkdir(parents=True, exist_ok=True)
    model, _processor = load(str(base), adapter_path=args.adapter)
    fuse(model, LoRALinear, nn)
    nn.quantize(model, group_size=args.group_size, bits=args.bits)
    model.save_weights(str(quantized / "model.safetensors"))
    config = dict(load_config(base))
    config["quantization"] = {"group_size": args.group_size, "bits": args.bits}
    config["quantization_config"] = {"group_size": args.group_size, "bits": args.bits}
    (quantized / "config.json").write_text(json.dumps(config, indent=2))
    for name in COPY:
        source = base / name
        if source.exists():
            shutil.copy(source, quantized / name)
    size = (quantized / "model.safetensors").stat().st_size
    print(f"quantized {quantized} {size / 1e9:.2f} GB", flush=True)


if __name__ == "__main__":
    main()
