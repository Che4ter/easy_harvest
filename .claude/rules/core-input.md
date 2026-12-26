---
paths:
  - "**/src/**/*.rs"
  - "**/tests/**/*.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli f455fa1990c4514ee9998f4ed75608c634829a8c core/rules/core-input.md
-->

<!-- core/rules/core-input.md · loads on domain code, forms and their tests -->

# Parsing and validating outside input

`(policy)`: a project decision, not an official doc; a project overlay may differ.

Outside input is data the product did not write: uploaded files, mail, pasted logs, identifiers from other systems, form text. Bounding its size before work is a stack rule (Elixir: SEC-10).

- **INPUT-01** A lenient decoder (base64, quoted-printable, a character set, a multipart body) that skips or stops at bad input reports the loss to its caller with the result; a partial result is marked partial, never returned as complete. *(test: one bad byte in the middle of the input; the result says partial)*
- **INPUT-02** A validator for an external identifier (an account SID, a container image reference, a domain name, a digest) follows the format's specification, cited next to the validator, and its tests carry the specification's examples and the format's well-known values. *prevents* valid identifiers refused, or invalid ones stored, by a pattern written from a few samples. *(test: one vector per well-known value and per edge case of the specification)*
- **INPUT-03** Each length limit names one unit (bytes, code points or grapheme clusters), stated once where the limit is defined, and the client and the server enforce it in that unit. HTML `maxlength` counts UTF-16 code units, so it is the client check only for a limit in that unit; otherwise the client check is the server's validation (a live validate) or a script counting that unit. *prevents* client and server disagreeing on multi-byte text. *(test: a multi-byte value at the limit passes both sides)*
- **INPUT-04** A coarse prefilter (an SQL `LIKE`, an index lookup) that selects candidates for a stricter matcher is at least as broad as the matcher's normalisation (the same case folding, unescaping of obfuscated notations, whitespace rules). *prevents* matches the matcher never sees. *(test: one case per notation the matcher accepts, fed through prefilter and matcher)*
