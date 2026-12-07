"""
Compares the Rust Metadata Stripper with the Python app's own code on pictures made here with Pillow: the table
each one shows for the same file, and the clean copies each one makes (no metadata left, turned the same way,
the same frames, the same pixels give or take JPEG noise).

    python3 luminescent-rs/tools/check_metadata_python.py

It needs only Pillow (the repo's .venv has it). The functions are taken out of modules/metadata.py without
importing it, because the module itself needs Qt. Everything happens in a temp folder.
"""
import ast
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageChops, ImageCms, ImageStat, PngImagePlugin
from PIL.TiffImagePlugin import IFDRational

REPO = Path(__file__).resolve().parents[2]
WANTED = {"read_image_meta", "strip_image", "read_video_meta", "SUPPORTED_IMAGE", "_FMT", "_FFMPEG_HOW"}


def python_metadata():
    """read_image_meta and strip_image from modules/metadata.py, as they are, without Qt."""
    tree = ast.parse((REPO / "modules" / "metadata.py").read_text(encoding="utf-8"))
    keep = []
    for node in tree.body:
        if isinstance(node, ast.FunctionDef) and node.name in WANTED:
            keep.append(node)
        elif isinstance(node, ast.Assign) and any(getattr(t, "id", "") in WANTED for t in node.targets):
            keep.append(node)
    space = {"Path": Path, "os": os, "sys": sys, "json": json, "subprocess": subprocess}
    exec(compile(ast.Module(body=keep, type_ignores=[]), "metadata.py", "exec"), space)
    return space


