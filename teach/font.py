import sys

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

build = FontBuilder(1000, isTTF=True)
names = [".notdef", "blank"]
build.setupGlyphOrder(names)
build.setupCharacterMap({32: "blank"})
pen = TTGlyphPen(None)
pen.moveTo((0, -200))
for point in (0, 800), (500, 800), (500, -200):
    pen.lineTo(point)
pen.closePath()
box = pen.glyph()
build.setupGlyf({name: box for name in names})
build.setupHorizontalMetrics({name: (500, 0) for name in names})
build.setupHorizontalHeader(ascent=800, descent=-200)
build.setupNameTable({"familyName": "Kashf", "styleName": "Regular"})
build.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
build.setupPost()
build.save(sys.argv[1])
