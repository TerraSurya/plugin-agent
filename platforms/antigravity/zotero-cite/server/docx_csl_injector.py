"""OOXML (.docx) Live CSL & Native Word Citation Field Auditor & Injector.

Inspects or converts plain-text IEEE bracket citations ([1], [2, 3], [4]–[6]) and
References sections in Word (.docx) manuscripts into authentic Word complex fields:
  - Zotero dialect:   ` ADDIN ZOTERO_ITEM CSL_CITATION {...} ` + ` ADDIN ZOTERO_BIBL {"uncited":[],"omitted":[],"custom":[]} CSL_BIBLIOGRAPHY `
  - Mendeley dialect: ` ADDIN CSL_CITATION {... "mendeley": {...}} ` + ` ADDIN Mendeley Bibliography CSL_BIBLIOGRAPHY `
  - Word dialect:     ` CITATION <Tag1> \\l 1033 [\\m <Tag2> ...] ` + ` BIBLIOGRAPHY \\l 1033 ` backed by `customXml/item1.xml` (`b:Sources`)

Preserves run formatting (font, size, bold, italic, color, hanging indent, tabs) and writes
matching OOXML parts (`customXml/item1.xml`, `docProps/custom.xml`) so MS Word, WordCraft,
LibreOffice Writer, Zotero Word Integration, and Mendeley recognize the document natively.
"""

from __future__ import annotations

import copy
import errno
import hashlib
import json
import os
import re
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path
from typing import Any

from csl_formatter import (
    deterministic_uuid,
    deterministic_zotero_key,
    normalize_to_csl_item,
)

W_NS = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
XML_NS = "http://www.w3.org/XML/1998/namespace"
REL_NS = "http://schemas.openxmlformats.org/package/2006/relationships"
CT_NS = "http://schemas.openxmlformats.org/package/2006/content-types"
CP_NS = "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties"
VT_NS = "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"
B_NS = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography"
DS_NS = "http://schemas.openxmlformats.org/officeDocument/2006/customXml"

NS = {"w": W_NS}

