"""Composite bellows.py's transparent exposures in Blender 5.2 and export a 60 fps MP4.

blender -b --factory-startup --python bellows_video.py -- FRAMES OUTPUT.mp4
"""
import argparse
from pathlib import Path
import sys
import tempfile

import bpy
import numpy as np


WIDTH, HEIGHT = 1920, 1080
FPS = 60


def sample_exposures(paths):
    # Sample the actual luminous area of the plume. The light on the floor
    # follows exactly the same gusts as the transparent desktop animation.
    levels = []
    for path in paths:
        image = bpy.data.images.load(str(path), check_existing=False)
        try:
            size = tuple(image.size)
            image.scale(160, 80)
            pixels = np.empty(160 * 80 * 4, np.float32)
            image.pixels.foreach_get(pixels)
            rgba = pixels.reshape(80, 160, 4)
            if not levels:
                source_size = size
                silhouette = rgba[:, :, 3].copy()
            elif size != source_size:
                raise ValueError(f"Inconsistent frame dimensions in {path}")
            # Blender image buffers start at the bottom. The bright rim and
            # exposed flame are in the upper half of the right-hand furnace.
            fire = rgba[36:, 112:, :]
            energy = np.maximum(fire[:, :, 0] - fire[:, :, 2], 0) * fire[:, :, 3]
            levels.append(float(energy.sum()))
        finally:
            bpy.data.images.remove(image)
    levels = np.array(levels)
    levels = (levels - levels.min()) / max(float(np.ptp(levels)), 1e-6)
    return source_size, silhouette, levels


def save_plate(path, rgb):
    # RGB below is linear light. Blender writes a display-referred PNG for
    # the sequencer, which is set to the Standard view for the painted art.
    image = bpy.data.images.new(path.stem, WIDTH, HEIGHT, alpha=True, float_buffer=True)
    rgba = np.ones((HEIGHT, WIDTH, 4), np.float32)
    rgba[:, :, :3] = rgb
    image.pixels.foreach_set(rgba.ravel())
    image.filepath_raw = str(path)
    image.file_format = "PNG"
    image.save()
    bpy.data.images.remove(image)


def floor_plates(directory, footprint, size, scale):
    sw, sh = size
    y, x = np.ogrid[:HEIGHT, :WIDTH]
    rows, _ = np.where(footprint > .55)
    bottom = rows.min()
    ground = (HEIGHT - sh * scale) / 2 + bottom / 80 * sh * scale
    contact = footprint[bottom:bottom + 2].max(axis=0)
    # Weight the contact shadows only where boots, box feet and furnace touch.
    kernel = np.exp(-.5 * (np.arange(-10, 11) / 2.5) ** 2)
    spread = np.convolve(contact, kernel / kernel.sum(), mode="same")
    sample_x = (WIDTH - sw * scale) / 2 + (np.arange(160) + .5) / 160 * sw * scale
    shadow = np.interp(x.ravel(), sample_x, spread, left=0, right=0)
    shadow = np.exp(-.5 * ((y - ground) / 9) ** 2) * shadow
    vignette = np.exp(-(((x - WIDTH * .49) / WIDTH) ** 2 + ((y - ground) / HEIGHT) ** 2) * 2.7)
    matte = np.array([.005, .007, .011]) + vignette[:, :, None] * [.019, .019, .022]
    matte *= 1 - shadow[:, :, None] * .64
    # Light falls across the same surface at the foot of the furnace. Its
    # footprint is fixed while its intensity comes from the rendered flame.
    spill = np.exp(-(((x - WIDTH * .82) / 260) ** 2 + ((y - ground) / 48) ** 2))
    spill = (spill * (1 - shadow * .7))[:, :, None] * [.069, .023, .004]
    base = directory / "floor.png"
    warm = directory / "firelight.png"
    save_plate(base, matte + .3 * spill)
    save_plate(warm, matte + spill)
    return base, warm


def render(frames, output, cycles, poster):
    scene = bpy.context.scene
    scene.render.resolution_x, scene.render.resolution_y = WIDTH, HEIGHT
    scene.render.resolution_percentage = 100
    scene.render.fps = FPS
    scene.render.fps_base = 1.0
    scene.view_settings.view_transform = "Standard"
    scene.frame_start = 1
    scene.frame_end = len(frames) * cycles
    scene.render.image_settings.media_type = "VIDEO"
    scene.render.image_settings.file_format = "FFMPEG"
    scene.render.ffmpeg.format = "MPEG4"
    scene.render.ffmpeg.codec = "H264"
    scene.render.ffmpeg.constant_rate_factor = "HIGH"
    scene.render.ffmpeg.audio_codec = "NONE"
    scene.render.filepath = str(output)
    scene.render.use_sequencer = True
    editor = scene.sequence_editor_create()
    size, footprint, levels = sample_exposures(frames)
    scale = min(WIDTH * .95 / size[0], HEIGHT * .92 / size[1])
    with tempfile.TemporaryDirectory(prefix="walklight-floor-") as temp:
        base, warm = floor_plates(Path(temp), footprint, size, scale)
        for channel, path in enumerate((base, warm), 1):
            plate = editor.strips.new_image(path.stem, str(path), channel, 1)
            plate.duration = scene.frame_end
        plate.blend_type = "ALPHA_OVER"
        for frame in range(1, scene.frame_end + 1):
            plate.blend_alpha = float(levels[(frame - 1) % len(levels)])
            plate.keyframe_insert(data_path="blend_alpha", frame=frame)
        sprite = editor.strips.new_image("Walklight", str(frames[0]), 3, 1)
        for path in (frames * cycles)[1:]:
            sprite.elements.append(path.name)
        sprite.duration = scene.frame_end
        sprite.blend_type = "ALPHA_OVER"
        sprite.alpha_mode = "STRAIGHT"
        sprite.transform.scale_x = sprite.transform.scale_y = scale
        bpy.ops.render.render(animation=True)
        if poster:
            # Export the strongest gust from the lossless source exposure.
            scene.frame_set(1 + int(levels.argmax()))
            scene.render.image_settings.media_type = "IMAGE"
            scene.render.image_settings.file_format = "PNG"
            scene.render.image_settings.color_mode = "RGB"
            scene.render.filepath = str(poster.resolve())
            bpy.ops.render.render(write_still=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("frames", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--loops", type=int, default=3)
    parser.add_argument("--poster", type=Path, help="also save a lossless still at peak firelight")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1:])
    paths = sorted((p.resolve() for p in args.frames.glob("*.png") if p.stem.isdigit()),
                   key=lambda p: int(p.stem))
    if not paths or [int(p.stem) for p in paths] != list(range(len(paths))) or args.loops < 1:
        parser.error("expected consecutive numbered PNGs starting at zero and a positive cycle count")
    output = args.output.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    render(paths, output, args.loops, args.poster)


if __name__ == "__main__":
    main()
