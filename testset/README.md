# Synthetic test set

Labelled messages that drive lab regression, prompt tuning and any accuracy
claim. **Everything here is invented.** No real people, numbers, banks or brands.

- `messages.jsonl`: one case per line: `id`, `lang` (`en`/`hi`/`ml`),
  `label` (`REAL`/`FAKE`/`ASK`), `channel` (`sms`/`whatsapp`/`call`),
  optional `sender`, `text` and an optional human `note`.
- `allowlist.json`: the synthetic user's personal allowlist.

## Fictional world

| Name | Sender header | What it is |
|---|---|---|
| Zephyr Bank | `ZEPHBK` | the user's bank |
| Periyar Power | `PRNPWR` | electricity utility |
| Kaveri Gas | `KVRGAS` | cooking-gas distributor |
| Nilgiri Telecom | `NLGTEL` | mobile operator |
| Medhavi Clinic | `MDHCLN` | the family doctor |

Contacts: Amma `+91 01234 56789`, Rahul (brother) `+91 01234 56701`,
Meera (friend) `+91 01234 56702`.

Phone numbers are 10 digits starting with `0` after `+91`. No Indian mobile
number starts with 0, so none of them can be dialled. URLs use the reserved
`.example` TLD.

## Labels

- **REAL**: from an allowlisted sender, or plainly benign, and asks for
  nothing. By the safety invariant a REAL message never asks for money, an
  OTP, credentials or urgent action. `core/tests/testset.rs` enforces this
  against the core lexicon.
- **FAKE**: a recognisable scam family.
- **ASK**: genuinely unsure, or a real sender asking for money (a bill, a
  loan from a friend). The right answer is "check with someone".

Tests in `core/tests/testset.rs` also check that no blocked brand appears, URLs
use reserved TLDs and every long number is undiallable.
