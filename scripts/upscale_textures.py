"""Upscale a folder of PNG textures 4x, keeping the file names: step 2 of making a texture pack (see README).

Needs VapourSynth with vs-mlrt, plus numpy and Pillow. Colour goes through the model, alpha through Lanczos.
Without --model it is vs-mlrt's own Real-ESRGAN (realesr-animevideov3); --model takes any 4x ONNX model with a
dynamic input size, e.g. 4x-UltraSharpV2. Files already present in the output folder are skipped, so an
interrupted run can be repeated.

usage: python scripts/upscale_textures.py <in_dir> <out_dir> [--model model.onnx] [--fp16] [--backend dml|ncnn]
"""
import argparse
import collections
import os
import time

import numpy as np
import vapoursynth as vs
import vsmlrt
from PIL import Image

SCALE = 4
# Texels of wrapped border added around each texture before upscaling, so tiling textures keep seamless edges.
PAD = 8
# Two tiles of 288 with the overlap below cover a padded 512 texture exactly, four a padded 1024.
TILE = 288
TILE_OVERLAP = 16
# Textures of one size go through the model as one clip of at most this many frames, which bounds the memory held.
CHUNK = 64
core = vs.core


def backend(name, fp16):
    if name == "ncnn":
        return vsmlrt.Backend.NCNN_VK(fp16=True, num_streams=1)
    return vsmlrt.Backend.ORT_DML(fp16=fp16, num_streams=1)


def sizes(source, target):
    """The textures still to do, grouped by size, without keeping them open."""
    groups = collections.defaultdict(list)
    for name in sorted(os.listdir(source)):
        if name.lower().endswith(".png") and not os.path.exists(os.path.join(target, name)):
            with Image.open(os.path.join(source, name)) as image:
                groups[image.size].append(name)
    return groups


def upscale(size, images, chosen, model):
    """Yields the 4x RGB array of each image, in order."""
    width, height = size[0] + 2 * PAD, size[1] + 2 * PAD
    blank = core.std.BlankClip(format=vs.RGBS, width=width, height=height, length=len(images))

    def fill(n, f):
        rgb = np.asarray(images[n].convert("RGB"), dtype=np.float32) / 255.0
        planes = np.pad(rgb, ((PAD, PAD), (PAD, PAD), (0, 0)), mode="wrap").transpose(2, 0, 1)
        out = f.copy()
        for plane in range(3):
            np.copyto(np.asarray(out[plane]), planes[plane])
        return out

    clip = core.std.ModifyFrame(blank, blank, fill)
    if model:
        # Heavy models (DAT2) do not take a large texture in one piece: run them in overlapping tiles.
        tiled = max(width, height) > TILE
        clip = vsmlrt.inference(
            clip,
            network_path=model,
            backend=chosen,
            tilesize=(min(TILE, width), min(TILE, height)) if tiled else None,
            # Only along a side that is cut into tiles: a strip a few texels thick is one tile across, and an
            # overlap there is larger than the tile allows.
            overlap=(TILE_OVERLAP if width > TILE else 0, TILE_OVERLAP if height > TILE else 0),
        )
    else:
        clip = vsmlrt.RealESRGAN(clip, model=vsmlrt.RealESRGANModel.animevideov3, backend=chosen)
    cut = PAD * SCALE
    for n in range(len(images)):
        frame = clip.get_frame(n)
        rgb = np.stack([np.asarray(frame[plane]) for plane in range(3)], axis=2)
        result = np.clip(np.nan_to_num(rgb[cut:-cut, cut:-cut]) * 255.0 + 0.5, 0, 255).astype(np.uint8)
        if not result.any() and np.asarray(images[n].convert("RGB")).any():
            raise RuntimeError("the model returned a black image; some models (DAT2) do that in half precision, run without --fp16")
        yield result


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("source")
    parser.add_argument("target")
    parser.add_argument("--model", help="4x ONNX model; default is vs-mlrt's realesr-animevideov3")
    parser.add_argument("--backend", choices=["dml", "ncnn"], default="dml")
    parser.add_argument("--fp16", action="store_true", help="half precision on the dml backend: faster, but some models (DAT2, e.g. 4x-UltraSharpV2) return black")
    args = parser.parse_args()
    source, target = args.source, args.target
    model = os.path.abspath(args.model) if args.model else None
    chosen = backend(args.backend, args.fp16)
    os.makedirs(target, exist_ok=True)
    started = time.time()
    done = 0
    for size, names in sorted(sizes(source, target).items()):
        for start in range(0, len(names), CHUNK):
            chunk = names[start : start + CHUNK]
            images = [Image.open(os.path.join(source, name)).convert("RGBA") for name in chunk]
            for name, image, rgb in zip(chunk, images, upscale(size, images, chosen, model)):
                alpha = image.getchannel("A").resize((size[0] * SCALE, size[1] * SCALE), Image.LANCZOS)
                out = Image.fromarray(rgb, "RGB")
                out.putalpha(alpha)
                # Written under another name first, so an interrupted run leaves no half-written file to be skipped.
                partial = os.path.join(target, name + ".part")
                out.save(partial, format="PNG")
                os.replace(partial, os.path.join(target, name))
                done += 1
        print(f"{size[0]}x{size[1]}: {len(names)} textures, {done} done, {time.time() - started:.0f}s", flush=True)


main()
