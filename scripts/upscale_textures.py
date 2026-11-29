"""Upscale a folder of PNG textures 4x, keeping the file names: step 2 of making a texture pack (see README).

Needs VapourSynth with vs-mlrt, plus numpy and Pillow. Colour goes through the model, alpha through Lanczos.
Without --model it is vs-mlrt's own Real-ESRGAN (realesr-animevideov3); --model takes any 4x ONNX model with a
dynamic input size, e.g. 4x-UltraSharpV2. Files already present in the output folder are skipped, so an
interrupted run can be repeated.

The colour the model sees is premultiplied by alpha, so the RGB under a transparent texel cannot bleed into the
edges, and the result is unpremultiplied again. --strict t0,t1 (e.g. 0.015,0.085) adds a consistency blend:
where the model output strays from the Lanczos stretch of the original more than t0, the honest content is mixed
back in (full strength from t1), then isolated inventions are taken out by a 3x3 median; the result is also
brought down to --scale (2 halves the texel count and washes overshoot out with it).

usage: python scripts/upscale_textures.py <in_dir> <out_dir> [--model model.onnx] [--fp16] [--backend dml|ncnn]
       [--strict t0,t1] [--scale 2|4]
"""
import argparse
import collections
import os
import time

import numpy as np
import vapoursynth as vs
import vsmlrt
from PIL import Image, ImageFilter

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
    """Yields the 4x premultiplied RGB array (byte scale) of each image, in order."""
    width, height = size[0] + 2 * PAD, size[1] + 2 * PAD
    blank = core.std.BlankClip(format=vs.RGBS, width=width, height=height, length=len(images))

    def fill(n, f):
        rgba = np.asarray(images[n], dtype=np.float32)
        premul = rgba[..., :3] * (rgba[..., 3:] / 255.0)
        planes = np.pad(premul, ((PAD, PAD), (PAD, PAD), (0, 0)), mode="wrap").transpose(2, 0, 1)
        out = f.copy()
        for plane in range(3):
            np.copyto(np.asarray(out[plane]), planes[plane] / 255.0)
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
        result = np.clip(np.nan_to_num(rgb[cut:-cut, cut:-cut]) * 255.0 + 0.5, 0, 255)
        if not result.any() and np.asarray(images[n].convert("RGB")).any():
            raise RuntimeError("the model returned a black image; some models (DAT2) do that in half precision, run without --fp16")
        yield result


def strict_blend_and_clean(premul, original, scale, blend):
    """Where the model output leaves the Lanczos stretch of the original, mix the honest content back in
    (t0 starts the mix, t1 is full strength), then drop isolated invented texels with a 3x3 median."""
    t0, t1 = blend
    w4, h4 = premul.shape[1], premul.shape[0]
    rgba0 = np.asarray(original, dtype=np.float32)
    small = Image.fromarray((np.clip(rgba0[..., :3] * (rgba0[..., 3:] / 255.0), 0, 255) + 0.5).astype(np.uint8), "RGB")
    ref_rgb = np.asarray(small.resize((w4, h4), Image.LANCZOS), dtype=np.float32)
    a4 = np.asarray(original.getchannel("A").resize((w4, h4), Image.NEAREST), dtype=np.float32)
    ref_rgb = ref_rgb * (a4 / 255.0)[..., None]
    distance = np.abs(premul - ref_rgb).max(axis=2) / 255.0
    weight = np.clip((distance - t0) / (t1 - t0), 0.0, 1.0)
    mask = Image.fromarray((weight * 255).astype(np.uint8), "L").filter(ImageFilter.GaussianBlur(1.0))
    weight = np.asarray(mask, dtype=np.float32) / 255.0
    mixed = premul * (1.0 - weight[..., None]) + ref_rgb * weight[..., None]
    padded = np.pad(mixed, ((1, 1), (1, 1), (0, 0)), mode="edge")
    stack = np.stack([padded[y:y + h4, x:x + w4] for y in range(3) for x in range(3)])
    median = np.median(stack, axis=0)
    deviation = np.abs(mixed - median).max(axis=2, keepdims=True)
    return np.where(deviation > 255.0 * 0.10, median, mixed), a4


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("source")
    parser.add_argument("target")
    parser.add_argument("--model", help="4x ONNX model; default is vs-mlrt's realesr-animevideov3")
    parser.add_argument("--backend", choices=["dml", "ncnn"], default="dml")
    parser.add_argument("--fp16", action="store_true", help="half precision on the dml backend: faster, but some models (DAT2, e.g. 4x-UltraSharpV2) return black")
    parser.add_argument("--strict", metavar="T0,T1", help="consistency blend against the Lanczos stretch of the original, then a despeckle, e.g. 0.015,0.085")
    parser.add_argument("--scale", type=int, choices=(2, 4), default=4, help="final texel scale; 2 halves the 4x model output, washing overshoot out")
    args = parser.parse_args()
    blend = tuple(float(value) for value in args.strict.split(",")) if args.strict else None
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
            for name, image, premul4 in zip(chunk, images, upscale(size, images, chosen, model)):
                a4 = np.asarray(image.getchannel("A").resize((size[0] * SCALE, size[1] * SCALE), Image.NEAREST), dtype=np.float32)
                if blend:
                    premul4, a4 = strict_blend_and_clean(premul4, image, SCALE, blend)
                straight = np.clip(premul4 * 255.0 / np.maximum(a4, 1e-6)[..., None], 0, 255)
                straight[a4 <= 0] = 0  # the RGB under a fully transparent texel is noise; keep it black
                rgba = np.concatenate([straight.astype(np.uint8), a4.astype(np.uint8)[..., None]], axis=2)
                out = Image.fromarray(rgba, "RGBA")
                if args.scale != SCALE:
                    out = out.resize((size[0] * args.scale, size[1] * args.scale), Image.LANCZOS)
                # Written under another name first, so an interrupted run leaves no half-written file to be skipped.
                partial = os.path.join(target, name + ".part")
                out.save(partial, format="PNG")
                os.replace(partial, os.path.join(target, name))
                done += 1
        print(f"{size[0]}x{size[1]}: {len(names)} textures, {done} done, {time.time() - started:.0f}s", flush=True)


main()
