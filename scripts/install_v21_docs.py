"""One-off: install the v2.1.4 design docs (docx) as repo markdown under docs/.

Adds a short provenance header to each file, then writes it beside the docx source.
Run once when a new doc package arrives; not part of any build.
"""
from pathlib import Path

import docx
from docx.table import Table
from docx.text.paragraph import Paragraph

SRC = Path("aidulc-v2.1.4-docs-20261201T070948Z-1-001/aidulc-v2.1.4-docs")
OUT = Path("docs")
MAP = {
    "README.md.docx": "00_V2_1_README.md",
}

# docx 的自动编号会把一个私用区字符 (U+E000~U+F8FF) 塞进段落开头, 转换后
# 变成看不见的垃圾, 还会让 markdown 标题/列表识别失败 —— 统一剥掉。
_PUA = {c: None for c in range(0xE000, 0xF900)}


def iter_blocks(parent):
    for child in parent.element.body.iterchildren():
        tag = child.tag.split("}")[-1]
        if tag == "p":
            yield Paragraph(child, parent)
        elif tag == "tbl":
            yield Table(child, parent)


def dump(path: Path) -> str:
    d = docx.Document(str(path))
    out = []
    for block in iter_blocks(d):
        if isinstance(block, Paragraph):
            text = block.text.strip().translate(_PUA)
            if not text:
                continue
            style = (block.style.name or "").lower()
            if style.startswith("heading"):
                lvl = "".join(ch for ch in style if ch.isdigit()) or "2"
                out.append("#" * max(1, min(int(lvl), 6)) + " " + text)
            elif style.startswith("title"):
                out.append("# " + text)
            elif style.startswith("list"):
                out.append("- " + text)
            else:
                out.append(text)
        else:
            rows = []
            for row in block.rows:
                cells = [" ".join(c.text.split()) for c in row.cells]
                rows.append("| " + " | ".join(cells) + " |")
            if rows:
                out.append("")
                out.append(rows[0])
                out.append("|" + "---|" * (rows[0].count("|") - 1))
                out.extend(rows[1:])
                out.append("")
    return "\n".join(out) + "\n"


header = (
    "<!-- 由 aidulc-v2.1.4-docs 设计包 (docx) 原样转换, 是 2.1 的权威规范。\n"
    "     改动规则见 docs/05_IMPLEMENTATION_WBS_V2_1.md; 视觉稿在 design/mockups/。 -->\n\n"
)

count = 0
for docx_path in sorted(SRC.rglob("*.docx")):
    rel = docx_path.relative_to(SRC)
    name = MAP.get(rel.name, rel.name[: -len(".docx")])
    body = dump(docx_path)
    target = OUT / name
    target.write_text(header + body, encoding="utf-8")
    print(f"{docx_path} -> {target}")
    count += 1
print(f"installed {count} docs")
