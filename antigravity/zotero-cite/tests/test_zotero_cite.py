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
from docx_csl_injector import W_NS, audit_docx_citations, expand_citation_numbers, inject_docx_csl_fields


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


if __name__ == "__main__":
    unittest.main()