# Register standard OOXML prefixes so ElementTree serializes clean tags
for _pfx, _uri in [
    ("w", W_NS),
    ("wpc", "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas"),
    ("mc", "http://schemas.openxmlformats.org/markup-compatibility/2006"),
    ("o", "urn:schemas-microsoft-com:office:office"),
    ("r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
    ("m", "http://schemas.openxmlformats.org/officeDocument/2006/math"),
    ("v", "urn:schemas-microsoft-com:vml"),
    ("wp14", "http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing"),
    ("wp", "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"),
    ("w10", "urn:schemas-microsoft-com:office:word"),
    ("w14", "http://schemas.microsoft.com/office/word/2010/wordml"),
    ("w15", "http://schemas.microsoft.com/office/word/2012/wordml"),
    ("wpg", "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"),
    ("wpi", "http://schemas.microsoft.com/office/word/2010/wordprocessingInk"),
    ("wne", "http://schemas.microsoft.com/office/word/2006/wordml"),
    ("wps", "http://schemas.microsoft.com/office/word/2010/wordprocessingShape"),
]:
    ET.register_namespace(_pfx, _uri)


# Matches in-text IEEE bracket citations like [1], [2, 3], [4]-[6], [1, 4–6], avoiding words/decimals
BRACKET_CITATION_RE = re.compile(
    r"(\[\d+(?:\s*(?:,|–|-)\s*\d+)*\](?:\s*(?:–|-)\s*\[\d+\])?)"
)


def expand_citation_numbers(token: str, max_ref: int = 500) -> list[int]:
    """Parse '[1]', '[2, 3]', '[1]–[3]', or '[2–5]' into ordered unique citation numbers."""
    # Handle [1]–[3] or [1]-[3]
    ext = re.match(r"^\[(\d+)\]\s*(?:–|-)\s*\[(\d+)\]$", token.strip())
    if ext:
        a, b = int(ext.group(1)), int(ext.group(2))
        if 1 <= a <= b <= max_ref and (b - a) <= 50:
            return list(range(a, b + 1))

    inner = token.strip()
    if inner.startswith("[") and inner.endswith("]"):
        inner = inner[1:-1]

    nums: list[int] = []
    for part in inner.split(","):
        part = part.strip()
        if not part:
            continue
        rng = re.match(r"^(\d+)\s*(?:–|-)\s*(\d+)$", part)
        if rng:
            a, b = int(rng.group(1)), int(rng.group(2))
            if 1 <= a <= b <= max_ref and (b - a) <= 50:
                for n in range(a, b + 1):
                    if n not in nums:
                        nums.append(n)
        elif part.isdigit():
            n = int(part)
            if 1 <= n <= max_ref and n not in nums:
                nums.append(n)
    return nums


def make_word_source_tag(csl: dict[str, Any], num: int) -> str:
    """Build deterministic Word `b:Source` tag (e.g. `Kumb22_1`, `Pats25_2`)."""
    dp = (csl.get("issued") or {}).get("date-parts") or []
    year = str(dp[0][0]) if dp and dp[0] else ""
    authors = csl.get("author") or []
    first_fam = ""
    if authors:
        first_fam = authors[0].get("family") or authors[0].get("literal") or ""
    prefix = re.sub(r"[^A-Za-z0-9]", "", first_fam)[:4] or "Ref"
    return f"{prefix}{year[-2:]}_{num}"


_STOP_WORDS_4 = {
    "with",
    "from",
    "that",
    "this",
    "into",
    "over",
    "upon",
    "than",
    "then",
    "also",
    "were",
    "have",
    "been",
    "their",
    "which",
    "where",
    "when",
    "using",
    "based",
}


def _significant_title_words(title: str) -> list[str]:
    """Extract ordered unique significant words (>= 4 ASCII letters) from a metadata title."""
    raw_words = list(dict.fromkeys(re.findall(r"[a-zA-Z]{4,}", (title or "").lower())))
    sig_words = [w for w in raw_words if w not in _STOP_WORDS_4]
    if len(sig_words) < 2 and raw_words:
        return raw_words
    return sig_words


def _extract_metadata_titles_for_audit(
    zotero_cites: list[str],
    mendeley_cites: list[str],
    word_builtin_cites: list[str],
    custom_item1_bytes: bytes,
    max_ref: int,
) -> dict[int, str]:
    """Extract reference number -> expected title map from CSL_CITATION fields or customXml/item1.xml."""
    meta_titles: dict[int, str] = {}

    if zotero_cites or mendeley_cites:
        for instr in zotero_cites + mendeley_cites:
            brace = instr.find("{")
            if brace < 0:
                continue
            try:
                payload = json.loads(instr[brace:])
            except Exception:
                continue
            c_items = payload.get("citationItems") or []
            disp = (
                (payload.get("properties") or {}).get("plainCitation")
                or (payload.get("mendeley") or {}).get("plainTextFormattedCitation")
                or ""
            )
            disp_nums = expand_citation_numbers(str(disp), max_ref=max_ref) if disp else []
            for idx_ci, ci in enumerate(c_items):
                if not isinstance(ci, dict):
                    continue
                num_n: int | None = None
                if len(disp_nums) == len(c_items):
                    num_n = disp_nums[idx_ci]
                else:
                    ci_id = ci.get("id")
                    if isinstance(ci_id, int) and not isinstance(ci_id, bool):
                        num_n = ci_id
                    elif isinstance(ci_id, str):
                        m_id = re.search(r"(\d+)$", ci_id)
                        if m_id:
                            num_n = int(m_id.group(1))
                item_data = ci.get("itemData") if isinstance(ci.get("itemData"), dict) else {}
                title_txt = str(item_data.get("title") or "").strip()
                if num_n and title_txt and num_n not in meta_titles:
                    meta_titles[num_n] = title_txt
        return meta_titles

    if custom_item1_bytes:
        try:
            b_root = ET.fromstring(custom_item1_bytes)
        except Exception:
            b_root = None
        if b_root is not None:
            sources = [el for el in b_root.iter() if el.tag in (f"{{{B_NS}}}Source", "Source")]
            for idx_src, src_el in enumerate(sources, 1):
                tag_txt = ""
                title_txt = ""
                for child in src_el:
                    if child.tag in (f"{{{B_NS}}}Tag", "Tag") and child.text:
                        tag_txt = child.text.strip()
                    elif child.tag in (f"{{{B_NS}}}Title", "Title") and child.text:
                        title_txt = child.text.strip()
                m_suf = re.search(r"_(\d+)$", tag_txt)
                if not word_builtin_cites and not m_suf:
                    continue
                num_n = int(m_suf.group(1)) if m_suf else idx_src
                if title_txt and num_n not in meta_titles:
                    meta_titles[num_n] = title_txt

    return meta_titles


def audit_docx_citations(docx_path: str | Path) -> dict[str, Any]:
    """Inspect a .docx file's internal XML for static vs live Zotero/Mendeley/Word citation fields."""
    p = Path(docx_path).expanduser().resolve()
    if not p.is_file():
        raise FileNotFoundError(f"DOCX file not found: {p}")

    with zipfile.ZipFile(p, "r") as z:
        names = set(z.namelist())
        xml_bytes = z.read("word/document.xml")
        custom_props_raw = (
            z.read("docProps/custom.xml").decode("utf-8", "ignore")
            if "docProps/custom.xml" in names
            else ""
        )
        custom_item1_bytes = (
            z.read("customXml/item1.xml")
            if "customXml/item1.xml" in names
            else b""
        )

    root = ET.fromstring(xml_bytes)

    # Reconstruct full instruction strings across split <w:instrText> runs
    field_instructions: list[str] = []
    cur_chunks: list[str] = []
    in_field = False
    for el in root.iter():
        if el.tag == f"{{{W_NS}}}fldChar":
            ftype = el.attrib.get(f"{{{W_NS}}}fldCharType")
            if ftype == "begin":
                in_field = True
                cur_chunks = []
            elif ftype in ("separate", "end") and in_field:
                if cur_chunks:
                    field_instructions.append("".join(cur_chunks).strip())
                    cur_chunks = []
                if ftype == "end":
                    in_field = False
        elif el.tag == f"{{{W_NS}}}instrText" and el.text:
            if in_field:
                cur_chunks.append(el.text)
            else:
                field_instructions.append(el.text.strip())

    zotero_cites = [s for s in field_instructions if "ZOTERO_ITEM" in s and "CSL_CITATION" in s]
    mendeley_cites = [
        s for s in field_instructions
        if "CSL_CITATION" in s and "ZOTERO_ITEM" not in s
    ]
    word_builtin_cites = [s for s in field_instructions if s.startswith("CITATION ")]
    zotero_bibs = [s for s in field_instructions if "ZOTERO_BIBL" in s]
    mendeley_bibs = [
        s for s in field_instructions
        if "CSL_BIBLIOGRAPHY" in s and "ZOTERO_BIBL" not in s
    ]
    word_bibs = [s for s in field_instructions if s.startswith("BIBLIOGRAPHY")]

    # Paragraph text analysis for IEEE numbering & References section
    paras: list[str] = []
    for para in root.findall(".//w:p", NS):
        txt = "".join(t.text for t in para.findall(".//w:t", NS) if t.text).strip()
        if txt:
            paras.append(txt)

    ref_idx: int | None = None
    for idx, txt in enumerate(paras):
        low = txt.lower().strip()
        if low in ("references", "daftar pustaka", "bibliography") or re.match(r"^(?:\d+\.?\s+)?references$", low):
            ref_idx = idx

    body_paras = paras[:ref_idx] if ref_idx is not None else paras
    tail_paras = paras[ref_idx + 1 :] if ref_idx is not None else []

    ref_entries: list[int] = []
    ref_para_map: dict[int, str] = {}
    for txt in tail_paras:
        m = re.match(r"^\[(\d+)\]", txt)
        if m:
            num_val = int(m.group(1))
            ref_entries.append(num_val)
            ref_para_map[num_val] = txt
        elif ref_entries:
            # Stop once post-bibliography sections (e.g. Author Biographies) begin
            break

    max_ref = max(ref_entries) if ref_entries else 200
    first_appearance: list[int] = []
    bracket_occurrences = 0
    for txt in body_paras:
        for tok in BRACKET_CITATION_RE.findall(txt):
            nums = expand_citation_numbers(tok, max_ref=max_ref)
            if nums:
                bracket_occurrences += 1
                for n in nums:
                    if n not in first_appearance:
                        first_appearance.append(n)

    ref_set = set(ref_entries)
    cited_set = set(first_appearance)
    uncited_refs = sorted(ref_set - cited_set)
    missing_in_refs = sorted(cited_set - ref_set) if ref_set else []
    is_sequential = first_appearance == sorted(first_appearance)

    if zotero_cites:
        mode = "zotero_live_csl"
    elif mendeley_cites:
        mode = "mendeley_live_csl"
    elif word_builtin_cites:
        mode = "word_builtin_citation"
    else:
        mode = "static_plain_text"

    meta_titles = _extract_metadata_titles_for_audit(
        zotero_cites=zotero_cites,
        mendeley_cites=mendeley_cites,
        word_builtin_cites=word_builtin_cites,
        custom_item1_bytes=custom_item1_bytes,
        max_ref=max_ref,
    )

    if mode == "static_plain_text" and not meta_titles:
        ref_alignment: dict[str, Any] = {
            "checkedCount": 0,
            "matchedCount": 0,
            "isAligned": True,
            "mismatches": [],
        }
    else:
        checked_count = len(ref_para_map)
        matched_count = 0
        mismatches: list[dict[str, Any]] = []
        for num_n in sorted(ref_para_map):
            para_txt = ref_para_map[num_n]
            para_low = para_txt.lower()
            para_words = set(re.findall(r"[a-zA-Z]{4,}", para_low))
            exp_title = meta_titles.get(num_n, "")
            sig_words = _significant_title_words(exp_title)
            matched_words = [
                w for w in sig_words
                if w in para_words or (len(w) >= 6 and w in para_low)
            ]
            req = min(2, len(sig_words)) if sig_words else 2
            if sig_words and len(matched_words) >= req:
                matched_count += 1
            else:
                mismatches.append(
                    {
                        "number": num_n,
                        "expectedTitle": exp_title,
                        "referenceText": para_txt,
                        "matchedWords": matched_words,
                    }
                )
        ref_alignment = {
            "checkedCount": checked_count,
            "matchedCount": matched_count,
            "isAligned": checked_count > 0 and matched_count == checked_count and len(mismatches) == 0,
            "mismatches": mismatches,
        }

    return {
        "file": str(p),
        "citationMode": mode,
        "counts": {
            "totalFieldInstructions": len(field_instructions),
            "zoteroCslCitations": len(zotero_cites),
            "mendeleyCslCitations": len(mendeley_cites),
            "wordBuiltinCitations": len(word_builtin_cites),
            "zoteroBibliographyFields": len(zotero_bibs),
            "mendeleyBibliographyFields": len(mendeley_bibs),
            "wordBibliographyFields": len(word_bibs),
            "inTextBracketOccurrences": bracket_occurrences,
            "uniqueCitedNumbers": len(first_appearance),
            "referencesSectionEntries": len(ref_entries),
        },
        "integrity": {
            "orderOfFirstAppearance": first_appearance,
            "isSequentialIeeeOrder": is_sequential,
            "uncitedReferences": uncited_refs,
            "citedButMissingInReferences": missing_in_refs,
            "hasZoteroDocProps": "ZOTERO_PREF" in custom_props_raw,
            "hasMendeleyDocProps": "Mendeley" in custom_props_raw,
            "referenceTextAlignment": ref_alignment,
        },
    }


def _build_word_citation_instruction(
    numbers: list[int],
    ref_map: dict[int, dict[str, Any]],
    lcid: str = "1033",
) -> str:
    """Build native Word CITATION field instruction (` CITATION <Tag1> \\l 1033 [\\m <Tag2> ...] `)."""
    tags = [make_word_source_tag(ref_map[n], n) for n in numbers]
    extra = "".join(f" \\m {t}" for t in tags[1:])
    return f" CITATION {tags[0]} \\l {lcid}{extra} "


def _build_csl_citation_instruction(
    numbers: list[int],
    display_text: str,
    ref_map: dict[int, dict[str, Any]],
    dialect: str,
    occurrence_idx: int,
    user_id: str = "0",
) -> str:
    """Build exact Zotero or Mendeley ADDIN CSL_CITATION JSON instruction payload."""
    cit_hash = hashlib.sha1(f"{dialect}:{occurrence_idx}:{display_text}".encode("utf-8")).hexdigest()[:8]

    if dialect == "mendeley":
        c_items = []
        for n in numbers:
            csl = copy.deepcopy(ref_map[n])
            csl_clean = {k: v for k, v in csl.items() if not k.startswith("_")}
            csl_clean["id"] = f"ITEM-{n}"
            # Expand author fields to Mendeley's exact CSL schema
            if "author" in csl_clean:
                m_authors = []
                for a in csl_clean["author"]:
                    if "literal" in a:
                        m_authors.append({"literal": a["literal"]})
                    else:
                        m_authors.append(
                            {
                                "dropping-particle": "",
                                "family": a.get("family", ""),
                                "given": a.get("given", ""),
                                "non-dropping-particle": "",
                                "parse-names": False,
                                "suffix": "",
                            }
                        )
                csl_clean["author"] = m_authors
            seed = csl_clean.get("DOI") or csl_clean.get("title") or f"ref-{n}"
            uuid_str = deterministic_uuid(f"mendeley:{seed}")
            c_items.append(
                {
                    "id": f"ITEM-{n}",
                    "itemData": csl_clean,
                    "uris": [f"http://www.mendeley.com/documents/?uuid={uuid_str}"],
                }
            )
        payload = {
            "citationItems": c_items,
            "mendeley": {
                "formattedCitation": display_text,
                "plainTextFormattedCitation": display_text,
                "previouslyFormattedCitation": display_text,
            },
            "properties": {"noteIndex": 0},
            "schema": "https://github.com/citation-style-language/schema/raw/master/csl-citation.json",
        }
        return " ADDIN CSL_CITATION " + json.dumps(payload, ensure_ascii=False, separators=(",", ":")) + " "

    # Default: Zotero dialect (`ADDIN ZOTERO_ITEM CSL_CITATION {...}`)
    c_items = []
    for n in numbers:
        csl = copy.deepcopy(ref_map[n])
        csl_clean = {k: v for k, v in csl.items() if not k.startswith("_")}
        csl_clean["id"] = n
        seed = csl_clean.get("DOI") or csl_clean.get("title") or f"ref-{n}"
        zkey = str(csl.get("id")) if re.match(r"^[A-Z0-9]{8}$", str(csl.get("id", ""))) else deterministic_zotero_key(f"zotero:{seed}")
        c_items.append(
            {
                "id": n,
                "uris": [f"http://zotero.org/users/{user_id}/items/{zkey}"],
                "itemData": csl_clean,
            }
        )
    payload = {
        "citationID": cit_hash,
        "properties": {
            "unsorted": False,
            "formattedCitation": display_text,
            "plainCitation": display_text,
            "noteIndex": 0,
        },
        "citationItems": c_items,
        "schema": "https://github.com/citation-style-language/schema/raw/master/csl-citation.json",
    }
    return " ADDIN ZOTERO_ITEM CSL_CITATION " + json.dumps(payload, ensure_ascii=False, separators=(",", ":")) + " "


def _make_text_run(text: str, rpr: ET.Element | None) -> ET.Element:
    r = ET.Element(f"{{{W_NS}}}r")
    if rpr is not None:
        r.append(copy.deepcopy(rpr))
    t = ET.SubElement(r, f"{{{W_NS}}}t")
    if text.startswith(" ") or text.endswith(" ") or "  " in text:
        t.set(f"{{{XML_NS}}}space", "preserve")
    t.text = text
    return r


def _make_field_runs(instr_text: str, display_text: str | None, rpr: ET.Element | None, lock: bool = False) -> list[ET.Element]:
    """Create OOXML runs for a complex field (`begin` -> `instrText` -> `separate` -> [display] -> `end`)."""
    runs: list[ET.Element] = []

    r_begin = ET.Element(f"{{{W_NS}}}r")
    if rpr is not None:
        r_begin.append(copy.deepcopy(rpr))
    fc_begin = ET.SubElement(r_begin, f"{{{W_NS}}}fldChar")
    fc_begin.set(f"{{{W_NS}}}fldCharType", "begin")
    if lock:
        fc_begin.set(f"{{{W_NS}}}fldLock", "1")
    runs.append(r_begin)

    # Keep instrText in a single run cleanly (chunk only if > 32000 chars) so naive field parsers see valid JSON in one run
    chunk_size = 32000
    for i in range(0, len(instr_text), chunk_size):
        chunk = instr_text[i : i + chunk_size]
        r_instr = ET.Element(f"{{{W_NS}}}r")
        if rpr is not None:
            r_instr.append(copy.deepcopy(rpr))
        it = ET.SubElement(r_instr, f"{{{W_NS}}}instrText")
        it.set(f"{{{XML_NS}}}space", "preserve")
        it.text = chunk
        runs.append(r_instr)

    r_sep = ET.Element(f"{{{W_NS}}}r")
    if rpr is not None:
        r_sep.append(copy.deepcopy(rpr))
    fc_sep = ET.SubElement(r_sep, f"{{{W_NS}}}fldChar")
    fc_sep.set(f"{{{W_NS}}}fldCharType", "separate")
    runs.append(r_sep)

    if display_text is not None:
        runs.append(_make_text_run(display_text, rpr))
        r_end = ET.Element(f"{{{W_NS}}}r")
        if rpr is not None:
            r_end.append(copy.deepcopy(rpr))
        fc_end = ET.SubElement(r_end, f"{{{W_NS}}}fldChar")
        fc_end.set(f"{{{W_NS}}}fldCharType", "end")
        runs.append(r_end)

    return runs


def _build_custom_xml_props(dialect: str, style_uri: str = "http://www.zotero.org/styles/ieee") -> bytes:
    """Create `docProps/custom.xml` declaring Zotero or Mendeley document preferences."""
    ET.register_namespace("", CP_NS)
    ET.register_namespace("vt", VT_NS)
    root = ET.Element(f"{{{CP_NS}}}Properties")
    fmtid = "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}"

    def add_prop(pid: int, name: str, val: str) -> None:
        prop = ET.SubElement(root, f"{{{CP_NS}}}property", {"fmtid": fmtid, "pid": str(pid), "name": name})
        lp = ET.SubElement(prop, f"{{{VT_NS}}}lpwstr")
        lp.text = val

    if dialect == "mendeley":
        add_prop(2, "Mendeley Document_1", "True")
        add_prop(3, "Mendeley Unique User Id_1", deterministic_uuid("mendeley-user-antigravity"))
        add_prop(4, "Mendeley Citation Style_1", style_uri)
        add_prop(5, "Mendeley Recent Style Id 0_1", "http://www.zotero.org/styles/ieee")
        add_prop(6, "Mendeley Recent Style Name 0_1", "IEEE")
        add_prop(7, "Mendeley Recent Style Id 1_1", "http://www.zotero.org/styles/apa")
        add_prop(8, "Mendeley Recent Style Name 1_1", "American Psychological Association 7th edition")
    else:
        z_xml = (
            f'<data data-version="3" zotero-version="7.0.11">'
            f'<session id="AGYZot01"/>'
            f'<style id="{style_uri}" locale="en-US" hasBibliography="1" bibliographyStyleHasBeenSet="1"/>'
            f'<prefs><pref name="fieldType" value="Field"/><pref name="automaticJournalAbbreviations" value="true"/></prefs>'
            f"</data>"
        )
        # Zotero splits preferences > 255 chars into ZOTERO_PREF_1, ZOTERO_PREF_2, ...
        chunks = [z_xml[i : i + 200] for i in range(0, len(z_xml), 200)]
        for idx, ch in enumerate(chunks, 1):
            add_prop(idx + 1, f"ZOTERO_PREF_{idx}", ch)

    xml_body = ET.tostring(root, encoding="utf-8", xml_declaration=True)
    return xml_body


def _build_word_bibliography_sources_xml(ref_map: dict[int, dict[str, Any]]) -> bytes:
    """Build clean Word `b:Sources` XML (`customXml/item1.xml`) matching our curated references."""
    lines = [
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>',
        f'<b:Sources SelectedStyle="\\IEEE.XSL" StyleName="IEEE" xmlns:b="{B_NS}" xmlns="{B_NS}">',
    ]

    def esc(val: Any) -> str:
        s = "" if val is None else str(val)
        return (
            s.replace("&", "&amp;")
            .replace("<", "&lt;")
            .replace(">", "&gt;")
            .replace('"', "&quot;")
        )

    for num in sorted(ref_map):
        csl = ref_map[num]
        dp = (csl.get("issued") or {}).get("date-parts") or []
        year = str(dp[0][0]) if dp and dp[0] else ""
        authors = csl.get("author") or []
        tag = make_word_source_tag(csl, num)
        stype = "ConferenceProceedings" if csl.get("type") in ("paper-conference", "conferencePaper") else "JournalArticle"

        lines.append("<b:Source>")
        lines.append(f"<b:Tag>{esc(tag)}</b:Tag>")
        lines.append(f"<b:SourceType>{stype}</b:SourceType>")
        if authors:
            lines.append("<b:Author><b:Author><b:NameList>")
            for a in authors:
                lines.append("<b:Person>")
                if a.get("literal"):
                    lines.append(f"<b:Last>{esc(a['literal'])}</b:Last>")
                else:
                    lines.append(f"<b:Last>{esc(a.get('family', ''))}</b:Last>")
                    lines.append(f"<b:First>{esc(a.get('given', ''))}</b:First>")
                lines.append("</b:Person>")
            lines.append("</b:NameList></b:Author></b:Author>")
        lines.append(f"<b:Title>{esc(csl.get('title', ''))}</b:Title>")
        if year:
            lines.append(f"<b:Year>{esc(year)}</b:Year>")
        if csl.get("container-title"):
            if stype == "ConferenceProceedings":
                lines.append(f"<b:ConferenceName>{esc(csl['container-title'])}</b:ConferenceName>")
            lines.append(f"<b:JournalName>{esc(csl['container-title'])}</b:JournalName>")
        if csl.get("volume"):
            lines.append(f"<b:Volume>{esc(csl['volume'])}</b:Volume>")
        if csl.get("issue"):
            lines.append(f"<b:Issue>{esc(csl['issue'])}</b:Issue>")
        if csl.get("page"):
            lines.append(f"<b:Pages>{esc(csl['page'])}</b:Pages>")
        if csl.get("DOI"):
            lines.append(f"<b:DOI>{esc(csl['DOI'])}</b:DOI>")
        if csl.get("URL"):
            lines.append(f"<b:URL>{esc(csl['URL'])}</b:URL>")
        lines.append(f"<b:RefOrder>{num}</b:RefOrder>")
        lines.append("</b:Source>")
    lines.append("</b:Sources>")
    return "\n".join(lines).encode("utf-8")


def _ensure_word_bibliography_parts(work_dir: Path, ref_map: dict[int, dict[str, Any]]) -> None:
    """Ensure `customXml/item1.xml`, `itemProps1.xml`, `item1.xml.rels`, `word/_rels/document.xml.rels`, and `[Content_Types].xml` are present and valid."""
    custom_xml_dir = work_dir / "customXml"
    custom_rels_dir = custom_xml_dir / "_rels"
    custom_rels_dir.mkdir(parents=True, exist_ok=True)

    # 1. customXml/item1.xml
    (custom_xml_dir / "item1.xml").write_bytes(_build_word_bibliography_sources_xml(ref_map))

    # 2. customXml/itemProps1.xml
    item_props_path = custom_xml_dir / "itemProps1.xml"
    if not item_props_path.is_file():
        item_props_xml = (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
            f'<ds:datastoreItem ds:itemID="{{3315B9A8-2323-4554-B8B2-1234567890AB}}" xmlns:ds="{DS_NS}">'
            f'<ds:schemaRefs><ds:schemaRef ds:uri="{B_NS}"/></ds:schemaRefs>'
            "</ds:datastoreItem>"
        )
        item_props_path.write_bytes(item_props_xml.encode("utf-8"))

    # 3. customXml/_rels/item1.xml.rels
    item_rels_path = custom_rels_dir / "item1.xml.rels"
    props_rel_type = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps"
    if item_rels_path.is_file():
        ET.register_namespace("", REL_NS)
        ir_root = ET.fromstring(item_rels_path.read_bytes())
        has_props_rel = any(
            el.attrib.get("Type") == props_rel_type
            for el in ir_root.findall(f"{{{REL_NS}}}Relationship")
        )
        if not has_props_rel:
            existing_ids = {el.attrib.get("Id", "") for el in ir_root.findall(f"{{{REL_NS}}}Relationship")}
            n = 1
            while f"rId{n}" in existing_ids:
                n += 1
            ET.SubElement(
                ir_root,
                f"{{{REL_NS}}}Relationship",
                {"Id": f"rId{n}", "Type": props_rel_type, "Target": "itemProps1.xml"},
            )
            item_rels_path.write_bytes(ET.tostring(ir_root, encoding="utf-8", xml_declaration=True))
    else:
        item_rels_xml = (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
            f'<Relationships xmlns="{REL_NS}">'
            f'<Relationship Id="rId1" Type="{props_rel_type}" Target="itemProps1.xml"/>'
            "</Relationships>"
        )
        item_rels_path.write_bytes(item_rels_xml.encode("utf-8"))

    # 4. word/_rels/document.xml.rels -> ../customXml/item1.xml
    word_rels_dir = work_dir / "word" / "_rels"
    word_rels_dir.mkdir(parents=True, exist_ok=True)
    doc_rels_path = word_rels_dir / "document.xml.rels"
    custom_xml_rel_type = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml"
    ET.register_namespace("", REL_NS)
    if doc_rels_path.is_file():
        dr_root = ET.fromstring(doc_rels_path.read_bytes())
    else:
        dr_root = ET.Element(f"{{{REL_NS}}}Relationships")

    has_item1_rel = any(
        el.attrib.get("Type") == custom_xml_rel_type
        and el.attrib.get("Target", "").replace("\\", "/").endswith("customXml/item1.xml")
        for el in dr_root.findall(f"{{{REL_NS}}}Relationship")
    )
    if not has_item1_rel or not doc_rels_path.is_file():
        if not has_item1_rel:
            existing_ids = {el.attrib.get("Id", "") for el in dr_root.findall(f"{{{REL_NS}}}Relationship")}
            n = 1
            while f"rId{n}" in existing_ids:
                n += 1
            ET.SubElement(
                dr_root,
                f"{{{REL_NS}}}Relationship",
                {"Id": f"rId{n}", "Type": custom_xml_rel_type, "Target": "../customXml/item1.xml"},
            )
        doc_rels_path.write_bytes(ET.tostring(dr_root, encoding="utf-8", xml_declaration=True))

    # 5. [Content_Types].xml -> /customXml/item1.xml (application/xml) & /customXml/itemProps1.xml
    ct_path = work_dir / "[Content_Types].xml"
    if ct_path.is_file():
        ET.register_namespace("", CT_NS)
        ct_root = ET.fromstring(ct_path.read_bytes())
        defaults = {el.attrib.get("Extension", "").lower() for el in ct_root.findall(f"{{{CT_NS}}}Default")}
        if "rels" not in defaults:
            ET.SubElement(
                ct_root,
                f"{{{CT_NS}}}Default",
                {"Extension": "rels", "ContentType": "application/vnd.openxmlformats-package.relationships+xml"},
            )
        if "xml" not in defaults:
            ET.SubElement(
                ct_root,
                f"{{{CT_NS}}}Default",
                {"Extension": "xml", "ContentType": "application/xml"},
            )

        has_item1_ct = False
        has_props_ct = False
        for el in ct_root.findall(f"{{{CT_NS}}}Override"):
            pn = el.attrib.get("PartName")
            if pn == "/customXml/item1.xml":
                has_item1_ct = True
                el.set("ContentType", "application/xml")
            elif pn == "/customXml/itemProps1.xml":
                has_props_ct = True
                el.set("ContentType", "application/vnd.openxmlformats-officedocument.customXmlProperties+xml")

        if not has_item1_ct:
            ET.SubElement(
                ct_root,
                f"{{{CT_NS}}}Override",
                {"PartName": "/customXml/item1.xml", "ContentType": "application/xml"},
            )
        if not has_props_ct:
            ET.SubElement(
                ct_root,
                f"{{{CT_NS}}}Override",
                {
                    "PartName": "/customXml/itemProps1.xml",
                    "ContentType": "application/vnd.openxmlformats-officedocument.customXmlProperties+xml",
                },
            )
        ct_path.write_bytes(ET.tostring(ct_root, encoding="utf-8", xml_declaration=True))


def _ensure_custom_props_registered(work_dir: Path) -> None:
    """Ensure `[Content_Types].xml` and `_rels/.rels` reference `docProps/custom.xml`, and fix customXml CT."""
    ct_path = work_dir / "[Content_Types].xml"
    if ct_path.is_file():
        ET.register_namespace("", CT_NS)
        ct_root = ET.fromstring(ct_path.read_bytes())
        has_override = False
        for el in ct_root.findall(f"{{{CT_NS}}}Override"):
            pn = el.attrib.get("PartName")
            if pn == "/docProps/custom.xml":
                has_override = True
            elif pn == "/customXml/item1.xml" and el.attrib.get("ContentType") == "application/vnd.openxmlformats-officedocument.customXml+xml":
                # Fix template CT-MISMATCH error (OOXML requires application/xml for customXml item)
                el.set("ContentType", "application/xml")
        if not has_override:
            ET.SubElement(
                ct_root,
                f"{{{CT_NS}}}Override",
                {
                    "PartName": "/docProps/custom.xml",
                    "ContentType": "application/vnd.openxmlformats-officedocument.custom-properties+xml",
                },
            )
        ct_path.write_bytes(ET.tostring(ct_root, encoding="utf-8", xml_declaration=True))

    rels_path = work_dir / "_rels" / ".rels"
    if rels_path.is_file():
        ET.register_namespace("", REL_NS)
        r_root = ET.fromstring(rels_path.read_bytes())
        target_type = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties"
        has_rel = any(
            el.attrib.get("Type") == target_type
            for el in r_root.findall(f"{{{REL_NS}}}Relationship")
        )
        if not has_rel:
            existing_ids = {el.attrib.get("Id", "") for el in r_root.findall(f"{{{REL_NS}}}Relationship")}
            n = 1
            while f"rId{n}" in existing_ids:
                n += 1
            ET.SubElement(
                r_root,
                f"{{{REL_NS}}}Relationship",
                {
                    "Id": f"rId{n}",
                    "Type": target_type,
                    "Target": "docProps/custom.xml",
                },
            )
            rels_path.write_bytes(ET.tostring(r_root, encoding="utf-8", xml_declaration=True))


def _parse_fallback_ieee_ref(raw_text: str, num: int) -> dict[str, Any]:
    """Fallback parser if a reference number in the DOCX isn't supplied in metadata JSON."""
    body = re.sub(r"^\[\d+\]\s*", "", raw_text).strip()
    doi_m = re.search(r"doi:\s*(10\.\d{4,9}/[^\s]+?)\.?\s*$", body, flags=re.IGNORECASE)
    doi = doi_m.group(1).rstrip(".") if doi_m else ""
    title_m = re.search(r'["“](.+?)[,"”]', body)
    title = title_m.group(1).rstrip(",") if title_m else body[:120]
    year_m = re.findall(r"\b(19\d{2}|20\d{2})\b", body)
    year = int(year_m[-1]) if year_m else 2025
    authors_str = body.split('"')[0].split("“")[0].strip().rstrip(",")
    authors = [
        a.strip()
        for a in re.split(r",\s*(?:and\s+)?|\s+and\s+", authors_str)
        if a.strip() and a.strip().lower() != "et al."
    ]
    return normalize_to_csl_item(
        {
            "id": f"ITEM-{num}",
            "number": num,
            "title": title,
            "authors": authors or ["Unknown"],
            "year": year,
            "doi": doi,
        },
        index=num,
    )


def inject_docx_csl_fields(
    input_docx: str | Path,
    output_docx: str | Path,
    references: list[dict[str, Any]] | None = None,
    dialect: str = "zotero",
    style_uri: str = "http://www.zotero.org/styles/ieee",
    user_id: str = "0",
) -> dict[str, Any]:
    """Inject live Zotero, Mendeley, or native Word dynamic citation fields into a .docx manuscript.

    Args:
        input_docx: Source .docx file containing IEEE bracket citations ([1], [2, 3], etc.).
        output_docx: New target .docx path on a filesystem that supports hard links.
        references: List of reference metadata dicts (1-indexed order or with `number` field).
                    Any missing reference numbers are gracefully parsed from the References text.
        dialect: `"zotero"` (`ADDIN ZOTERO_ITEM CSL_CITATION` + `ZOTERO_BIBL`),
                 `"mendeley"` (`ADDIN CSL_CITATION` + `Mendeley Bibliography CSL_BIBLIOGRAPHY`), or
                 `"word"` (native Word `CITATION <Tag> \\l 1033` + `BIBLIOGRAPHY \\l 1033` + `customXml/item1.xml`).
        style_uri: CSL style URI stored in custom document properties (for Zotero/Mendeley).
        user_id: Zotero numeric userID (or `"0"` for local user).
    """
    dialect = dialect.lower().strip()
    if dialect not in ("zotero", "mendeley", "word"):
        raise ValueError("dialect must be 'zotero', 'mendeley', or 'word'")

    src = Path(input_docx).expanduser().resolve()
    output = Path(output_docx).expanduser()
    # Resolve the parent without following a symlink at the output filename.
    dst = output.parent.resolve() / output.name
    if not src.is_file():
        raise FileNotFoundError(f"Source DOCX not found: {src}")
    if dst.exists() or dst.is_symlink():
        try:
            same_file = dst.samefile(src)
        except OSError as exc:
            if exc.errno not in (errno.ENOENT, errno.ELOOP):
                raise
            same_file = False
        if same_file:
            raise ValueError("Output DOCX must differ from the source document")
        raise FileExistsError(f"Output DOCX path already exists: {dst}")
    dst.parent.mkdir(parents=True, exist_ok=True)

    # Build 1-based reference lookup map
    ref_map: dict[int, dict[str, Any]] = {}
    if references:
        for idx, item in enumerate(references, 1):
            raw_num = (
                item.get("number")
                if (isinstance(item.get("number"), int) and not isinstance(item.get("number"), bool))
                else item.get("_number")
            )
            num = int(raw_num) if (isinstance(raw_num, int) and not isinstance(raw_num, bool)) else idx
            ref_map[num] = normalize_to_csl_item(item, index=num)

    with tempfile.TemporaryDirectory(prefix="zotero_cite_docx_") as tmpdir:
        work = Path(tmpdir)
        with zipfile.ZipFile(src, "r") as zin:
            zin.extractall(work)

        doc_xml_path = work / "word" / "document.xml"
        orig_doc_xml_text = doc_xml_path.read_text(encoding="utf-8")
        orig_open_tag_m = re.search(r"<w:document\b[^>]*>", orig_doc_xml_text)
        orig_xmlns_pairs = (
            re.findall(r'xmlns:([A-Za-z0-9_.-]+)="([^"]+)"', orig_open_tag_m.group(0))
            if orig_open_tag_m
            else []
        )
        root = ET.fromstring(orig_doc_xml_text.encode("utf-8"))
        body = root.find("./w:body", NS)
        if body is None:
            raise RuntimeError("Malformed DOCX: missing <w:body>")

        # Locate References heading and bibliography paragraphs among direct body children & tables
        all_paras = root.findall(".//w:p", NS)
        ref_heading_para: ET.Element | None = None
        for p in all_paras:
            txt = "".join(t.text for t in p.findall(".//w:t", NS) if t.text).strip()
            low = txt.lower()
            if low in ("references", "daftar pustaka", "bibliography") or re.match(r"^(?:\d+\.?\s+)?references$", low):
                ref_heading_para = p

        # Collect bibliography paragraphs following ref_heading_para in body
        body_children = list(body)
        ref_heading_body_idx: int | None = None
        if ref_heading_para is not None:
            for idx, child in enumerate(body_children):
                if child is ref_heading_para:
                    ref_heading_body_idx = idx
                    break

        bib_paras: list[ET.Element] = []
        if ref_heading_body_idx is not None:
            for child in body_children[ref_heading_body_idx + 1 :]:
                if child.tag != f"{{{W_NS}}}p":
                    if bib_paras:
                        break
                    continue
                txt = "".join(t.text for t in child.findall(".//w:t", NS) if t.text).strip()
                if not txt:
                    continue
                m = re.match(r"^\[(\d+)\]", txt)
                if m:
                    num = int(m.group(1))
                    bib_paras.append(child)
                    if num not in ref_map:
                        ref_map[num] = _parse_fallback_ieee_ref(txt, num)
                elif bib_paras:
                    break

        max_ref = max(ref_map.keys()) if ref_map else 200
        bib_para_ids = {id(p) for p in bib_paras}
        after_refs_ids: set[int] = set()
        if ref_heading_body_idx is not None:
            for child in body_children[ref_heading_body_idx:]:
                for p in ([child] if child.tag == f"{{{W_NS}}}p" else child.findall(".//w:p", NS)):
                    after_refs_ids.add(id(p))

        # Transform in-text citations across all paragraphs BEFORE the References heading
        injected_citations = 0
        lock_fields = False

        for p in all_paras:
            if id(p) in after_refs_ids or id(p) in bib_para_ids:
                continue
            # Skip paragraphs that already contain CSL_CITATION or native CITATION fields
            existing_instr = "".join(el.text or "" for el in p.findall(".//w:instrText", NS))
            if "CSL_CITATION" in existing_instr or "CITATION " in existing_instr:
                continue

            # Walk direct child runs <w:r> of paragraph `p`; coalesce adjacent plain-text runs with identical rPr
            children = list(p)
            # First quick check: does paragraph text have any bracket citation at all?
            p_text = "".join(t.text for t in p.findall(".//w:t", NS) if t.text)
            if not BRACKET_CITATION_RE.search(p_text):
                continue

            # Coalesce adjacent simple text runs (only optional w:rPr + one or more w:t) with identical rPr XML
            def _is_pure_text_run(el: ET.Element) -> bool:
                if el.tag != f"{{{W_NS}}}r":
                    return False
                allowed = {f"{{{W_NS}}}rPr", f"{{{W_NS}}}t"}
                return all(c.tag in allowed for c in el) and any(c.tag == f"{{{W_NS}}}t" for c in el)

            def _rpr_sig(el: ET.Element) -> bytes:
                rpr = el.find("./w:rPr", NS)
                return ET.tostring(rpr, encoding="utf-8") if rpr is not None else b""

            coalesced: list[ET.Element] = []
            for ch in children:
                if (
                    _is_pure_text_run(ch)
                    and coalesced
                    and _is_pure_text_run(coalesced[-1])
                    and _rpr_sig(ch) == _rpr_sig(coalesced[-1])
                ):
                    prev_text = "".join(t.text or "" for t in coalesced[-1].findall("./w:t", NS))
                    curr_text = "".join(t.text or "" for t in ch.findall("./w:t", NS))
                    rpr = coalesced[-1].find("./w:rPr", NS)
                    coalesced[-1] = _make_text_run(prev_text + curr_text, rpr)
                else:
                    coalesced.append(ch)

            new_children: list[ET.Element] = []
            modified = False
            for ch in coalesced:
                if not _is_pure_text_run(ch):
                    new_children.append(ch)
                    continue
                run_txt = "".join(t.text or "" for t in ch.findall("./w:t", NS))
                if not BRACKET_CITATION_RE.search(run_txt):
                    new_children.append(ch)
                    continue

                rpr = ch.find("./w:rPr", NS)
                parts = BRACKET_CITATION_RE.split(run_txt)
                for idx_part, part in enumerate(parts):
                    if not part:
                        continue
                    if idx_part % 2 == 1:
                        nums = expand_citation_numbers(part, max_ref=max_ref)
                        if nums and all(n in ref_map for n in nums):
                            injected_citations += 1
                            if dialect == "word":
                                instr = _build_word_citation_instruction(
                                    numbers=nums,
                                    ref_map=ref_map,
                                )
                            else:
                                instr = _build_csl_citation_instruction(
                                    numbers=nums,
                                    display_text=part,
                                    ref_map=ref_map,
                                    dialect=dialect,
                                    occurrence_idx=injected_citations,
                                    user_id=user_id,
                                )
                            new_children.extend(
                                _make_field_runs(instr, display_text=part, rpr=rpr, lock=lock_fields)
                            )
                            modified = True
                        else:
                            new_children.append(_make_text_run(part, rpr))
                    else:
                        new_children.append(_make_text_run(part, rpr))

            if modified:
                p[:] = new_children

        # Wrap Bibliography section (`bib_paras`) in a single multi-paragraph bibliography complex field
        bib_injected = False
        if bib_paras:
            first_bib = bib_paras[0]
            last_bib = bib_paras[-1]
            existing_bib_instr = "".join(el.text or "" for el in first_bib.findall(".//w:instrText", NS))
            if (
                "CSL_BIBLIOGRAPHY" not in existing_bib_instr
                and "ZOTERO_BIBL" not in existing_bib_instr
                and "BIBLIOGRAPHY" not in existing_bib_instr
            ):
                if dialect == "word":
                    bib_instr = " BIBLIOGRAPHY \\l 1033 "
                elif dialect == "mendeley":
                    bib_instr = " ADDIN Mendeley Bibliography CSL_BIBLIOGRAPHY "
                else:
                    bib_instr = ' ADDIN ZOTERO_BIBL {"uncited":[],"omitted":[],"custom":[]} CSL_BIBLIOGRAPHY '

                first_r = first_bib.find("./w:r", NS)
                first_rpr = first_r.find("./w:rPr", NS) if first_r is not None else None
                prefix_runs = _make_field_runs(bib_instr, display_text=None, rpr=first_rpr, lock=lock_fields)

                # Insert right after <w:pPr> if present, else at index 0
                insert_pos = 1 if (len(first_bib) > 0 and first_bib[0].tag == f"{{{W_NS}}}pPr") else 0
                for offset, prun in enumerate(prefix_runs):
                    first_bib.insert(insert_pos + offset, prun)

                last_r = last_bib.findall("./w:r", NS)
                last_rpr = last_r[-1].find("./w:rPr", NS) if last_r else None
                r_end = ET.Element(f"{{{W_NS}}}r")
                if last_rpr is not None:
                    r_end.append(copy.deepcopy(last_rpr))
                fc_end = ET.SubElement(r_end, f"{{{W_NS}}}fldChar")
                fc_end.set(f"{{{W_NS}}}fldCharType", "end")
                last_bib.append(r_end)
                bib_injected = True

        # Write updated word/document.xml while preserving every original xmlns declaration on <w:document>
        serialized = ET.tostring(root, encoding="utf-8", xml_declaration=True).decode("utf-8")
        if orig_xmlns_pairs:
            m_ser = re.search(r"<w:document\b([^>]*)>", serialized)
            if m_ser:
                tag_attrs = m_ser.group(1)
                missing_ns = "".join(
                    f' xmlns:{pfx}="{uri}"'
                    for pfx, uri in orig_xmlns_pairs
                    if f"xmlns:{pfx}=" not in tag_attrs
                )
                if missing_ns:
                    serialized = serialized[: m_ser.end(1)] + missing_ns + serialized[m_ser.end(1) :]
        doc_xml_path.write_bytes(serialized.encode("utf-8"))

        # Ensure customXml/item1.xml Word bibliography sources & OPC parts
        item1_path = work / "customXml" / "item1.xml"
        if dialect == "word":
            _ensure_word_bibliography_parts(work, ref_map)
        elif item1_path.is_file() and ref_map:
            existing_item1 = item1_path.read_text(encoding="utf-8", errors="ignore")
            if "Sources" in existing_item1 or "bibliography" in existing_item1:
                _ensure_word_bibliography_parts(work, ref_map)

        # Write docProps/custom.xml (for Zotero/Mendeley) and ensure OPC relationships
        if dialect in ("zotero", "mendeley"):
            custom_dir = work / "docProps"
            custom_dir.mkdir(parents=True, exist_ok=True)
            (custom_dir / "custom.xml").write_bytes(_build_custom_xml_props(dialect=dialect, style_uri=style_uri))
            _ensure_custom_props_registered(work)
        elif (work / "docProps" / "custom.xml").is_file():
            _ensure_custom_props_registered(work)

        with tempfile.TemporaryDirectory(prefix=".zotero-cite-", dir=dst.parent) as output_dir:
            tmp_out = Path(output_dir) / "out.docx"
            with zipfile.ZipFile(tmp_out, "w", compression=zipfile.ZIP_DEFLATED) as zout:
                for file_path in sorted(work.rglob("*")):
                    if file_path.is_file():
                        arcname = file_path.relative_to(work).as_posix()
                        zout.write(file_path, arcname)

            post_audit = audit_docx_citations(tmp_out)
            # Publish the audited file without replacing an output created concurrently.
            os.link(tmp_out, dst)

    post_audit["file"] = str(dst)
    return {
        "inputDocx": str(src),
        "outputDocx": str(dst),
        "dialect": dialect,
        "styleUri": style_uri,
        "injectedInTextFields": injected_citations,
        "injectedBibliographyField": bib_injected,
        "referencesLoaded": len(ref_map),
        "postAudit": post_audit,
    }