def gradient(mode, size):
    w, h = size
    img = Image.new("RGB", size)
    img.putdata([(x * 255 // w, y * 255 // h, (x + y) * 255 // (w + h)) for y in range(h) for x in range(w)])
    return img.convert(mode)


def samples(folder: Path) -> list[Path]:
    icc = ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")).tobytes()
    exif = Image.Exif()
    exif[0x010F] = "Phone Co"
    exif[0x0110] = "Model X"
    exif[0x0112] = 6
    exif[0x0131] = "Editor 1.0"
    exif[0x0132] = "2026:11:23 14:30:00"
    exif[0x011A] = IFDRational(72, 1)
    exif[0x011B] = IFDRational(72, 1)
    exif[0x0128] = 2
    exif[0x8825] = {
        0: b"\x02\x03\x00\x00",
        1: "N",
        2: (IFDRational(52, 1), IFDRational(30, 1), IFDRational(1234, 100)),
        3: "E",
        4: (IFDRational(13, 1), IFDRational(24, 1), IFDRational(0, 1)),
        5: b"\x00",
        6: IFDRational(345, 10),
    }
    made = []

    def save(name, img, **kw):
        path = folder / name
        img.save(path, **kw)
        made.append(path)

    save("photo.jpg", gradient("RGB", (64, 32)), exif=exif, icc_profile=icc, comment=b"holiday", quality=90,
         dpi=(300, 300))
    save("grey.jpg", gradient("L", (40, 20)), progressive=True)
    save("cmyk.jpg", gradient("CMYK", (20, 10)))
    info = PngImagePlugin.PngInfo()
    info.add_text("Author", "Someone")
    info.add_itxt("XML:com.adobe.xmp", "<x:xmpmeta xmlns:x='adobe:ns:meta/'/>")
    save("plain.png", gradient("RGBA", (30, 20)), pnginfo=info, dpi=(96, 96), icc_profile=icc, exif=exif)
    save("palette.png", gradient("RGB", (16, 16)).convert("P"), transparency=0)
    frames = [gradient("RGB", (24, 24)).rotate(a).convert("P") for a in (0, 90, 180)]
    save("anim.gif", frames[0], save_all=True, append_images=frames[1:], duration=[100, 200, 300], loop=0,
         comment=b"made here")
    still = Image.Exif()
    still[0x0112] = 3
    still[0x010F] = "Phone Co"
    save("still.webp", gradient("RGB", (32, 16)), exif=still, icc_profile=icc, lossless=True)
    rgba = [gradient("RGBA", (24, 24)).rotate(a) for a in (0, 90, 180)]
    save("anim.webp", rgba[0], save_all=True, append_images=rgba[1:], duration=100, loop=2, exif=still,
         lossless=True)
    save("pic.bmp", gradient("RGB", (20, 12)))
    save("pic.tiff", gradient("RGB", (20, 12)), compression="tiff_lzw", description="a tiff")
    return made


def rust(*args) -> str:
    return subprocess.run(["cargo", "run", "--quiet", "-p", "lum-metadata", "--example", "meta", "--", *args],
                          cwd=REPO / "luminescent-rs", check=False, capture_output=True, text=True).stdout


# rows Pillow fills in from details of its own (frame counts, decoder state) that the table does not need to
# match; they are listed so a change shows up, but they do not fail the check
LOOSE = ("Image:extension", "Image:exif_offset", "Image:background")


def compare_tables(py_tables, rust_tables) -> int:
    failures = 0
    for path, want in py_tables.items():
        got = rust_tables.get(path, {})
        name = Path(path).name
        for key in sorted(set(want) | set(got)):
            a, b = want.get(key), got.get(key)
            if a == b:
                continue
            strict = key.startswith(("EXIF:", "GPS:", "Format:", "Stream")) or key in (
                "Image:format", "Image:size", "Image:mode")
            loose = key in LOOSE
            tag = "DIFF" if strict and not loose else "note"
            failures += tag == "DIFF"
            print(f"  {tag} {name} {key}: python {a!r}, rust {b!r}")
    return failures


# what a TIFF writer puts in every file about the pixels themselves; nothing about the camera or the person
TIFF_STRUCTURE = {"EXIF:ResolutionUnit", "EXIF:XResolution", "EXIF:YResolution", "EXIF:SampleFormat",
                  "EXIF:Predictor", "EXIF:PlanarConfiguration"}
METADATA_ROWS = ("Image:exif", "Image:icc_profile", "Image:xmp", "Image:comment", "Image:photoshop",
                 "Image:Author", "Image:XML:com.adobe.xmp")


def compare_copies(meta, sources, py_dir: Path, rust_dir: Path) -> int:
    failures = 0
    for src in sources:
        mine, theirs = rust_dir / src.name, py_dir / src.name
        # a TIFF's own structure (sizes, strips) is in its first IFD, so the Python copy has those rows too
        python_rows = meta["read_image_meta"](theirs)
        left = [k for k in meta["read_image_meta"](mine)
                if (k.startswith(("EXIF:", "GPS:")) and k not in python_rows and k not in TIFF_STRUCTURE)
                or k in METADATA_ROWS]
        if left:
            print(f"  DIFF {src.name}: the Rust copy still has {left}")
            failures += 1
        with Image.open(mine) as a, Image.open(theirs) as b:
            if a.size != b.size:
                print(f"  DIFF {src.name}: Rust made {a.size}, Python {b.size}")
                failures += 1
                continue
            frames = (getattr(a, "n_frames", 1), getattr(b, "n_frames", 1))
            if frames[0] != frames[1]:
                print(f"  DIFF {src.name}: Rust kept {frames[0]} frames, Python {frames[1]}")
                failures += 1
            diff = ImageStat.Stat(ImageChops.difference(a.convert("RGBA"), b.convert("RGBA"))).mean
            if max(diff) > 8:
                print(f"  DIFF {src.name}: the pixels differ by {[round(d, 1) for d in diff]} on average")
                failures += 1
    return failures


def check_video(meta, tmp: Path) -> int:
    """A short clip with a title and a location: the same table, and a copy without them."""
    clip = tmp / "in" / "clip.mp4"
    made = subprocess.run(["ffmpeg", "-v", "quiet", "-f", "lavfi", "-i", "testsrc=duration=1:size=64x48:rate=10",
                           "-metadata", "title=Holiday", "-metadata", "location=+52.5200+013.4050/",
                           "-c:v", "mpeg4", str(clip)], check=False)
    if made.returncode != 0:
        print("Video: skipped (no ffmpeg)")
        return 0
    print("Video:")
    failures = compare_tables({str(clip): meta["read_video_meta"](clip)},
                              json.loads(rust("table", str(clip)) or "{}"))
    out = tmp / "video-out"
    print(rust("strip", str(out), "95", str(clip)).strip())
    tags = [k for k in meta["read_video_meta"](out / "clip.mp4") if k in ("Format:tag:title", "Format:tag:location")]
    if tags:
        print(f"  DIFF clip.mp4: the Rust copy still has {tags}")
        failures += 1
    return failures


def main():
    meta = python_metadata()
    with tempfile.TemporaryDirectory(prefix="lummeta-") as tmp:
        tmp = Path(tmp)
        src = tmp / "in"
        src.mkdir()
        sources = samples(src)
        py_tables = {str(p): meta["read_image_meta"](p) for p in sources}
        rust_tables = json.loads(rust("table", *map(str, sources)) or "{}")
        print("Tables (python against rust):")
        failures = compare_tables(py_tables, rust_tables)

        py_out, rust_out = tmp / "py", tmp / "rust"
        py_out.mkdir()
        for p in sources:
            meta["strip_image"](p, py_out / p.name, 95)
        print(rust("strip", str(rust_out), "95", *map(str, sources)).strip())
        print("Clean copies:")
        failures += compare_copies(meta, sources, py_out, rust_out)
        failures += check_video(meta, tmp)
    if failures:
        print(f"FAILED: {failures} differences")
        sys.exit(1)
    print("OK: the Rust tables and clean copies match the Python app's (notes are rows Pillow adds on its own)")


if __name__ == "__main__":
    main()
