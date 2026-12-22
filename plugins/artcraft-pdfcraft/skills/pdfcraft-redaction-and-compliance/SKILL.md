---
name: pdfcraft-redaction-and-compliance
description: Performs permanent PDF redaction with faux-redaction auditing, PDF/A archival conversion and verification, PDF/UA accessibility tagging and remediation, and digital signature workflows in PDFCraft.
---

# PDFCraft Redaction, Compliance & Signatures

Use this skill for high-stakes PDF workflows where silent failures create legal, privacy, archival, or accessibility risks.

## 1. True Redaction Protocol (Never Faux-Redact)

- **Never** draw opaque rectangles or shapes over sensitive text—underlying text streams remain selectable and searchable.
- Always mark regions or matches with `redact_mark` (clear mistakes with `redact_clear`) and permanently purge underlying content with `redact_apply`.
- Save to a new copy in `ARTCRAFT_WRITE_ROOT`, then run **triple verification**:
  1. **Faux-redaction audit**: run `doc_audit_redactions` (equivalent to `pdfcraft-cli audit`) and confirm zero faux redactions remain.
  2. **Text stream check**: run `text_extract` / `text_find` on the saved output to confirm every redacted string is completely absent.
  3. **Visual check**: run `page_render` on every redacted page and verify redacted zones are clean and surrounding text/layout remain readable.

## 2. PDF/A Archival Compliance

1. Check baseline conformance with `pdfa_verify` (and `doc_info` for declared PDF/A level).
2. Convert only when archival conformance is requested using `pdfa_convert`.
3. Re-run `pdfa_verify` on the saved copy and report any remaining non-conformances (such as missing embedded fonts or unsupported color spaces).

## 3. PDF/UA Accessibility Compliance

1. Run `accessibility_check` and `accessibility_find_untagged` to baseline tag tree, reading order, alt text, language, and form field issues.
2. Preview automated remediation with `accessibility_autotag_preview`, apply with `accessibility_autotag_apply` and `accessibility_autotag_form_fields` when appropriate, and record human-review items with `accessibility_review_record`.
3. Re-check and export structured findings with `accessibility_report` / `accessibility_review_html`. Clearly distinguish automated fixes from items needing manual review (e.g., meaningful alt text descriptions).

## 4. Digital Signature Safety

- Always check existing signatures (`sign_list`, `sign_trust`) before modifying a PDF.
- **Warn the user before editing a signed PDF**, because saving structural edits invalidates existing digital signatures.
- Apply new signatures with `sign_document` (inspecting available IDs via `sign_windows_ids` / `sign_keychain_ids` / `sign_id_create`) only when explicitly authorized.

## Detailed Reference

- Step-by-step runbooks and tool mapping for redaction, PDF/A, PDF/UA, and signatures: [redaction-pdfa-pdfua.md](references/redaction-pdfa-pdfua.md)
