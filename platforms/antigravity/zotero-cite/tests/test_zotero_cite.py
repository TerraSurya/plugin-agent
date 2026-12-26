#!/usr/bin/env python3
"""Automated test suite for zotero-cite MCP engine, CSL formatter, and DOCX CSL field injector."""

from __future__ import annotations

import json
import os
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path
from unittest.mock import patch

SERVER_DIR = Path(__file__).resolve().parent.parent / "server"
sys.path.insert(0, str(SERVER_DIR))

from backends import HybridZoteroBackend
from csl_formatter import export_to_bibtex, export_to_ris, format_apa7_entry, format_ieee_entry, normalize_to_csl_item
from docx_csl_injector import (
    W_NS,
    audit_docx_citations,
    expand_citation_numbers,
    inject_docx_csl_fields,
    make_word_source_tag,
)


def _build_minimal_docx(path: Path) -> None:
    """Build a valid minimal OOXML .docx with 2 IEEE citations ([1], [1, 2]) and a References section."""
    ct_xml = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"""
    rels_xml = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"""
    doc_xml = f"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="{W_NS}">
  <w:body>
    <w:p><w:r><w:t>Financial NLP improves sentiment extraction [1] and tabular baselines [1, 2].</w:t></w:r></w:p>
    <w:p><w:r><w:t>References</w:t></w:r></w:p>
    <w:p><w:r><w:t>[1] A. Huang, "FinBERT," Contemp. Account. Res., vol. 40, no. 2, pp. 806-841, 2023, doi: 10.1111/1911-3846.12832.</w:t></w:r></w:p>
    <w:p><w:r><w:t>[2] S. Kapoor and A. Narayanan, "Leakage and the reproducibility crisis," Patterns, vol. 4, no. 9, 2023, doi: 10.1016/j.patter.2023.100804.</w:t></w:r></w:p>
  </w:body>
