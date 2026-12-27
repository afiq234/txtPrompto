"""Rebuild tests/fixtures. Needs pycairo and Pillow."""
import cairo, io, pathlib, re, zipfile
from PIL import Image

out = pathlib.Path(__file__).parent.parent / "tests/fixtures"
W, H = 420, 595

PAGES = [
    ("The Tidal Clock", [
        "A tidal clock does not count hours. It counts the slow",
        "swing of the sea, which returns about fifty minutes later",
        "each day because the moon has moved on in its orbit.",
        "",
        "Sailors once called this delay the lunar retardation, a phe-",
        "nomenon every harbour master knew by heart. The sea, they",
        "said, keeps its own appointments.",
    ]),
    ("Spring and Neap", [
        "When sun and moon pull in line, the tides are largest. These",
        "are spring tides, and they have nothing to do with the season.",
        "",
        "When the two pull at right angles, their efforts partly cancel.",
        "The smaller tides that follow are called neap tides.",
    ]),
    ("Why Two Tides", [
        "The water bulges on the side facing the moon, and also on the",
        "side facing away. The second bulge surprises most readers.",
        "",
        "It exists because the pull of the moon weakens with distance,",
        "so the far ocean is left behind as the Earth is drawn forward.",
    ]),
]

def page(ctx, title, lines):
    ctx.set_source_rgb(1, 1, 1); ctx.paint(); ctx.set_source_rgb(0, 0, 0)
    ctx.select_font_face("DejaVu Serif"); ctx.set_font_size(20)
    ctx.move_to(40, 70); ctx.show_text(title)
    ctx.set_font_size(11); y = 105
    for line in lines:
        ctx.move_to(40, y); ctx.show_text(line); y += 16

buf = io.BytesIO()
pdf = cairo.PDFSurface(buf, W, H)
pdf.set_metadata(cairo.PDFMetadata.TITLE, "Tides")
ctx = cairo.Context(pdf)
for i, (title, lines) in enumerate(PAGES):
    ctx.tag_begin("Link", "") if False else None
    page(ctx, title, lines)
    pdf.add_outline(cairo.PDF_OUTLINE_ROOT, title, f"page={i + 1}", 0)
    ctx.show_page()
pdf.finish()
(out / "tides.pdf").write_bytes(buf.getvalue())

img = cairo.ImageSurface(cairo.FORMAT_RGB24, W * 3, H * 3)
ctx = cairo.Context(img); ctx.scale(3, 3); page(ctx, *PAGES[1])
img.write_to_png(str(out / "scan.png"))
rgb = Image.open(out / "scan.png").convert("L")
rgb.save(out / "scan.pdf", resolution=216)

def epub(name, files):
    with zipfile.ZipFile(out / name, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("mimetype", "application/epub+zip", zipfile.ZIP_STORED)
        z.writestr("META-INF/container.xml", '<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>')
        for path, text in files.items():
            z.writestr(path, text)

epub("tides.epub", {
    "OEBPS/book.opf": '''<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" xmlns:dc="http://purl.org/dc/elements/1.1/"><metadata><dc:title>Tides, reflowed</dc:title></metadata>
<manifest><item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/><item id="a" href="text/one%20a.xhtml" media-type="application/xhtml+xml"/><item id="b" href="text/two.xhtml" media-type="application/xhtml+xml"/></manifest>
<spine><itemref idref="a"/><itemref idref="b"/></spine></package>''',
    "OEBPS/nav.xhtml": '''<html xmlns="http://www.w3.org/1999/xhtml"><body><nav><ol><li><a href="text/one%20a.xhtml">The Tidal Clock</a><ol><li><a href="text/two.xhtml#x">Neap</a></li></ol></li></ol></nav></body></html>''',
    "OEBPS/text/one a.xhtml": '''<html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title><style>p{color:red}</style></head><body><h1>The Tidal Clock</h1><p>A tidal clock counts the <em>slow swing</em> of the <strong>sea</strong>.</p><script>alert(1)</script><ul><li>High water</li><li>Low water</li></ul></body></html>''',
    "OEBPS/text/two.xhtml": '''<html xmlns="http://www.w3.org/1999/xhtml"><body><h2>Neap</h2><blockquote><p>The sea keeps its own appointments.</p></blockquote><table><tr><th>Tide</th><th>Range</th></tr><tr><td>Spring</td><td>Large</td></tr></table></body></html>''',
})
