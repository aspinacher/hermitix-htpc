#!/usr/bin/env python3
"""make_epub.py — 最小合法 EPUB 生成（播种测试数据用）。

用法: python make_epub.py <out.epub> <title> <salt>
结构过 hermitix book 域双判嗅探（BookFormats.sniffZip）：首条目 mimetype(stored) = application/epub+zip，
其余条目 deflate；含合法 EOCD。内容=确定性占位章节（测试数据，非真实作品）。
"""
import sys
import zipfile


def main():
    out, title, salt = sys.argv[1], sys.argv[2], sys.argv[3]
    paras = "".join(
        "<p>Chapter {c} paragraph {p}. The quick brown fox jumps over the lazy dog while the seed data settles into place. Marker {s}-{c}-{p}.</p>".format(c=c, p=p, s=salt)
        for c in range(1, 5) for p in range(1, 4)
    )
    container = "".join([
        "<?xml version=\"1.0\"?>",
        "<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">",
        "  <rootfiles>",
        "    <rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>",
        "  </rootfiles>",
        "</container>",
    ])
    opf = "".join([
        "<?xml version=\"1.0\"?>",
        "<package version=\"3.0\" xmlns=\"http://www.idpf.org/2007/opf\" unique-identifier=\"bookid\">",
        "  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">",
        "    <dc:identifier id=\"bookid\">urn:seed:" + title + "</dc:identifier>",
        "    <dc:title>" + title + "</dc:title>",
        "    <dc:language>en</dc:language>",
        "  </metadata>",
        "  <manifest>",
        "    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>",
        "    <item id=\"ch1\" href=\"chapter1.xhtml\" media-type=\"application/xhtml+xml\"/>",
        "  </manifest>",
        "  <spine><itemref idref=\"ch1\"/></spine>",
        "</package>",
    ])
    nav = "".join([
        "<?xml version=\"1.0\"?>",
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\">",
        "<head><title>Navigation</title></head>",
        "<body><nav epub:type=\"toc\"><ol><li><a href=\"chapter1.xhtml\">Book</a></li></ol></nav></body>",
        "</html>",
    ])
    chapter = "".join([
        "<?xml version=\"1.0\"?>",
        "<html xmlns=\"http://www.w3.org/1999/xhtml\">",
        "<head><title>" + title + "</title></head>",
        "<body><h1>" + title + "</h1>" + paras + "</body>",
        "</html>",
    ])
    with zipfile.ZipFile(out, "w") as zf:
        # mimetype 必须首条目且 stored（EPUB 规范 + 服务端嗅探判据）
        zf.writestr("mimetype", "application/epub+zip", compress_type=zipfile.ZIP_STORED)
        zf.writestr("META-INF/container.xml", container)
        zf.writestr("OEBPS/content.opf", opf)
        zf.writestr("OEBPS/nav.xhtml", nav)
        zf.writestr("OEBPS/chapter1.xhtml", chapter)


if __name__ == "__main__":
    main()