</w:document>"""
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", ct_xml)
        z.writestr("_rels/.rels", rels_xml)
        z.writestr("word/document.xml", doc_xml)


class ZoteroCiteSuiteTests(unittest.TestCase):
    def test_desktop_reads_serialized_csl_and_preserves_zotero_key(self) -> None:
        book = {"id": "export-id", "type": "book", "title": "Synthetic Desktop Verification",
                "author": [{"family": "Example"}], "issued": {"date-parts": [[2020]]}}
        with tempfile.TemporaryDirectory() as directory:
            backend = HybridZoteroBackend(directory)
            for payload in (json.dumps([book]), json.dumps(book), [book], book):
                row = {"key": "DEMO1234", "csljson": payload, "data": {"title": "Fallback"}}
                with self.subTest(payload=payload), patch("backends._http_json", return_value=[row]):
                    results = backend.list_items(query="example")
                    self.assertEqual(len(results), 1)
                    self.assertEqual(results[0]["id"], "DEMO1234")
                    self.assertEqual(results[0]["title"], book["title"])
                    self.assertEqual(results[0]["issued"], book["issued"])
                    self.assertTrue(results[0]["citekey"])
            self.assertFalse(backend.vault_path.exists())

    def test_desktop_bad_items_do_not_hide_valid_neighbors(self) -> None:
        records = [
            None, {"key": "EMPTY", "csljson": "[]"},
            {"key": "FALLBACK", "csljson": "{", "data": {"title": "Fallback book"}},
            {"key": "AMBIGUOUS", "csljson": '[{"title":"First"},{"title":"Second"}]'},
            {"key": "VALID", "csljson": {"title": "Next book"}},
            {"key": "RAW", "title": "Direct record"},
        ]
        with tempfile.TemporaryDirectory() as directory, patch("backends._http_json", return_value=records):
            items = HybridZoteroBackend(directory).list_items()
            self.assertEqual([(item["id"], item["title"]) for item in items], [
                ("FALLBACK", "Fallback book"), ("VALID", "Next book"), ("RAW", "Direct record")
            ])

    def test_injection_rejects_source_aliases(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            src = Path(directory) / "source.docx"
            _build_minimal_docx(src)
            original = src.read_bytes()
            symlink = src.with_name("symlink.docx")
            symlink.symlink_to(src)
            hardlink = src.with_name("hardlink.docx")
            hardlink.hardlink_to(src)
            for dst in (src, symlink, hardlink):
                with self.subTest(dst=dst.name):
                    with self.assertRaises(ValueError):
                        inject_docx_csl_fields(src, dst)
            self.assertTrue(symlink.is_symlink())
            self.assertEqual(src.read_bytes(), original)

    def test_injection_rejects_occupied_output(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            src = Path(directory) / "source.docx"
            _build_minimal_docx(src)
            original = src.read_bytes()
            dst = src.with_name("existing.docx")
            dst.write_bytes(b"existing data")
            dangling = src.with_name("dangling.docx")
            missing = src.with_name("missing.docx")
            dangling.symlink_to(missing)
            loop = src.with_name("loop.docx")
            loop.symlink_to(loop.name)
            for output in (dst, dangling, loop):
                with self.subTest(output=output.name):
                    with self.assertRaises(FileExistsError):
                        inject_docx_csl_fields(src, output)
            self.assertEqual(dst.read_bytes(), b"existing data")
            self.assertTrue(dangling.is_symlink())
            self.assertTrue(loop.is_symlink())
            self.assertFalse(missing.exists())
            self.assertEqual(src.read_bytes(), original)

    def test_failed_audit_leaves_no_output_or_temporary_files(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            src = Path(directory) / "source.docx"
            _build_minimal_docx(src)
            original = src.read_bytes()
            dst = src.with_name("output.docx")
            with patch("docx_csl_injector.audit_docx_citations", side_effect=ValueError("audit failed")):
                with self.assertRaisesRegex(ValueError, "audit failed"):
                    inject_docx_csl_fields(src, dst)
            self.assertEqual(list(src.parent.iterdir()), [src])
            self.assertEqual(src.read_bytes(), original)

    def test_concurrent_output_creation_preserves_other_file(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            src = Path(directory) / "source.docx"
            _build_minimal_docx(src)
            original = src.read_bytes()
            dst = src.with_name("output.docx")
            link = os.link

            def create_competing_output(staged: Path, output: Path) -> None:
                output.write_bytes(b"concurrent data")
                link(staged, output)

            with patch("docx_csl_injector.os.link", side_effect=create_competing_output):
                with self.assertRaises(FileExistsError):
                    inject_docx_csl_fields(src, dst)
            self.assertEqual(set(src.parent.iterdir()), {src, dst})
            self.assertEqual(dst.read_bytes(), b"concurrent data")
            self.assertEqual(src.read_bytes(), original)

    def test_expand_citation_numbers(self) -> None:
        self.assertEqual(expand_citation_numbers("[1]"), [1])
        self.assertEqual(expand_citation_numbers("[2, 4, 6]"), [2, 4, 6])
        self.assertEqual(expand_citation_numbers("[3–6]"), [3, 4, 5, 6])
        self.assertEqual(expand_citation_numbers("[1]–[3]"), [1, 2, 3])

    def test_formatter_ris_bibtex_apa_ieee(self) -> None:
        sample = {
            "number": 1,
            "title": "FinBERT: A Large Language Model",
            "authors": ["A. Huang", "H. Wang"],
            "venue": "Contemporary Accounting Research",
            "year": 2023,
            "volume": "40",
            "issue": "2",
            "pages": "806-841",
            "doi": "10.1111/1911-3846.12832",
        }
        csl = normalize_to_csl_item(sample, 1)
        ris = export_to_ris([csl])
        bib = export_to_bibtex([csl])
        ieee = format_ieee_entry(csl, 1)
        in_txt, apa = format_apa7_entry(csl)

        self.assertIn("TY  - JOUR", ris)
        self.assertIn("DO  - 10.1111/1911-3846.12832", ris)
        self.assertIn("@article{huang2023finbert", bib)
        self.assertIn("[1]", ieee)
        self.assertEqual(in_txt, "(Huang & Wang, 2023)")
        self.assertIn("https://doi.org/10.1111/1911-3846.12832", apa)

    def test_vault_and_docx_injection_both_dialects(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tdir = Path(td)
            backend = HybridZoteroBackend(data_dir=tdir / "vault")
            refs = [
                {
                    "number": 1,
                    "title": "FinBERT",
                    "authors": ["A. Huang"],
                    "venue": "Contemporary Accounting Research",
                    "year": 2023,
                    "doi": "10.1111/1911-3846.12832",
                },
                {
                    "number": 2,
                    "title": "Leakage and the reproducibility crisis",
                    "authors": ["S. Kapoor", "A. Narayanan"],
                    "venue": "Patterns",
                    "year": 2023,
                    "doi": "10.1016/j.patter.2023.100804",
                },
            ]
            up = backend.upsert_items(refs, collection="UnitTest")
            self.assertEqual(up["added"], 2)

            src_docx = tdir / "plain.docx"
            _build_minimal_docx(src_docx)
            pre = audit_docx_citations(src_docx)
            self.assertEqual(pre["citationMode"], "static_plain_text")

            # 1. Zotero dialect
            zot_docx = tdir / "zotero_out.docx"
            res_z = inject_docx_csl_fields(src_docx, zot_docx, references=refs, dialect="zotero")
            self.assertEqual(res_z["injectedInTextFields"], 2)
            self.assertTrue(res_z["injectedBibliographyField"])
            self.assertEqual(res_z["postAudit"]["citationMode"], "zotero_live_csl")
            self.assertEqual(res_z["postAudit"]["file"], str(zot_docx.resolve()))
            self.assertEqual(res_z["postAudit"]["counts"]["zoteroCslCitations"], 2)
            self.assertEqual(res_z["postAudit"]["counts"]["zoteroBibliographyFields"], 1)
            self.assertTrue(res_z["postAudit"]["integrity"]["hasZoteroDocProps"])

            # 2. Mendeley dialect
            men_docx = tdir / "mendeley_out.docx"
            res_m = inject_docx_csl_fields(src_docx, men_docx, references=refs, dialect="mendeley")
            self.assertEqual(res_m["injectedInTextFields"], 2)
            self.assertTrue(res_m["injectedBibliographyField"])
            self.assertEqual(res_m["postAudit"]["citationMode"], "mendeley_live_csl")
            self.assertEqual(res_m["postAudit"]["counts"]["mendeleyCslCitations"], 2)
            self.assertEqual(res_m["postAudit"]["counts"]["mendeleyBibliographyFields"], 1)
            self.assertTrue(res_m["postAudit"]["integrity"]["hasMendeleyDocProps"])


_WORD_REFS = [
    {
        "number": 1,
        "title": "FinBERT",
        "authors": ["A. Huang"],
        "venue": "Contemporary Accounting Research",
        "year": 2023,
        "doi": "10.1111/1911-3846.12832",
    },
    {
        "number": 2,
        "title": "Leakage and the reproducibility crisis",
        "authors": ["S. Kapoor", "A. Narayanan"],
        "venue": "Patterns",
        "year": 2023,
        "doi": "10.1016/j.patter.2023.100804",
    },
]


class WordDialectTests(unittest.TestCase):
    def test_make_word_source_tag(self) -> None:
        csl = normalize_to_csl_item(_WORD_REFS[1], 2)
        self.assertEqual(make_word_source_tag(csl, 2), "Kapo23_2")

    def test_issue_not_polluted_by_ieee_number(self) -> None:
        csl = normalize_to_csl_item({"number": 13, "title": "X", "year": 2020}, 13)
        self.assertNotIn("issue", csl)
        self.assertEqual(csl["_number"], 13)

    def test_word_dialect_injection_and_audit(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tdir = Path(td)
            src = tdir / "plain.docx"
            _build_minimal_docx(src)
            out = tdir / "word_out.docx"
            res = inject_docx_csl_fields(src, out, references=_WORD_REFS, dialect="word")

            self.assertEqual(res["injectedInTextFields"], 2)
            self.assertTrue(res["injectedBibliographyField"])
            audit = res["postAudit"]
            self.assertEqual(audit["file"], str(out.resolve()))
            self.assertEqual(audit["citationMode"], "word_builtin_citation")
            self.assertEqual(audit["counts"]["wordBuiltinCitations"], 2)
            self.assertEqual(audit["counts"]["wordBibliographyFields"], 1)
            self.assertEqual(audit["counts"]["zoteroCslCitations"], 0)
            align = audit["integrity"]["referenceTextAlignment"]
            self.assertTrue(align["isAligned"])
            self.assertEqual(align["checkedCount"], 2)
            self.assertEqual(align["matchedCount"], 2)
            self.assertEqual(align["mismatches"], [])

            with zipfile.ZipFile(out) as z:
                names = set(z.namelist())
                for part in (
                    "customXml/item1.xml",
                    "customXml/itemProps1.xml",
                    "customXml/_rels/item1.xml.rels",
                ):
                    self.assertIn(part, names)
                doc = z.read("word/document.xml").decode("utf-8")
                self.assertIn(" CITATION Huan23_1 \\l 1033 ", doc)
                self.assertIn(" CITATION Huan23_1 \\l 1033 \\m Kapo23_2 ", doc)
                self.assertIn(" BIBLIOGRAPHY \\l 1033 ", doc)
                item1 = z.read("customXml/item1.xml").decode("utf-8")
                self.assertIn("<b:Tag>Huan23_1</b:Tag>", item1)
                self.assertIn("<b:Tag>Kapo23_2</b:Tag>", item1)
                self.assertIn('SelectedStyle="\\IEEE.XSL" StyleName="IEEE"', item1)
                ET.fromstring(item1.encode("utf-8"))

                doc_rels = z.read("word/_rels/document.xml.rels").decode("utf-8")
                self.assertIn("../customXml/item1.xml", doc_rels)
                ct = z.read("[Content_Types].xml").decode("utf-8")
                self.assertRegex(
                    ct, r'PartName="/customXml/item1\.xml"\s+ContentType="application/xml"|ContentType="application/xml"\s+PartName="/customXml/item1\.xml"'
                )
                for name in names:
                    if name.endswith((".xml", ".rels")):
                        ET.fromstring(z.read(name))

    def test_reference_text_alignment_catches_swapped_metadata(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tdir = Path(td)
            src = tdir / "plain.docx"
            _build_minimal_docx(src)
            swapped = [dict(_WORD_REFS[1], number=1), dict(_WORD_REFS[0], number=2)]
            for dialect in ("word", "zotero", "mendeley"):
                out = tdir / f"swapped_{dialect}.docx"
                res = inject_docx_csl_fields(src, out, references=swapped, dialect=dialect)
                align = res["postAudit"]["integrity"]["referenceTextAlignment"]
                self.assertFalse(align["isAligned"], dialect)
                self.assertEqual(len(align["mismatches"]), 2, dialect)

    def test_zotero_and_mendeley_alignment_true(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tdir = Path(td)
            src = tdir / "plain.docx"
            _build_minimal_docx(src)
            for dialect in ("zotero", "mendeley"):
                res = inject_docx_csl_fields(src, tdir / f"{dialect}.docx", references=_WORD_REFS, dialect=dialect)
                align = res["postAudit"]["integrity"]["referenceTextAlignment"]
                self.assertTrue(align["isAligned"], dialect)
                self.assertEqual(align["checkedCount"], 2)

    def test_invalid_dialect_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            src = Path(td) / "plain.docx"
            _build_minimal_docx(src)
            with self.assertRaises(ValueError):
                inject_docx_csl_fields(src, Path(td) / "o.docx", references=_WORD_REFS, dialect="bogus")

    def test_mcp_entries_sorted_by_number(self) -> None:
        import types
        from unittest.mock import patch

        class _DummyFastMCP:
            def __init__(self, *args, **kwargs) -> None:
                pass

            def tool(self, *args, **kwargs):
                return lambda fn: fn

            def resource(self, *args, **kwargs):
                return lambda fn: fn

            def prompt(self, *args, **kwargs):
                return lambda fn: fn

        dummy_fastmcp = types.ModuleType("fastmcp")
        dummy_fastmcp.__path__ = []
        dummy_fastmcp.FastMCP = _DummyFastMCP
        dummy_fastmcp_tools = types.ModuleType("fastmcp.tools")
        dummy_fastmcp_tools.ToolResult = object
        dummy_mcp = types.ModuleType("mcp")
        dummy_mcp.__path__ = []
        dummy_mcp_types = types.ModuleType("mcp.types")
        dummy_mcp_types.TextContent = object

        with patch.dict(
            sys.modules,
            {
                "fastmcp": dummy_fastmcp,
                "fastmcp.tools": dummy_fastmcp_tools,
                "mcp": dummy_mcp,
                "mcp.types": dummy_mcp_types,
            },
        ):
            import zotero_cite_mcp

            loaded = {"entries": [{"number": 3, "title": "C"}, {"number": 1, "title": "A"}, {"number": 2, "title": "B"}]}
            out = zotero_cite_mcp._extract_and_sort_reference_entries(loaded)
            self.assertEqual([e["number"] for e in out], [1, 2, 3])


if __name__ == "__main__":
    unittest.main()
