"""Pack the pinned Archipelago launcher icon for the private native preview."""
import hashlib
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / '.tools/unitypy'))
from PIL import Image, ImageFilter

ASSETS = ROOT / '.tools/ap-item-ui-assets'
SOURCE = ASSETS / 'archipelago-icon.png'
SHA256 = '55b8e964106cde2f52839e9bb5cdcceb95e427dce00a71892b116c91118e9273'


def main():
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != SHA256:
        raise ValueError('Unexpected Archipelago launcher icon hash')
    with Image.open(SOURCE) as icon:
        rgba = icon.convert('RGBA')
        for size, logo_size in ((48, 38), (64, 44)):
            art = rgba.resize((logo_size, logo_size), Image.Resampling.LANCZOS)
            square = Image.new('RGBA', (size, size))
            margin = (size - logo_size) // 2
            square.paste(art, (margin, margin))
            if size == 48:
                # Fit the one-pixel stroke inside the original 40-pixel badge.
                outline = Image.new('RGBA', square.size, (22, 24, 35, 255))
                outline.putalpha(square.getchannel('A').filter(ImageFilter.MaxFilter(3)))
                square = Image.alpha_composite(outline, square)
            # Unity receives the bottom row first.
            pixels = square.transpose(Image.Transpose.FLIP_TOP_BOTTOM).tobytes()
            filename = 'ap-preview-48.rgba' if size == 48 else 'ap-item-64.rgba'
            (ASSETS / filename).write_bytes(pixels)
    print('Prepared 48 × 48 and 64 × 64 transparent AP preview sprites.')


if __name__ == '__main__':
    main()
