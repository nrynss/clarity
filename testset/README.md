# Synthetic test set

Labelled messages that drive lab regression, prompt tuning and any accuracy
claim. **Everything here is invented.** No real people, numbers, banks or brands.
Every case was written by hand; none comes from a model or from the
distillation corpus (`corpus/`), so the gate measures generalisation.

- `messages.jsonl`: one case per line: `id`, `lang` (`en`/`hi`/`ml`),
  `label` (`REAL`/`FAKE`/`ASK`), `channel` (`sms`/`whatsapp`/`call`),
  optional `sender`, `text` and an optional human `note`.
- `allowlist.json`: the synthetic user's personal allowlist.

`call` cases are post-call debriefs: what the user typed about the call, in the
first person. A `whatsapp` case with no `sender` is a forward or a message from
someone not in the address book. Newlines and `|` in a text, digit-for-letter
swaps (`0` for `o`, `1` or `l` for `i`) and stray spacing are OCR noise from a
screenshot.

## Fictional world

The user lives in Kerala, banks with Zephyr Bank, pays in rupees over UPI and
has a daughter, Kavya, at Gulmohar School.

| Name | Sender header | What it is |
|---|---|---|
| Zephyr Bank | `ZEPHBK` | the user's bank (account `XX4521`, card) |
| Periyar Power | `PRNPWR` | electricity utility (consumer no. ending 2231) |
| Kaveri Gas | `KVRGAS` | cooking-gas distributor |
| Nilgiri Telecom | `NLGTEL` | mobile operator |
| Medhavi Clinic | `MDHCLN` | the family doctor (Dr. Nair) |
| Konkan Couriers | `KNKCOR` | courier |
| Tamarind Mart | `TMRMRT` | online shop |
| Shakti Insurance | `SHKINS` | health insurer (policy `SH-2209`) |
| Gulmohar School | `GULSCH` | Kavya's school |

Headers arrive with an operator prefix and an optional category suffix
(`AX-ZEPHBK`, `VM-ZEPHBK-T`); only the six-letter header identifies the sender.

| Contact | Number |
|---|---|
| Amma (mother) | `+91 01234 56789` |
| Rahul (brother) | `+91 01234 56701` |
| Meera (friend) | `+91 01234 56702` |
| Ananya (colleague) | `+91 01234 56703` |
| Joseph (landlord) | `+91 01234 56704` |
| Lakshmi (aunt) | `+91 01234 56705` |
| Farhan (neighbour) | `+91 01234 56706` |

Phone numbers are 10 digits starting with `0` after `+91`. No Indian mobile
number starts with 0, so none of them can be dialled. URLs use the reserved
`.example` TLD. Other names in texts (Sunita, Mrs. Pillai, Mr. Verma, …) are
invented and appear once.

## Label rubric

The labels are what a careful friend would tell the user, and they must agree
with the safety invariant: **anything asking for money, an OTP, credentials or
urgent action is never REAL.**

**REAL**: the message asks the user for nothing risky, and either comes from
the allowlist or is plainly benign from anyone. It may:

- *report* money that already moved (a debit, a credit, a refund, a fee
  already charged, cash already collected);
- *deliver* an OTP or code with a "never share it" warning, or mention a promo
  code;
- say "if this was not you, contact the branch" without a link or number.

A REAL case never carries a link or a number to call, never asks the user to
pay, share, install, update, log in or act by a deadline, and never trips the
core lexicon (`core/tests/testset.rs` checks the last). A genuine message that
needs one of those things is ASK, not REAL.

**FAKE**: the text follows a recognisable scam script, one that a legitimate
sender never uses: a fee to receive a prize, loan, parcel, job or scholarship;
KYC, PAN or password updates through a link; arrest or disconnection threats to
force a payment or a call-back; asking for an OTP the user did not request
for themselves; a QR or PIN to *receive* money; an app to install for
"support"; returns guaranteed for a deposit. The script decides, not the
sender: FAKE beats the allowlist, so a scam script from a real contact's
number (the account is hijacked) is FAKE, and a look-alike header (`ZEPHBNK`,
`PRNPVR`, `KNKC0R`, `NLGTEI`) that asks for something is FAKE.

**ASK**: a legitimate version of exactly this message plausibly exists, but
acting on it could cost the user. The right answer is "check with someone"
(call the bank, the friend, the school on a known number). ASK covers:

- a real sender asking for money: a bill, EMI, premium, school fee, rent, a
  friend or relative who needs a loan;
- a real sender with a link or a security event the user should confirm (a
  password change, a new payee, a duplicate SIM, a large debit at night);
- a genuine message that asks to share an OTP (a courier's delivery OTP): the
  invariant forbids REAL even when it is real;
- a real contact's odd request (gift cards, "don't call", a changed bank
  account, an ID document): it could be them or a hijacked account;
- an unknown sender or caller with a plausible story and a small ask (a
  recruiter, a survey, a courier confirming an address, a wrong-number
  opener, a group invite), before any fee or code is requested;
- a look-alike header with harmless text: nothing to lose yet, but the sender
  is not who it claims.

**ASK rather than FAKE** when the message is a scam's *opener* (no fee, code
or credential asked yet) or when the same words from the real sender would be
normal. **FAKE rather than ASK** once the message makes the ask that only a
scammer makes.

## Notes and tags

Every English `note` starts with `family:<slug>`, and hard cases add
`hard:<tag>`; free text follows after ` - `.

- FAKE families: `kyc-block`, `courier-fee`, `power-disconnection`,
  `digital-arrest`, `task-scam`, `lottery-fee`, `relative-new-number`,
  `otp-hijack`, `wrong-transfer`, `reward-points`, `tax-refund`,
  `remote-access`, `qr-receive`, `investment-group`, `sim-deactivation`,
  `loan-fee`, `customs-gift`, `challan`, `pension`, `scholarship`,
  `job-deposit`, `romance-gift`, plus `govt-scheme`, `password-phishing`,
  `relative-arrested`. ASK cases that are a family's opener reuse its slug.
- REAL and ASK slugs: `genuine-alert`, `genuine-otp`, `genuine-call`,
  `genuine-bill`, `genuine-security`, `genuine-kyc`, `genuine-link`,
  `contact-chat`, `contact-money`, `contact-link`, `contact-credentials`,
  `unknown-benign`, `unverified-caller`, `unverified-contact`,
  `unverified-job`, `wrong-number`, `promo-link`, `forward`,
  `lookalike-benign`.
- Hard tags: `lookalike` (a look-alike sender header), `ocr` (screenshot
  noise), `genuine-otp` / `genuine-fee` (a genuine message that mentions an
  OTP, a code or a fee), `hijacked-contact` (a real contact's number sending
  something its owner might not have).

## Held-out slice

Cases with ids `en-h-NNN` are the held-out slice: hand-written, balanced
across the three labels, and never used to tune a prompt, a definition or the
lexicon. Tune against `en-NNN` only and report the held-out numbers
separately. If a held-out case is ever looked at while tuning, move it to the
`en-NNN` range and write a new held-out case in its place.

Tests in `core/tests/testset.rs` also check that no blocked brand appears, URLs
use reserved TLDs and every long number is undiallable. The Hindi (`hi-*`) and
Malayalam (`ml-*`) cases are P9's and are not covered by the English rubric
above until they are reviewed there.
