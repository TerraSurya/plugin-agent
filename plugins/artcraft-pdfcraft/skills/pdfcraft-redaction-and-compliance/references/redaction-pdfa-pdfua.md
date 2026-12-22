# Redaction, PDF/A, PDF/UA & Signatures Runbooks (`pdfcraft-cli 0.23.2`)

Always confirm JSON schemas via `tool_search` (or `pdfcraft-cli tools`) before calling a tool.

## 1. Triple-Verified Redaction Runbook

1. Open source from `ARTCRAFT_READ_ROOT` (`doc_open`) and check page count/structure (`doc_info`).
2. Locate target text (`text_find`) or inspect target pages (`page_render`).
3. Mark redactions (`redact_mark`). Review marked targets; remove mistakes with `redact_clear`.
4. Commit permanent removal (`redact_apply`) and save a **new copy** (`doc_save`) inside `ARTCRAFT_WRITE_ROOT`.
5. **Reopen the saved copy** and verify all three gates:
   - `doc_audit_redactions` → zero faux redactions found.
   - `text_extract` / `text_find` → zero hits for the sensitive strings.
   - `page_render` → redacted areas visually obscured with surrounding content intact.
6. Report redacted pages/items, audit status, and saved path. Do **not** paste the redacted secrets back into your final report unless the user needs a masked confirmation.

## 2. PDF/A Archival Runbook

| Step | Tool | Purpose |
| --- | --- | --- |
| 1 | `doc_info` | Read declared PDF/A or PDF/UA level and document metadata. |
| 2 | `pdfa_verify` | Identify compliance blockers before converting. |
| 3 | `doc_convert_colours` | Optional color-space normalization if flagged during verification. |
| 4 | `pdfa_convert` | Produce archival PDF/A output copy inside `ARTCRAFT_WRITE_ROOT`. |
| 5 | `pdfa_verify` | Confirm final conformance on the saved output copy. |

## 3. PDF/UA Accessibility Remediation Loop

| Step | Tool | Purpose |
| --- | --- | --- |
| 1 | `accessibility_check` | Full baseline check of document structure and tagging issues. |
| 2 | `accessibility_find_untagged` | Pinpoint untagged pages, elements, and content streams. |
| 3 | `accessibility_autotag_preview` | Preview proposed structure tags before mutating the file. |
| 4 | `accessibility_autotag_apply` | Apply structure tagging to untagged document content. |
| 5 | `accessibility_autotag_form_fields` | Tag interactive form fields for screen-reader navigation. |
| 6 | `accessibility_review_record` / `accessibility_review_save` / `accessibility_review_load` | Track items requiring manual editorial judgment. |
| 7 | `accessibility_report` / `accessibility_review_html` | Produce shareable remediation reports. |

## 4. Digital Signature Tools

- Inspect: `sign_list`, `sign_trust`
- Discover/create signing IDs: `sign_windows_ids`, `sign_keychain_ids`, `sign_id_create`
- Sign (only when authorized): `sign_document`
- Rule: Never mutate and overwrite a signed PDF silently; preserve the signed original in `ARTCRAFT_READ_ROOT` and disclose signature invalidation risk if edits are requested.
