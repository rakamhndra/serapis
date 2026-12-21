# Brand asset generation

`generate_brand_assets.py` derives `assets/brand/serapis.ico` and `assets/brand/serapis-icon-64.rgba` from the original `assets/brand/serapis-symbol.png` export.

The generator requires Pillow; the ICO and PNG containers are written with the Python standard library.

Run from the repository root:

```text
python tools/brand/generate_brand_assets.py
python tools/brand/generate_brand_assets.py --check
```

The raw-byte `--check` mode targets the same Python, zlib, and Pillow 13.0.0 toolchain used to generate the committed assets.

The ICO contains 16, 24, 32, 48, 64, 128, and 256 px frames.
The 256 px frame is PNG-compressed and the smaller frames are 32-bit RGBA DIB images.
The raw RGBA asset is 64 by 64 pixels, top-down, 16,384 bytes.
