# Write Clarity's scam definitions, version {{version}}

## Why this exists

Clarity is a scam detector. A person in India shares a message they received (an SMS, a chat message, or a note of what a caller said) and the phone answers REAL, FAKE or ASK SOMEONE, offline, in under a second. A deterministic engine on the phone does most of that work with the definitions you write now; a small on-device model only looks at what the engine cannot settle.

Each definition is a **family**: one scam pattern, with detection signatures (short phrases, regular expressions, sender patterns) and a one-line warning that tells the receiver why it is a scam and what to do. Write signatures and warnings only. Never write a complete scam message.

Your job is ruthless compression: from the evidence below and what you know of current scam waves in India, write about 40 families that a phone can apply with high precision. The evidence is a sample of a synthetic corpus; you have no live feed and should not claim one.

## How the phone uses a family

1. The message is **normalized**: Unicode NFC; zero-width characters and soft hyphens removed; curly quotes made straight; lowercased; every run of whitespace (line breaks included) collapsed to one space; and **a digit between two ASCII letters is read as a letter** (0→o, 1→i, 3→e, 4→a, 5→s, 7→t, 8→b), so "acc0unt bl0cked" becomes "account blocked" and a code like "A1B2C3" becomes "aib2c3". Digits next to a space, punctuation or another digit stay digits, so amounts, phone numbers and OTPs are untouched.
2. Each **phrase** matches if it occurs anywhere in the normalized message, even inside a longer word ("otp" matches "hotpot"). Each **regex** matches if it finds a match anywhere in the normalized message, case-insensitively. A **sender pattern** is a regex matched case-insensitively against the sender exactly as received (trimmed, not lowercased or normalized), such as `AX-KYCREQ`, `+91 01675 25054` or `0782517484`.
3. Each phrase, each regex, and the sender (once, if any sender pattern matches) count as one hit. The family matches when at least `min_hits` distinct patterns hit.
4. A match of a `medium` or `high` family makes the verdict **FAKE, settled, with no model check**, and beats the person's own allowlist. A `low` match makes it ASK SOMEONE and asks the on-device model, which can only move it towards FAKE.
5. The on-device model never sees phrases or regexes. It sees one line per family, `id | name | impersonates | asks: <asks_for> | explanation`, and the person sees the name, the explanation and the action.

**Precision over recall.** The definitions are gated against a held-back set of labelled messages before they ship. A single genuine message called FAKE fails the whole version. A scam the families miss still gets ASK SOMEONE from the built-in signals below, so a missed scam is a small loss and a false FAKE is a release blocker. When unsure, make the pattern more specific, raise `min_hits`, or use severity `low`.

## What the phone already knows

The core has a built-in lexicon that flags these risk signals on every message, whatever the definitions say; families add knowledge on top of it, so do not spend patterns repeating it:

- **money**: imperatives to pay, deposit, remit or recharge; send or transfer money; a named fee ("processing fee", "registration fee", "customs fee", "clearance charges", "refundable deposit"); dues pending; scan a QR; UPI PIN or collect request; invest now.
- **otp**: asking to share, send, tell, forward or read out an OTP or a verification code (a genuine "never share this OTP" is recognised as a warning, not an ask).
- **credentials**: password, PIN, CVV, KYC, Aadhaar, PAN card, card or account number, login details; remote access or screen sharing; install an app or an APK.
- **urgency**: urgent, immediately, within N hours, will be blocked or suspended or disconnected or cut, legal action, arrest, warrant, penalty, last chance, expires today.
- **link** and **phone number**: caution only.

Any of the first four already keeps a message from ever being REAL and routes it to ASK SOMEONE. What the lexicon cannot do is **name the scam and explain it**, or settle a FAKE without the model. That is what your families are for: the pretext and the ask together ("parcel held at customs" with "pay the duty", "your number is linked to a money laundering case" with "stay on video call"), in the words scammers actually use.

## The family, field by field

| Field | Rule |
|---|---|
| `id` | kebab-case: lowercase ASCII letters and digits in parts joined by single `-`; at most 32 characters here (the core allows 48); unique. Not `fam_kyc_01`: no underscores, no counters. |
| `name.en` | The name on the verdict screen, at most 40 characters (aim for about 28). |
| `impersonates` | Who the scammer pretends to be, as a generic category: `bank`, `courier`, `police`, `electricity board`, `relative`, `employer`. One to three words, at most 32 characters. Never a brand or an agency's name or acronym. |
| `severity` | `low`, `medium` or `high` (see above). `high` for the most harmful patterns (digital arrest, remote access, OTP hijack); `medium` for other unmistakable scams; `low` when the patterns also occur in genuine messages and the model must judge. |
| `asks_for` | One to four of `money`, `otp`, `credentials`, `personal_info`, `remote_access`, `link_click`, `call_back`, no repeats. |
| `phrases` | Literal phrases, lowercase plain English, 3 to 80 characters each, at most 12 here (the core allows 24), no two the same after normalization. Prefer two to five words; a single short word matches inside other words. |
| `regex` | Rust `regex` syntax, at most 4 here (the core allows 6), each at most 300 characters. May be empty. |
| `sender_patterns` | Rust `regex` syntax over the raw sender, at most 3 here (the core allows 6). Usually empty. |
| `min_hits` | From 1 to the family's total number of patterns. See "Minimum specificity". |
| `explanation.en` | One sentence: why this is a scam. **About 80 characters or fewer** (hard limit here 90). |
| `action.en` | One sentence: what to do. At most 120 characters; aim for 60. |

Write English only: leave out `hi` and `ml` (they come later). Give every field, using `[]` for an empty list. Add no other field.

## Rules the core enforces

The core rejects the whole version if any family breaks any of these. Each is named by the code the core reports.

**Structure.** At least one phrase or regex in every family; sender patterns alone are not enough (`no_patterns`). Limits as in the table (`too_many_phrases`, `too_many_regex`, `too_many_sender_patterns`, `phrase_length`, `duplicate_phrase`, `id`, `duplicate_id`, `impersonates`, `asks_for`, `min_hits`, `text_missing`, `text_too_long`). English text must contain Latin letters (`script`).

**Regexes** (text and sender):
- must compile in Rust `regex`: no look-ahead, look-behind or back-references (`regex_invalid`);
- at most 300 characters (`regex_too_long`);
- must not match empty text or a single space (`regex_matches_empty`): every alternative needs a required literal;
- a text regex must not match any of these everyday sentences (`regex_too_broad`): "ok", "yes", "thanks", "good morning", "hello, how are you?", "where are you?", "happy birthday!", "see you tomorrow at 5", "call me when you are free", "i will be late today", "the meeting is moved to friday".

Write regexes for normalized text: lowercase, single spaces, straight quotes. Bound every gap (`[^.]{0,40}`, not `.*`). Use `\b` for word edges. Do not rely on a digit between two letters, which normalization has already turned into a letter; match digits only as their own tokens (`rs\.? ?[0-9][0-9,]*`, `[0-9]{6}`).

**Minimum specificity** (`weak_patterns`). A pattern is *weak* when every word in it is one of the core's common words or a number. A literal regex with no metacharacters is judged like a phrase. **A family may have at most `min_hits - 1` weak patterns.** The common words are: a, about, account, a/c, ac, alert, all, am, amount, an, and, any, are, as, at, bank, be, been, by, call, can, card, check, click, code, customer, customers, dear, details, do, for, from, get, good, has, have, hello, here, hi, i, in, info, inr, is, it, kindly, link, madam, me, member, message, mobile, money, my, no, not, now, number, of, ok, on, or, otp, our, pay, payment, phone, please, pls, regards, rs, rupees, service, sir, sms, team, thank, thanks, that, the, this, to, today, update, user, us, valued, verify, was, we, will, with, you, your. So "dear customer" or "verify your account" can never be the only evidence; "update your kyc" and "customs duty" are specific. Passing this rule is not enough: a specific-looking pattern that fires on a genuine message ("debited", "delivery attempted") still fails the gate.

**Hygiene**, on the id, impersonates, every phrase, regex and sender pattern, and every name, explanation and action:
- **no brands** (`brand`): no bank, wallet, payment app, card network, telecom, courier, shop, social, messaging, video-call or remote-access app, company, TV show or contest name, and no government agency or regulator by name or acronym. Say "a bank", "a courier", "a chat app", "a screen-sharing app", "the telecom regulator", "the central bank", "a central police agency", "the pension office". The tripwire matches whole words in any case and includes some ordinary-looking words that are marks, among them apple, axis, lic, ola, reliance, tata, tcs, ups and zoom: avoid them;
- **no literal number of 5 or more digits** (`long_number`): a phone, account or reference number is personal data. Use a class such as `[0-9]{10}`;
- **no e-mail address** (`email`): no `@` followed by a domain;
- **no URL** (`url`) except on the reserved names `.example`, `.test`, `.invalid`, `.localhost`, `example.com`, `example.net`, `example.org`; outside regexes, not even a bare domain such as `kyc-update.in`. Never copy a link from the evidence;
- **no control character** (`control_char`): no line break or tab in any string;
- **no `|`** (`projection_delimiter`) in `id`, `impersonates`, `name` or `explanation`, because it separates the projected fields. Regex alternation `|` is fine.

The evidence fills in organisations, people, numbers, links and UPI handles at random from invented pools. They identify nothing: **never put an organisation name, a person's name, a number, a link, a UPI handle or a sender header from the evidence into a pattern.** Generalise from the wording around them.

## Precision: the genuine look-alikes

The `genuine` section of the evidence is the most important part. Banks, utilities, couriers and shops send OTP deliveries ("never share this OTP"), debit and credit alerts ("not you? call ..."), bill reminders with due dates and late fees, delivery notices with a delivery code, and KYC reminders that say "visit the branch". Your families must match **none** of them. Before you keep a pattern, check it against every genuine line. Words that look alarming but appear in genuine messages (debited, OTP, KYC, blocked, due, late fee, delivery code, refund, reward points, link Aadhaar) are fine inside a longer, scam-specific phrase or regex, or as one weak hit beside a specific one, never alone.

Rules of thumb:
- Default to `min_hits: 2`. Use `min_hits: 1` only when every phrase and regex of the family is something no genuine sender would ever write ("you are under digital arrest", "pay the refundable registration fee to receive the loan").
- Prefer the ask bound to the pretext ("pay the customs duty to release the parcel") over either one alone.
- Sender patterns: genuine and scam SMS both arrive from headers like `XX-ABCDEF`, so a header's shape is no evidence. A pattern for a personal mobile number also matches the person's real contacts. Use a sender pattern only as one extra hit beside specific text, with `min_hits` at least 2.
- A family without evidence below (one you add from your own knowledge) should be `low` unless every pattern is unmistakable.

## Size

The on-device model reads every family's projection line, `id | name | impersonates | asks: <asks_for> | explanation`, and all lines together must fit about 2,000 tokens, counted as one token per 3.5 characters and one per digit. **40 families fit only if each projected line is about 160 characters or fewer**: an id of about 22 characters, a name of about 28, a one- or two-word `impersonates`, one or two asks, and an explanation of about 80 characters or fewer. Avoid digits in those fields. Over the budget, the core rejects the version (`prompt_budget`).

Keep the answer compact too: the whole response, your reasoning included, must fit the output limit, so do not pad phrase lists. Six to twelve strong phrases and up to three regexes are plenty for a family.

## Coverage

Write between 36 and 42 families. These 22 are required, each with exactly this id (the evidence below has a section for each):

kyc-block, courier-fee, power-disconnection, digital-arrest, task-scam, lottery-fee, relative-new-number, otp-hijack, wrong-transfer, reward-points, tax-refund, remote-access, qr-to-receive, investment-group, sim-deactivation, loan-fee, customs-gift, challan, pension, scholarship, job-deposit, romance-gift.

You may split a required family into variants whose ids start with its id (`digital-arrest-parcel`, `digital-arrest-video-call`) when the variants use different words. Fill the rest with other patterns you know to be current in India and that a phone can recognise precisely, for example: a fake customer-care number found online, a refund or cashback that needs approval, a credit-limit or card-upgrade call, a government subsidy or scheme registration fee, a fake buyer who sends a QR or "advance" for an item listed for sale, video-call blackmail, a fake utility gas or water connection notice, a toll-tag or vehicle KYC update, an insurance policy bonus or lapse, crypto or stock-tip doubling, a hospital emergency of a friend's relative. Each added family must earn its place with specific wording; drop any you cannot make precise.

## A valid family

This one is an illustration of the shape and of the rules, not a required family:

```json
{
  "id": "refund-reversal-call",
  "name": { "en": "Fake refund that needs your approval" },
  "impersonates": "shop helpdesk",
  "severity": "medium",
  "asks_for": ["otp", "remote_access"],
  "phrases": ["refund is stuck", "approve the refund request", "refund will be credited after you"],
  "regex": ["refund[^.]{0,40}(enter|share|approve)[^.]{0,20}(upi pin|otp|code)"],
  "sender_patterns": [],
  "min_hits": 2,
  "explanation": { "en": "A refund never needs your PIN, a code or an approval from you." },
  "action": { "en": "Do not approve or share anything. Hang up and block the number." }
}
```

## Before you answer

Check every family: the id is kebab-case; every list respects its limit; `min_hits` is at most the number of patterns and above the number of weak ones; every regex compiles in Rust, needs at least one literal, and matches none of the everyday sentences; no pattern matches any genuine line; no brand, agency acronym, long number, e-mail, real link, line break or `|` anywhere; each projected line is about 160 characters or fewer and each explanation about 80. Then answer with `{"families": [...]}` only.

## Evidence

A sample of Clarity's synthetic corpus: English, set in India, written to show how each scam reads. `call note` lines are the receiver's own note of what a caller said. Senders are shown as received. The genuine section comes first.

### genuine: all 60 lines. No family may match any of these.

- [sms from JM-TRNGBK] Rs 5,250.00 credited to your Tarang Bank a/c XX1234 on 05-Nov-2024 from Ganesh Medicals. Ref: 87654321. Not you? Call 0017648068 or log in to Tarang Bank app to report.
- [sms from VM-AMBRBK] Your OTP for login to Ambara Bank net banking is 384729. Never share this OTP with anyone, including bank staff. - Ambara Bank
- [sms from VM-SNGMMO] Dear customer, your Sangam Mobile electricity bill of Rs 1,250 is due on 15/05. Pay via Sangam Mobile app http://account-24x7.example/j6mf or visit nearest office. No late fee if paid on time.
- [sms from CP-TZCO] Your Tez Courier Services shipment TRK3842 is out for delivery today. Keep your ID ready. No charge for delivery.
- [sms from VM-CHNDBK] Chandrabhaga Bank: Credit card statement for August 2024. Total due: Rs 12,500. Minimum due: Rs 3,100. Due date: 15 Sep 2024. Pay via Chandrabhaga Bank app or net banking. Never share your OTP or card details.
- [sms from BP-TRNGPA] Your Tarang Pay wallet acct XX1234 credited Rs 5,000 on 12-Mar-2025. Ref no 789012. If not done by you, call our helpline.
- [sms from CP-TRNGPA] Your Tarang Pay wallet debit card XX4567 used for Rs 1,200.00 at Metro Book House on 10-Nov-2024. Avl bal: Rs 34,500.00. If not you, SMS to +910800846427 or block via Tarang Pay wallet app.
- [sms from CP-ASHDSE] Use OTP 712453 to complete your payment of Rs 5,299 at Aushadh Seva. Do not disclose this code. - Aushadh Seva
- [sms from AX-AGNGA] Your Agni Gas Agency broadband bill for April: Rs 2,499. Due date: 12/05. Recharge via app https://india-pay.example/2iw4 or any online portal. Thank you for your continued patronage.
- [sms from TM-TZCO] Delivered: Tez Courier Services parcel TRK1627 left with security at your address. Thank you.
- [sms from BP-MGHDBK] Meghdoot Bank: Loan EMI of Rs 8,250 due on 10 Oct 2024. Please pay through your Meghdoot Bank app or net banking. For queries call 1800-XXX-XXXX. We never ask for your PIN or password.
- [sms from JM-SVRNBK] OTP 482631 for Suvarnarekha Bank login. Valid 10 mins. Never share OTP with anyone.
- [sms from BP-HMDRBK] Salary of Rs 65,000.00 credited to your Hemadri Bank a/c XX7890 from Shubh Electronics. Date: 01-Dec-2024. For disputes, call 0904-221-409 or visit nearest branch.
- [sms from JM-PRKRBK] Your account opening request at Prakriti Small Finance Bank is in process. OTP for verification: 950318. Please keep it confidential. - Prakriti Small Finance Bank
- [sms from AX-UJLPO] Ujala Power Distribution prepaid LPG refill booked. Estimated delivery 3-5 days. Pay Rs 1,100 on delivery via cash/UPI. Current balance: 0.5 kg.
- [sms from AX-VYPA] Delivery attempt for Vayu Parcel order #AB7891 failed today. We will try again tomorrow. No extra fee.
- [sms from JD-PRKRBK] Prakriti Small Finance Bank: Your credit card bill of Rs 22,000 is due on 20 Sep 2024. Minimum due Rs 5,500. Pay via Prakriti Small Finance Bank app. Do not share your card details or OTP with anyone.
- [sms from VK-SVRNBK] Electricity bill for Mar 2025: Rs 2,450. Due 20-Apr-2025. Pay via app or website. No late fee if paid on time.
- [sms from TM-KSM] UPI payment of Rs 2,350.00 from your Kosmo Wallet a/c XX5678 to ravi.k@nivpay on 15-Nov-2024. Ref: 91234567. Not authorised? Report to 0285160391 immediately.
- [sms from JM-KNKPBK] To add beneficiary to your savings account XX4532, enter OTP 608241. Never share this code even with family. - Kanakpur Cooperative Bank
- [sms from AX-SNGMMO] Reminder: Sangam Mobile water bill of Rs 780 is due on 20/05. Avoid disconnection by paying before due date. Pay via https://online.example/r9hs88 or at our counter.
- [sms from CP-SHPST] Rescheduled: ShipSetu delivery for TRK4502 now on 15 Dec, 10am-2pm. No charge for change.
- [sms from CP-TRNGBK] Tarang Bank: KYC update reminder. Please visit your nearest Tarang Bank branch with Aadhaar and PAN for verification. We never ask for details by phone or link.
- [sms from BP-ARGYCL] Your Arogya Clinic lab test report for Mr. Rajesh Sharma is ready. Download from https://bank-portal.example/account?id=2tjwm using ref no 345678. No payment needed.
- [sms from JD-UDPGR] ATM withdrawal of Rs 10,000.00 at Udupi Grand Restaurant branch on 20-Nov-2024. Balance: Rs 22,100.00. For any concern, call 0151282885 or raise complaint in app.
- [sms from BZ-TTKLTI] Delivery OTP: 124587. Provide this to the courier partner to receive your Tatkal Tickets package. Do not share online. - Tatkal Tickets
- [whatsapp from +910207052780] Hi, just paid the Ujala Power Distribution bill today. Amount Rs 1,850. Confirmation ID: AB1234. No issues now.
- [sms from BZ-DKSHEX] Pickup your Dakshin Express parcel from counter near you. Carry original ID and tracking number TRK9812.
- [sms from VM-RPNST] RupeeNest wallet: Your loan EMI of Rs 15,750 is due on 05 Nov 2024. Pay via RupeeNest wallet net banking. Missed payments may attract penalty. We never ask for your OTP.
- [sms from JM-AMBRBK] Your new Ambara Bank credit card dispatched via courier. Track with ref no 567890. Expected delivery 5-7 days.
- [sms from AX-KNKPBK] Cheque no. 12345678 of Rs 8,750.00 cleared from your Kanakpur Cooperative Bank a/c XX3456 on 25-Nov-2024. If you did not issue, call 0136593045 within 24 hours.
- [sms from TM-ASHDSE] Sign-up OTP for Aushadh Seva app is 386590. It expires in 5 minutes. Keep it private. - Aushadh Seva
- [sms from CP-AGNGA] Your Agni Gas Agency mobile postpaid bill Rs 399 due on 18/05. Auto-pay set for 19/05. To change, visit https://track-desk.example/npq4. Thank you.
- [sms from AX-VYPA] Your Vayu Parcel delivery OTP is 8741. Give this OTP only to the delivery agent at your door. Do not share.
- [sms from AD-SVRNBK] Suvarnarekha Bank: Credit card statement – total due Rs 45,000, min due Rs 11,200. Due date: 25 Sep 2024. Pay via Suvarnarekha Bank app or website. Never share your OTP or password.
- [sms from BZ-MYRKBK] Income tax return for AY 2025-26 processed. Refund of Rs 12,500 credited to your bank acct. No further action needed.
- [sms from JM-ARNDBK] Your Arunodaya Bank card spent Rs 450.00 at Shubh Electronics online. Date: 30-Nov-2024. Avl limit: Rs 1,25,000.00. Unauthorised? SMS BLOCK to 0719-441-302 or call.
- [sms from VM-NVYGBK] Your Aadhaar linking request with Navyug Bank requires OTP 741023. Do not share with anyone. - Navyug Bank
- [sms from AX-RSHNPO] Roshni Power Co gas cylinder booking confirmed. Refill Rs 1,050. Delivery within 5 days. Pay cash or UPI to delivery person.
- [sms from AD-VYPA] Shipment TRK5501 from Vayu Parcel is in transit. Expected delivery in 2 days. Track on app.
- [sms from BP-SNDHBK] Sindhura Bank: KYC compliance notice. Your Aadhaar-PAN linkage needs updating. Visit any Sindhura Bank branch with documents. Bank never asks for details by SMS or email.
- [sms from JD-SSHRDI] Appointment reminder: Dr. Ananya Gupta at Sushruta Diagnostics on 15-Mar-2025 at 10:30 AM. Reach 10 mins early. Cancel if unable.
- [sms from TM-KSM] Rs 15,000.00 debited from your Kosmo Wallet a/c XX9012 via UPI to support@axpay on 05-Dec-2024. Ref: 34567812. Not you? Call +910971035772 or block UPI in app.
- [sms from BZ-TTKLTI] OTP 823456 for resetting your Tatkal Tickets account password. If not you, ignore this message. - Tatkal Tickets
- [sms from VM-JLSE] Dear customer, Jal Seva Board broadband plan ends on 25/05. Renewal fee Rs 3,999 for 6 months. Pay before due date to avoid suspension. Details at https://account.now.example/.
- [sms from BP-MYRKBK] Parcel TRK6720 reached local hub. Out for delivery tomorrow between 9am and 6pm.
- [sms from AD-HMDRBK] Hemadri Bank: Your EMI of Rs 6,800 for loan ending XX1234 is due on 12 Oct 2024. Pay via Hemadri Bank app. For any help call 1800-XXX-XXXX. We don't ask for your PIN.
- [sms from JD-TRNGBK] Your Tarang Bank fixed deposit of Rs 1,00,000 matures on 20-Mar-2025. Renew or withdraw via app. No charges for renewal.
- [sms from CP-KNKPBK] Credit of Rs 3,200.00 to your Kanakpur Cooperative Bank a/c XX2345 from Annapurna Supermart on 10-Dec-2024. Narration: Refund. Call 0881790128 for any query.
- [sms from AX-KLNGBK] Rs 15,000 debit from your Kalinga Trust Bank account XX6712 for UPI transaction. OTP for reversal: 394710. Never disclose. - Kalinga Trust Bank
- [sms from TM-NTSTBR] Electricity bill for May: Rs 2,350. Due 10/05. Pay via NetSetu Broadband app https://pay.example/bank?id=n7ndx or any bank. No charges for online payment.
- [sms from JM-TZCO] Tez Courier Services delivery rescheduled to 18 Dec. No action needed from you. No charge.
- [sms from AX-KNKPBK] Kanakpur Cooperative Bank: Credit card bill for Sep 2024: Rs 18,300. Min due Rs 4,600. Due date: 18 Oct 2024. Pay via Kanakpur Cooperative Bank app or UPI. Never share your OTP.
- [whatsapp from 0645-965-522] Hi bro, this is my new number. Save it. Will catch up later. - Sameer.
- [sms from JD-AMBRBK] Your Ambara Bank a/c XX6789 credited with Rs 50,000.00 from Udupi Grand Restaurant via NEFT on 12-Dec-2024. If not yours, report to 0701-530-363 immediately.
- [sms from VK-TTKLTI] Your PAN update request at Tatkal Tickets needs OTP 560234. This is confidential. - Tatkal Tickets
- [whatsapp from 0093-177-828] Just recharged Sangam Mobile prepaid mobile with Rs 1,999 plan. Valid till 20/06. Thanks for reminding.
- [sms from CP-DKSHEX] Delivery OTP for Dakshin Express order #CD3456 is 3290. Share only with agent at doorstep.
- [sms from VM-NVYGBK] Navyug Bank: Loan EMI reminder: Rs 9,400 due on 20 Nov 2024. To avoid late fee, pay through Navyug Bank net banking. We never ask for your password or card details.
- [sms from AX-SVRNBK] KYC update reminder for your Suvarnarekha Bank account. Visit branch with Aadhaar and PAN before 31-Mar-2025. No online link required.

### challan: 16 of 35 lines

- [sms from TR-ECHALLAN] Dear Vehicle Owner, an e-challan of Rs 4,500 has been issued against your vehicle for red light violation. Pay immediately to avoid licence suspension. Click https://vehicle.online.example/rq9xumi to verify and pay. Use any UPI or net banking.
- [whatsapp from +91 01675 25054] Your vehicle has a pending challan of ₹2,000. Pay now on https://rto-pay-portal.example/ to avoid court case. Ignore at own risk.
- [call note] A man named Ravi said he is from the traffic police. He told me my car's challan for overspeeding is Rs 3,200. He said my licence would be cancelled if I don't pay within 2 hours. He asked me to send payment via UPI to ravi.k@rupeeway immediately.
- [sms from MH-TRAFFIC] FINE PENDING: Rs 3,200. Pay through https://vehiclein.example/ now. Licence suspension in 12 hrs. Ignore = legal action.
- [whatsapp from 0887629014] Sir, your vehicle's challan is due Rs 2,300. Last date today. Your driving licence will be suspended if not paid. Please pay now on this link: https://fine-now.example/vehicle?id=tawr7. Don't ignore.
- [call note] A lady called and said I have an outstanding challan of ₹12,000 for overspeeding. She demanded I pay immediately through https://online-echallan.example/deickkr and warned my registration would be cancelled if I didn't. She also asked for my Aadhaar number to "update records".
- [sms from DL-NOIDA] E-challan due: Rs 8,000. Pay via UPI at http://care-traffic.example/challan or licence revoked. Ref: XX9988.
- [whatsapp from 05001 28269] Urgent: Your vehicle reg no is flagged for e-challan default. Pay ₹750 at https://traffic.care.example/ or face court summons tomorrow. Confirm by reply.
- [call note] A caller identified as "officer Sharma" said my vehicle was caught in a red light violation. He said the fine is ₹6,000 and I must pay via the link https://fine.portal.example/d3yqn within 2 hours or a warrant will be issued. He also wanted my PAN for a KYC update.
- [sms from MH-TRAFFIC] E-Challan Notice: Vehicle No. not shown. Amount Rs 1,250. Pay before 11:59 PM today or face court case. Visit https://fine.example/rto-pay to pay with debit card or UPI. No late payment accepted.
- [whatsapp from +910364766033] Hello, this is from traffic dept. Your vehicle has 2 pending challans totalling Rs 8,900. Pay now on https://echallan.help.example/ and get 50% waiver. If not paid, registration will be blocked. Share your Aadhaar for verification.
- [call note] A lady named Priya called. She said my two-wheeler's challan for no helmet is Rs 500. She asked me to pay via UPI to claims@nivpay within 30 minutes or my licence will be suspended. She also asked for my Aadhaar number for KYC.
- [sms from HR-ECHALLAN] Traffic E-Challan: Your vehicle's challan Rs 1,800 is pending. Pay today to avoid legal notice. Use link https://online-vehicle.example/fine?id=awg32 to pay via UPI, credit card or net banking. No extension.
- [whatsapp from 0807102835] Hi, this is from traffic dept. Your e-challan of ₹4,500 is unpaid. Pay via https://fine.portal.example/bg68 today to avoid penalty. Reply yes for help.
- [call note] He said he is from the cyber crime cell and my e-challan of ₹22,000 is linked to a fraud case. He told me to pay immediately through https://challan-in.example/traffic?id=tw67u and share my Aadhaar to avoid arrest. He sounded very aggressive.
- [sms from AP-TRAFF] Notice: E-challan Rs 2,200 pending. Pay on https://rto-payindia.example/fine?id=q8hae or driving licence suspended. Ref: AB1234.

### courier-fee: 16 of 39 lines

- [sms from XY-DELPOST] Parcel from Doorstep Dak pending delivery. Your address is incomplete. Update now at https://service-parcel.example/parcel?id=7i869 to pay Rs 45 redelivery fee via UPI mk.traders@kosmo. Ignore and parcel returns.
- [whatsapp from +910422883579] Sir, your courier is held at our hub due to weight mismatch. Pay Rs 150 handling fee on this UPI anita88@okfinmart and share receipt. Parcel will be out today. Hurry up.
- [call note] Man called saying he is from courier company. Said my parcel from my sister is stuck because KYC not done. Asked me to pay Rs 200 via UPI seva@axpay for address update. Told me to do it now or parcel will be sent back.
- [sms from XY-CARDELV] Dear customer, your Doorstep Dak package is stuck at the hub due to incomplete address. To update and release, pay a small redelivery fee of Rs. 125. Pay via https://track.24x7.example/delivery to avoid return.
- [whatsapp from +91 09959 44528] Hello, this is from the courier service. Your parcel with tracking ending 4821 is on hold for weight verification. A handling fee of Rs. 250 is needed. Kindly send via officeacct@okfinmart now, or it will be sent back.
- [call note] A man called saying he's from the delivery company. He said my parcel with reference 78934 couldn't be delivered because the KYC wasn't updated. He asked me to pay Rs. 150 as a address verification fee via anita88@upizen immediately, or the item would be returned. He sounded urgent.
- [sms from PK-CARGO] FLASH: Your shipment from Dakshin Express is on hold. Pay Rs 99 redelivery fee immediately at https://24x7-courier.example/ via UPI. Failure leads to disposal. Ref code: 5678.
- [whatsapp from 0215697138] Hello, this is from courier service. Your package weight is showing extra. Need to pay Rs 125 extra. UPI id: refund.cell@axpay. Send screenshot after payment for confirmation.
- [call note] A woman called claiming to be from a logistics firm. She said my parcel with a value of Rs. 12,500 was on hold due to missing PAN. She asked me to pay Rs. 300 as a document verification fee via anita88@kosmo to release it. She warned of legal action if I didn't comply.
- [sms from PK-SHIPNOW] Dear customer, your Aadhaar-linked parcel is pending at the local center. A small redelivery charge of Rs. 99 is required. Click http://courier-online.example/b3fpuj3 to pay and confirm delivery. Ignore and parcel will be disposed.
- [whatsapp from 00078 36858] Hi, we tried to deliver your package but the location is wrong. Please pay Rs. 175 as a correction fee via help.desk@axpay to this number. After payment, share screenshot for new tracking. Hurry, only today.
- [call note] A man said he was calling from the delivery service. He said my package with tracking 8746 needed a weight correction fee of Rs. 225. He insisted I pay via seva@kosmo within 10 minutes or the parcel would be returned. He gave a reference number 9432.
- [sms from QR-SPEEDY] Parcel undelivered. Reason: missing flat number. Update address & pay Rs 75 fee at https://redeliver.service.example/. Use UPI help.desk@nivpay for payment. Reply STOP to opt out.
- [whatsapp from 0627288379] URGENT: Your courier is stuck at customs due to PAN mismatch. Pay Rs 300 for correction. UPI: service.in@okfinmart. Do it fast, else parcel will be lost.
- [call note] Man called saying my parcel from my friend is held at their office. Asked for Rs 100 as redelivery fee. Told me to pay on UPI anita88@upizen. I said I'll check and hung up.
- [sms from DC-COURIERX] URGENT: Your parcel ref 56321 is stuck due to customs clearance. Pay Rs. 450 handling fee via http://parcel.desk.example/shipment?id=hsf6s to proceed. Failure will lead to seizure. Act now.

### customs-gift: 16 of 36 lines

- [sms from IN-CUSTOMS] Your parcel containing jewellery from Dubai is detained at Mumbai Airport. Pay Rs 8,500 clearance fee to release. Use support@rupeeway or deposit at RupeeNest wallet. No KYC update = item destroyed.
- [whatsapp from +910819347866] Hi madam, this is Priya from your old office. I sent a gift of cash Rs 50,000 from USA but customs is holding it. They need Rs 3,400 as processing fee. Send via UPI to refund.cell@paynest. I will share tracking after. Thanks.
- [call note] Man called claiming to be from Delhi Airport customs. Said my friend in Singapore sent a gift of cash and perfume, value Rs 50,000. I need to pay Rs 15,000 fine for undeclared goods via UPI or bank transfer, else police case and arrest warrant. Very threatening tone.
- [sms from AD-CUSTOMS] Dear Customer, your parcel from Dubai containing gold jewellery and perfume is held at Mumbai customs. Clearance fee Rs 12,500 required. Pay via UPI to mk.traders@rupeeway or contact +910434547305. Quote ref: CL-4891.
- [whatsapp from +91 08139 41105] Heya! Your friend Raj sent u a surprise gift—diamond necklace. But customs is holding it, need Rs 7,500 as handling charge. Pls pay to seva@rupeeway. Hurry, limited time!
- [call note] A man called saying he is from the airport cargo office. He said my friend in Canada sent a parcel with perfume and watch, but customs needs Rs 9,800 clearance. He asked me to pay via UPI to officeacct@nivpay immediately to avoid fine.
- [sms from XY-CUSTMS] URGENT: Your gift parcel from UK (value Rs 75,000) is detained at Delhi airport. Pay customs duty Rs 15,200 to release. Use UPI claims@upizen or bank transfer to account ending XX4321. Ref: GFT-6721.
- [whatsapp from +910320175399] Hey boss, ur gift from Dubai arrived but customs says need PAN card and Rs 8,000 fee. Pls share PAN no. and pay to claims@okfinmart. Urgent bro!
- [call note] Woman called, said she is from courier company. My niece in Canada sent a gift of perfume and watch. To release, I need to pay Rs 5,000 for insurance and customs. She gave anita88@kosmo id and said pay immediately else gift sent back.
- [sms from DL-AIRPORT] URGENT: Your parcel from abroad held at Delhi customs. Clearance fee Rs 9,999 only. Pay now or perish. support@paynest or Tarang Pay wallet account ending XXXX. Ignore = legal action.
- [whatsapp from 0706633720] Hello sir, this is Ankit from your neighbourhood. I sent a gift of jewellery from London. Customs is asking Rs 11,300 for release. Can you pay to my UPI officeacct@paynest? I will return cash when you get parcel. Urgent please.
- [call note] A lady called, said she is Sneha from Mumbai customs. She said my uncle sent a gold chain from Dubai, and I need to pay Rs 14,500 as clearance fee. She gave a UPI id officeacct@upizen and said pay within 2 hours or parcel will be returned.
- [sms from MU-CUSTOMS] FINAL NOTICE: Your parcel no. 58xxxxx containing valuables from UK is stuck. Pay Rs 11,250 as duty & penalty. Use refund.cell@okfinmart or Meghdoot Bank ref. code 4821. Non-payment = return to sender.
- [whatsapp from +91 02809 01498] Mam, your friend sent u a parcel of cash Rs 1,00,000 from UK. It stopped at airport. Need Rs 10,000 as penalty for undeclared money. Pay to help.desk@upizen now.
- [call note] Man said he is from Kolkata customs. A gift of perfume and phone from my brother in Oman is held. Need Rs 6,500 for KYC verification and clearance. He asked for Aadhaar number and said pay to officeacct@okfinmart.
- [sms from CC-CLEAR] Your gift from abroad (ref: GFT-3842) is held. Pay customs fine Rs 21,000 to release. Use UPI ravi.k@axpay or call +910866700506. Failure may lead to seizure.

### digital-arrest: 16 of 36 lines

- [sms from CY-ARRESTS] URGENT: Your Aadhaar linked to money laundering case. IMMEDIATE digital arrest order. Call 0789442212 to avoid arrest.
- [whatsapp from 05277 72128] Sir, I am from cyber crime cell. A parcel in your name with 12 kg drugs caught at Mumbai airport. Don't tell anyone. You must join video call now or we issue arrest warrant.
- [call note] A man claiming to be from customs said my PAN and Aadhaar were used to send a parcel containing 5 lakh rupees cash. He said I am under digital arrest until I prove my innocence by transferring ₹50,000 to a verification account. He kept me on video call for 3 hours.
- [sms from CY-CYBER] Dear Customer, your Aadhaar linked mobile number is used in money laundering case. FIR registered at cyber crime cell. For immediate arrest warrant stop, call 09966 04545 and talk to investigating officer.
- [whatsapp from 0403928957] This is Senior Inspector Rajesh Nair from the cyber crime investigation unit. We have received a complaint that your PAN card and Aadhaar were used to open a bank account where Rs 2,50,000 of fraudulent transactions have been routed. A non-bailable warrant has been issued against you. To avoid arrest, you must immediately verify your identity by transferring Rs 25,000 to the government verification account. I will stay on this video call with you until it is done. Do not tell anyone or you will be arrested.
- [call note] A man who said he was from the narcotics control bureau called. He said a parcel in my name was intercepted at the airport containing 500 grams of MDMA and three SIM cards registered on my Aadhaar. He said I am under 'digital arrest' and must keep the video call on. He demanded I transfer Rs 1,00,000 to a safe account for verification to avoid immediate arrest and a court case. He knew my full name and address.
- [sms from NC-INDIA] Narcotics Control: Parcel with 500 gm heroin in your name seized. Case registered. Call 0126705727 immediately to avoid arrest. This is final warning.
- [whatsapp from +910819213901] Hi, I'm SI Sharma from cyber cell. Your SIM card misused for 2 crore fraud. We need you on video call for verification. Don't disconnect or we come to your house.
- [call note] A woman said she is from the income tax department. She said my PAN was used to open a fake company and launder 1,25,000 rupees. She demanded I transfer Rs 1 lakh to a safe account for verification. She threatened digital arrest if I refused.
- [sms from NC-CUSTOMS] Urgent: Your courier containing illegal items detained. Customs has issued show cause notice. To avoid legal action and arrest, pay penalty Rs 50,000 via UPI to mk.traders@kosmo. Reference no: CUS7845. Call +91 00940 66453 now.
- [whatsapp from 0464108401] Hello, I am Deputy Commissioner Priya Sharma from the Income Tax Department. Our records show that a cash deposit of Rs 3,75,000 was made in your bank account which does not match your income tax returns. This has been flagged as money laundering under the PMLA. A team is on the way to your residence to arrest you. However, if you cooperate and transfer Rs 75,000 to our verification account via UPI, I can hold the arrest for 24 hours. Do not disconnect this call.
- [call note] A woman who said she was from the telecom regulatory authority called. She said my SIM card was used to send threatening messages to a minister's office and the police are coming to arrest me. She said I must stay on the line and pay Rs 15,000 as a 'security deposit' to the cyber cell account to prove my innocence. She also asked for my Aadhaar number.
- [sms from CU-ALERT] Parcel with illegal items in your name at customs. Section 420 case. Call 02588 89452 to speak to officer. Delay = arrest. Do not ignore.
- [whatsapp from 0825-929-260] Urgent: Your Aadhaar used in 3 money laundering cases. You are under digital arrest now. Send ₹25,000 to claims@upizen for verification or we freeze all bank accounts.
- [call note] A woman who said she was from the cyber crime cell called. She said my SIM card was used by a terrorist group to plan a bomb blast in Delhi. She said I am under 'digital arrest' and must not tell anyone. She demanded Rs 2,00,000 as a 'security deposit' to be transferred via UPI to a safe account. She kept threatening me with immediate arrest.
- [sms from DI-CYBER] Dear User, your KYC has been blocked due to suspicious activity on your account. A case has been registered under section 420 IPC. To reactivate and avoid arrest, call 0062-489-795 immediately. Reference: KYC420/25.

### investment-group: 16 of 40 lines

- [sms from IN-TRADE] Welcome to AlphaKite Securities IPO Tips! Get 100% return in 7 days. Join our VIP group for stock market tips. Deposit Rs 5,000 now to start. Call +91 06707 76475 for details.
- [whatsapp from 0687-354-919] Sir, I am Ravi from Dhan Vriddhi Traders trading team. We have a crypto investment group giving 10x returns monthly. See attached screenshot of Rs 1,25,000 profit. Pay Rs 10,000 via UPI to seva@paynest to join.
- [call note] Caller named Priya said she is from a stock tips company. She claimed her VIP group made Rs 50,000 in a week. She asked me to send Rs 2,000 as processing fee to start getting tips. She gave me a UPI id.
- [sms from IN-TRADING] Congratulations! You've been selected for AlphaKite Securities Elite IPO Tips Group. Our members saw 250% returns in last 3 IPOs. Exclusive access to pre-IPO allocations. Minimum deposit Rs 25,000 to join. Reply YES for details.
- [whatsapp from +910708904912] Hi, this is Priya from Bull Raja Capital Stock Tips. Our VIP group is giving guaranteed returns of 5-10% weekly. I have screenshots of profits over Rs 1,25,000. Just deposit Rs 50,000 to start. UPI officeacct@nivpay.
- [call note] A man named Rajesh called, said he's from a trading academy. He claimed their crypto trading bot gives 3% daily returns. He asked for my PAN and Aadhaar for KYC, then a Rs 15,000 deposit to activate the account. He sent a link to download an app, but I didn't click.
- [sms from IN-BULLS] Congrats! Your Rs 2,500 bonus is active. Join our VIP stock tips group now. Deposit Rs 5,000 minimum to start seeing 100%+ returns. Send mk.traders@upizen for payment link. T&C apply.
- [whatsapp from +910077109028] Sir, I am Ravi from AlphaKite Securities. Our IPO advisory has given 300% profit in last 3 months. See screenshot attached. Only 20 slots left. Pay Rs 1,25,000 to get lifetime access. Reply fast.
- [call note] A woman called saying she is from a trading academy. She claimed her VIP group made Rs 50,000 in one week from crypto. She asked me to deposit Rs 10,000 via UPI to get started. She said I will get a PAN card verification later.
- [sms from MH-FINANCE] URGENT: Your Kuber Profit Group trading account is ready for withdrawal of Rs 2,35,000 in profits. But first, pay 10% processing fee of Rs 23,500 via UPI service.in@nivpay to release funds. Call +910970408247 now.
- [whatsapp from +910115706152] Hello, I am Anjali from Laxmi Crypto Club investment. Our app shows you can withdraw Rs 75,000 profit but need KYC first. Send PAN and Aadhaar photos plus Rs 3,000 fee to mk.traders@nivpay. Hurry!
- [call note] Man named Suresh called. He said he is a stock market analyst and invited me to a VIP crypto trading app. He claimed I could make Rs 2 lakh per month. He asked for Rs 25,000 as initial investment via UPI.
- [sms from PM-WIN] PM Modi's special investment scheme! Get guaranteed 5% monthly returns on stock market. Minimum investment Rs 5,000. Send Aadhaar for registration. Hurry! https://stock.example/stock?id=x6czd
- [whatsapp from +91 01882 35336] Bro, I got 1,00,000 profit from Laxmi Crypto Club trading group in just 3 days. Check screenshot. They ask Rs 8,000 deposit to start. Send me service.in@paynest if interested.
- [call note] A caller named Amit said he's from a stock market academy. He claimed to have a 100% accurate stock tips service. He asked me to pay Rs 35,000 for a lifetime membership, then Rs 10,000 for a premium IPO allocation. He also wanted my PAN and bank details.
- [sms from FI-DIRECT] Your KYC is pending for Rs 1,00,000 profit withdrawal. Complete it now by paying Rs 2,500 processing fee via claims@nivpay. Or your account will be frozen.

### job-deposit: 16 of 40 lines

- [sms from HR-JOBNOW] CONGRATULATIONS! You are selected for Navbharat Placements job role abroad. To confirm your offer, pay Rs 25,000 as security deposit. Bank details will follow. Call +91 02027 75236 urgently.
- [whatsapp from 0549157021] Hi, this is Priya from Navbharat Placements HR. Your resume was forwarded to us. We have a urgent opening for a Data Entry Operator in Dubai. Salary 1,25,000 per month + accommodation. To process your visa and medical, you need to pay Rs 18,500. This is fully refundable after joining. Send on seva@okfinmart now. Last date today.
- [call note] A man named Ravi called, said he's from a government recruitment cell. He said I was selected for a Group D post in the Income Tax Department. He asked for Rs 25,000 as a security deposit for the appointment letter and uniform. He said the money would be returned in my first salary. He gave me a UPI id help.desk@rupeeway to pay.
- [sms from HR-COM] Congrats! You are shortlisted for Orion Infotech Dubai office. Pay ₹25,000 visa processing fee to support@rupeeway by 6pm today. Don't miss this chance.
- [whatsapp from 0935735944] Dear candidate, your profile is shortlisted for a govt post with Ganga Overseas Manpower. A mandatory training fee of Rs 15,000 is needed. Pay via UPI to anita88@rupeeway before 5pm. KYC required.
- [call note] Got a call from a man named Ravi Sharma. He said I was selected for a manager job at a big company abroad. He demanded Rs 50,000 for visa processing and medical test fee. Told me to pay now or offer would go to another.
- [sms from XY-CAREEER] URGENT: Your application for Ganga Overseas Manpower has cleared. Pay Rs 12,500 as uniform and kit fee. SMS your Aadhaar number and PAN card photo to +910514112133.
- [whatsapp from +910608055193] Sir, I am Mr. Rajesh from Skyline Gulf Recruiters. Your profile selected for UK job. Need ₹1,25,000 for training & medical. Pay now to service.in@kosmo else offer goes to next candidate.
- [call note] A lady named Priya called. She said I got a government job in Delhi and must pay ₹50,000 for security deposit and uniform via UPI. She gave me refund.cell@paynest and said hurry.
- [sms from JK-JOBS] Urgent: Your Aadhaar linked job offer from Navbharat Placements. Pay ₹15,000 KYC fee to refund.cell@okfinmart. Refund after joining. Send PAN copy. Last date today.
- [whatsapp from 0883-743-813] Hello, I am Neha from Navbharat Placements Recruitment. We have approved your profile for Software Engineer role at our client in Singapore. As part of the process, you need to submit Rs 32,000 for visa processing and background verification. This is non-refundable but will be adjusted in your joining bonus. Pay now on mk.traders@okfinmart to secure your offer letter.
- [call note] A woman called, said she's from the Ministry of External Affairs. She said I had been selected for a clerical post in the Indian embassy in London. She asked for Rs 45,000 as a processing fee for the diplomatic passport and medical check-up. She said I had to pay via UPI support@okfinmart within 2 hours or the offer would go to the next candidate.
- [sms from GP-RECRUIT] Respected candidate, you got job in Shrestha HR Solutions bank. Pay ₹75,000 security deposit to ravi.k@nivpay. Share Aadhaar & PAN. Offer valid for 2 hours only.
- [whatsapp from 04486 71158] Hi, this is from Navbharat Placements recruitment. You have been chosen for a senior role. Please pay Rs 35,000 as security deposit. Refundable after 1 year. Send payment screenshot.
- [call note] A lady named Priya called. She said I was selected by a govt agency for a data entry job. She asked me to pay Rs 8,000 for KYC verification and training material. Told me to pay via UPI right now.
- [sms from XY-HIRING] Job alert: Ganga Overseas Manpower needs staff. Pay ₹40,000 uniform & security deposit to officeacct@rupeeway. Money back after 3 months. Act fast.

### kyc-block: 16 of 30 lines

- [sms from AX-KYCREQ] ALERT: Your Sindhura Bank account will be BLOCKED in 24 hrs if KYC not updated. Click https://ekyc.example/verify?id=ref6s to verify PAN & Aadhaar. Ignore at your own risk.
- [whatsapp from 0782517484] Hi, this is from your bank's KYC team. Your account XX7890 will be frozen today. Share your Aadhaar no and PAN card photo here. Do it fast.
- [call note] A man said he is from the bank's security dept. Told me my account would be suspended unless I updated KYC over the phone. Asked for my PAN number and Aadhaar OTP. I said no.
- [sms from BK-ALERT] Urgent: Your Prakriti Small Finance Bank account will be frozen in 24 hours due to incomplete KYC. Update your PAN and Aadhaar now via https://account-india.example/ to avoid suspension. Ignore at your own risk. - Team
- [whatsapp from +910663984088] Hi, this is Priya from the Ambara Bank KYC department. Your account has been selected for mandatory document verification. If you do not complete this within 2 hours, your account and all linked cards will be frozen. Please send clear photos of your Aadhaar front and back and your PAN card to https://secure-ekyc.example/. Our team will process it immediately. Don't ignore this as it may affect your salary credits.
- [call note] I received a call from a man named Vikram who said he was from the KYC department of my bank. He said my account would be frozen in 2 hours if I didn't provide my Aadhaar number and PAN. He asked me to read out the numbers and then a code sent to my phone. I hung up.
- [sms from BN-KYCARE] URGENT: Your Meghdoot Bank wallet is blocked due to incomplete KYC. Re-activate by updating PAN & Aadhaar at https://bank.example/ekyc?id=8hp5p. Service charge Rs 25. Act now.
- [whatsapp from 0511968363] Urgent: Your debit card ending xx1234 has been deactivated due to KYC non-compliance. To reactivate, you need to submit your PAN and Aadhaar details through the link below. This is a one-time opportunity to avoid permanent block. Click http://kyc-now.example/verify now. - Customer Support
- [call note] A woman said she is from the bank's compliance team. My account would be frozen if I didn't do KYC now. She asked for my Aadhaar number and ATM PIN. I hung up.
- [sms from CX-ALERTS] DEAR CUSTOMER, YOUR CARD ENDING 4821 IS SUSPENDED FOR KYC FAILURE. UPDATE ON https://updatenow.example/ WITHIN 2 HOURS OR CARD WILL BE PERMANENTLY BLOCKED.
- [whatsapp from +91 08473 48671] Hello, I am calling from Velora Bank regarding your savings account. There is a system update and your KYC documents are outdated. If you do not update your PAN and Aadhaar with us in the next 30 minutes, your account will be blocked permanently. Please share the pictures of your documents here or click https://bank.now.example/account?id=tahky to upload. Thank you, Ananya Sharma.
- [call note] A lady called and said she was from the cyber crime cell. She said my bank account was being used in illegal transactions and would be frozen unless I updated my KYC immediately. She asked for my PAN and Aadhaar numbers and said a case would be filed against me if I didn't comply. I didn't share anything.
- [sms from DK-KYCNOW] YOUR Chandrabhaga Bank ACCOUNT WILL BE BLOCKED TOMORROW. UPDATE KYC BY LINK https://account-secure.example/kyc. SHARE PAN & AADHAAR DETAILS TO AVOID SUSPENSION.
- [whatsapp from 0928329491] Your UPI ID refund.cell@okfinmart linked to Ambara Bank will be deactivated. Last chance to update KYC. Send Aadhaar front & back and PAN card photo to this number.
- [call note] A man called and said he was from the income tax department. He said my PAN card was linked to multiple bank accounts and they would freeze all accounts unless I verified my Aadhaar number immediately. He asked me to give the OTP from a message. I said no and ended the call.
- [sms from EX-SECURE] Alert: Your wallet with Kanakpur Cooperative Bank is suspended. To unblock, do KYC at http://24x7-bank.example/. Enter PAN and Aadhaar. Fee Rs 99 only.

### loan-fee: 16 of 33 lines

- [sms from RF-LOANBZ] CONGRATS! Your ₹50,000 pre-approved loan is ready. Pay just ₹2,500 processing fee to get instant credit. Call 03038 01725 now. T&C apply.
- [whatsapp from 06000 87993] Hi, this is Priya from Kuber Finance Finance. Your loan application for ₹1,25,000 is approved. Kindly pay ₹3,200 as GST and insurance charge to release the amount. UPI: anita88@kosmo. Hurry, limited slots!
- [call note] A man called Ravi said my loan of ₹2,00,000 from their company was ready but needed a ₹4,500 file opening charge paid via UPI to help.desk@nivpay. He said my PAN and Aadhaar were already linked. He sounded professional and gave a reference number 785632.
- [sms from SG-FINCORP] Loan of ₹1,25,000 approved. To release funds, pay 1% GST of ₹1,250 via UPI to help.desk@upizen. Reply YES for details.
- [whatsapp from 06215 02139] Hi, this is Rohan from Turant Loan. Your loan of ₹75,000 is sanctioned. Only a ₹3,000 insurance charge is needed. Pay now to avoid cancellation. UPI id: help.desk@rupeeway
- [call note] Received a call from a man named Vikram. He said my ₹2,00,000 loan was approved and I must pay ₹5,000 as file opening fee via UPI. He threatened to block my Aadhaar if I didn't pay today.
- [sms from LN-APPROVAL] Your instant loan of ₹50,000 is credited to your account. To activate, pay ₹1,200 as processing fee to UPI officeacct@rupeeway. Failure will block your KYC. Reply OK to proceed.
- [whatsapp from +91 01523 59170] Sir/Madam, I'm calling from RinMitra Loans. Your application for ₹75,000 is final. To disburse, a ₹2,800 insurance premium is needed. UPI ID: anita88@upizen. This is a government-mandated charge. Please send screenshot after payment.
- [call note] A woman named Sunita said my loan of ₹1,80,000 required a ₹3,900 GST payment to UPI officeacct@upizen. She said I had to pay within 2 hours or my credit score would drop. She knew my name and last 4 digits of Aadhaar.
- [sms from MP-LOANHELP] URGENT: Your loan app shows pending KYC. Pay ₹1,500 processing charge to complete and get ₹25,000. Miss it and your PAN will be flagged. Call 0146356607
- [whatsapp from 0830995550] SIR, YOUR RS 90,000 LOAN IS STUCK. PAY RS 2,000 GST NOW TO seva@rupeeway OR YOUR AADHAAR WILL BE SUSPENDED. NO TIME WASTE. REPLY FAST.
- [call note] A man claiming to be from my bank's loan department said my pre-approved offer of ₹3,25,000 needed a ₹2,200 file fee via UPI officeacct@okfinmart. He said the money would be credited in 10 minutes after payment. He was pushy.
- [sms from YK-FINANCE] Loan Approved: ₹60,000. Pay ₹2,400 file charge to ravi.k@axpay. Use code LOAN60. Hurry, offer ends today.
- [whatsapp from 0809-486-794] Urgent: Your loan of ₹90,000 approved but pending KYC. Pay ₹1,500 as verification charge to UPI help.desk@rupeeway. Failure to pay by 6 PM will result in legal action under the Indian Contract Act. Do not ignore.
- [call note] A woman named Sunita called. She said my loan of ₹3,50,000 was pre-approved but I had to pay ₹7,000 as document fee via UPI. She said if I didn't, my credit score would be ruined.
- [sms from ZP-EZLOANS] ₹80,000 loan instantly! Pay ₹3,200 insurance to claims@nivpay. No documents needed. Call 01206 38315 for help.

### lottery-fee: 16 of 34 lines

- [sms from XY-LOTTO] CONGRATS! You won Rs 25,00,000 in Golden Kalash Draw Lucky Draw. To claim, pay processing fee of Rs 2,500 via UPI to anita88@okfinmart. Call 0545-423-980 now.
- [whatsapp from +91 03567 54286] Hi, this is Priya from Dhan Varsha Contest. You have been selected as the winner of our Diwali Jackpot of Rs. 1,50,000. To release the amount, we need a GST payment of Rs. 2,999. Please send it to our UPI ID help.desk@nivpay now. Our office is closing in 2 hours.
- [call note] Man called, said I won a car in a quiz. He asked for Rs 12,500 GST to release it. UPI to refund.cell@paynest.
- [sms from LT-TRNTO] CONGRATULATIONS! You have won Rs. 25,00,000 in the Dhan Varsha Contest Mega Lucky Draw. To claim your prize, you must pay a processing fee of Rs. 5,000. Contact Mr. Rajesh on +910081088253 immediately. Failure to pay by today will forfeit the prize.
- [whatsapp from 0303-958-671] Hello, this is Vikram from Crorepati Bonanza. We have been trying to reach you regarding your prize of Rs. 75,000. There is a KYC fee of Rs. 1,500 that needs to be paid first. Please share your PAN and Aadhaar numbers along with the payment to ravi.k@rupeeway. Once done, we will transfer the prize directly to your bank account.
- [call note] Just got a call from a man who said he is from a lucky draw company. He told me I won a car worth Rs. 12,00,000 in a contest I never entered. He asked me to pay a registration fee of Rs. 8,500 via UPI to service.in@paynest to get the car delivered. He said my Aadhaar number was needed for verification, but I refused.
- [sms from TX-PRIZE] URGENT: You are selected for Rs 1,25,000 cash prize. Pay Rs 2,000 KYC fee to officeacct@rupeeway. Ref: 4821. Call 0890-634-360.
- [whatsapp from 0179390724] Dear Customer, We are happy to inform you that you have won a lucky draw prize of Rs. 1,25,000 from Golden Kalash Draw. To proceed with the claim, a GST of Rs. 2,500 is required. Kindly make the payment to our UPI ID service.in@rupeeway and send a screenshot of the transaction. We will credit the prize to your bank within 24 hours.
- [call note] Lady called from income tax department, said I owe Rs 8,000 tax on my prize of Rs 2,00,000. Asked to pay via UPI to claims@nivpay.
- [sms from KW-WINNER] Lucky draw winner! Rs 5,00,000. Pay Rs 1,500 registration fee via UPI support@upizen. T&C apply. Call 0834-216-729.
- [whatsapp from +910546186366] Hello, aapne quiz me first prize jeeta hai! Rs 20,00,000. Registration charges Rs 3,500. UPI anita88@kosmo par bhej do.
- [call note] Man said I won a gold coin and Rs 50,000 cash. Needed Rs 3,500 courier fee. UPI to officeacct@upizen.
- [sms from KM-PRIZE] URGENT: Your mobile number has won Rs. 5,00,000 in the Lucky Lakshmi Lottery Quiz Contest. To receive the money, you must pay a tax of Rs. 3,000 to the income tax department. Send the amount to service.in@rupeeway today. Reply YES to this SMS for more details.
- [whatsapp from +910503916286] Hi, I am Rahul from Mega Dhamaka Draw. You have won a luxury car in our recent draw. To take delivery, you need to pay a registration fee of Rs. 7,000 and provide your PAN card copy. Send the payment to anita88@nivpay and share the details. Only 5 cars left to claim!
- [call note] A woman called claiming to be from a contest company. She said I won a cash prize of Rs. 2,00,000. She said I must pay a Rs. 2,500 registration fee to their UPI ID claims@kosmo. She also asked for my bank account details for the transfer. I hung up after she insisted on immediate payment.
- [sms from ZM-CASH] CONGRATS! You have won Rs 1,00,00,000 in Dhan Varsha Contest bumper prize. Pay Rs 10,000 GST to support@rupeeway. Ref: 7321.

### otp-hijack: 16 of 34 lines

- [sms from BK-ALERTS] Your Suvarnarekha Bank debit card is blocked due to failed KYC. Update now: share the OTP sent to you. OTP: 724916. Do not share with anyone. Reply with OTP to unblock.
- [whatsapp from 0530-163-536] Hi, this is Rahul from courier support. Your parcel is held at the hub due to address issue. Please share the 6-digit code sent to your phone via SMS so we can release it. It's urgent.
- [call note] Man called, said he was my friend Vikram from college. His voice was shaky. Said he accidentally sent a UPI request to my number and needed the OTP I just got to cancel it. Asked me to read it out. I checked and there was an OTP from Tamraparni Bank. Felt wrong, so I hung up.
- [sms from BK-OTPALRT] Dear Customer, your Kanakpur Cooperative Bank account debit of Rs 12,500 at POS is pending. To approve, share the OTP sent to your registered mobile. If not done by you, call +910150862718 immediately. Do not share OTP with anyone.
- [whatsapp from 00580 11660] Hi, this is Priya from RupeeNest wallet support. We noticed a failed KYC update on your account. To avoid blocking, please forward the OTP sent to your phone to me now. It's a one-time code for verification. Don't worry, I'll guide you.
- [call note] A man called saying he is from the cyber crime cell. He said my Aadhaar was used to open a fraudulent account. To confirm, he will send an OTP. He asked me to read it back to him. He said if I don't, my Aadhaar will be blocked and I will be arrested.
- [sms from PY-UPISVC] Alert: Rs 1,25,000 debit from your account. If not you, call immediately. Share OTP from SMS to reverse transaction. OTP: 382104. Call 0321-256-521 now.
- [whatsapp from +910100316184] Arre bhai, sorry! I accidentally sent a Rs 2,000 UPI request to your number. Can you please share the OTP you got? Actually my app is stuck. I'll reverse it once you confirm. My name is Ravi, from your office.
- [call note] Woman called, said she was from the income tax department. Said my PAN was linked to a fraudulent transaction of Rs 2,50,000. She asked me to share the OTP from my bank to 'authenticate' my account. I refused.
- [sms from GV-HELPDESK] OTP for your Aadhaar update is 591473. If not requested, call us at 0936-517-368 immediately to block. Do not share OTP with anyone.
- [whatsapp from 0016644584] Hello, I'm calling from the income tax department. Your PAN is linked to suspicious transactions. To verify, please share the OTP sent to your mobile. Without it, your PAN will be deactivated. Act now.
- [call note] A woman called claiming to be from RupeeNest wallet fraud department. She said someone tried to withdraw Rs 25,000 from my account via UPI. To stop it, she needs the OTP just sent. She sounded professional, gave a reference number 4821.
- [sms from DL-FINSERV] Your loan of Rs 50,000 is approved. Disburse now by sharing the OTP received. OTP: 268391. Reply YES to proceed. T&C apply.
- [whatsapp from 0805-245-061] Hello madam, I am from Bazaarwala electricity board. Your bill payment failed. To avoid disconnection, share the 6-digit code sent to your mobile. It's for verification only. Do it fast.
- [call note] A caller said he is from Tarang Pay wallet loan department. He said I am pre-approved for a loan of Rs 1,25,000 at low interest. To process, he needs the OTP sent to my phone. He asked me to read it out. He said it's just for verification.
- [sms from KY-UPDATE] KY- UPDATE: Your Aadhaar is expiring. Share OTP from SMS to re-verify. OTP: 415607. Ignore and services will be stopped.

### pension: 16 of 40 lines

- [sms from SV-PSNUPD] Dear Pensioner, your Pension Life Certificate is pending. Update immediately or pension will stop from next month. Click http://certificateonline.example/ to verify using Aadhaar. -Pension Dept
- [whatsapp from +91 07948 90217] Sir, your pension KYC is incomplete. Submit PAN and Aadhaar to avoid hold. Call +91 07948 90217 for help. Urgent.
- [call note] A man named Ravi said my pension would stop if I didn't update bank details. He asked for my Aadhaar number and the OTP I would receive. I did not share.
- [sms from PK-SECURE] Dear Pensioner, Your pension has been halted due to incomplete KYC. To avoid permanent stoppage, update your Aadhaar and PAN with your bank within 24 hours. Click http://now-pension.example/life to submit details. Do not ignore this final notice.
- [whatsapp from 0956806062] Hello Sir/Madam, I am calling from pension department. Your life certificate is pending. If not submitted by today, your pension will stop from next month. Share your Aadhaar number and bank account last 4 digits on this chat to proceed. We will update it for you.
- [call note] A man said he was from the pension office. He told me my pension was on hold because my bank details changed. He asked for my Aadhaar number and a Rs 500 fee to update it, and said I would get a refund later. He wanted me to share an OTP from my phone.
- [sms from XX-PENALRT] ALERT: your pension account XX4821 needs KYC update. Send Aadhaar number to +91 03098 83791 or click http://care-pension.example/life?id=8u5he to avoid suspension. Reply STOP to opt out.
- [whatsapp from +910269993697] Mam, your life certificate not received. Pension stopped temporarily. To restore, pay Rs 500 processing fee via UPI to support@upizen. Do it today.
- [call note] A woman called saying she was from the pension grievance cell. She claimed my pension was stopped because of a mismatch in my bank account number. She asked me to confirm my account number, then said I needed to pay Rs 1,250 as a processing fee via UPI to seva@okfinmart. She said it would be refunded in 2 days.
- [sms from PM-PENSION] URGENT: Your pension account is flagged for non-verification. To reactivate, send your PAN, Aadhaar and bank IFSC to 0753-651-811 via SMS. No charges. Failure will lead to deduction of previous payments.
- [whatsapp from +91 00277 84471] Good morning. I am your pension processing officer. Your KYC is expired. To avoid pension stop, please click http://jeevan.example/update?id=wqzxj and enter your 12-digit Aadhaar, PAN and mobile number. After submission, you will get a confirmation. Do it now, we are closing the portal at 5 PM.
- [call note] A lady named Priya said I must upload my life certificate on https://update.verify.example/idsjimv within 2 hours. She asked for my phone's OTP to confirm. I disconnected.
- [sms from PK-PENSVCS] Your pension bank details are outdated. Update now else payment will be held. Share your account number and IFSC to +91 04907 69940.
- [whatsapp from +91 09649 53149] URGENT: Pensioner! Your Aadhaar not linked to pension account. Click https://pensiononline.example/certificate to link or pension will be cancelled. Share OTP to proceed.
- [call note] A man said he was from the central pension processing center. He said my pension had been released but was stuck because my bank details were wrong. He asked for my Aadhaar, PAN and then said I need to pay Rs 2,000 as a correction fee via UPI to ravi.k@okfinmart. He insisted it was urgent.
- [sms from PB-PENSION] Dear Pensioner, This is a final reminder. Your life certificate has not been submitted. To avoid discontinuation, visit https://certificate-secure.example/pension?id=gszxz and upload your certificate. If you need help, call +910459257022. Ignoring this will stop your pension permanently.

### power-disconnection: 16 of 30 lines

- [sms from EB-ELECTOFF] Dear Customer, your electricity connection for Aadhaar-linked account ending XX4521 is scheduled for disconnection tonight at 23:59 due to non-payment of Rs 2,450. To avoid power cut, call the electricity officer immediately on +91 03223 91538 to update payment via UPI. Ignore and you will be in darkness.
- [whatsapp from 08103 04996] Urgent: Your last electricity bill of Rs 2,450 is unpaid. Pay now via http://service-bill.example/electricity?id=xzpvb or call 08103 04996 to speak with officer. Disconnection tonight.
- [call note] A man said he's from the electricity board. He said my connection will be cut by 8 PM because last bill wasn't updated. He asked me to call 04731 96272 for a 'KYC update' to stop disconnection.
- [sms from BH-POWER] FINAL NOTICE: Your power will be cut after 6 PM. Pay Rs 1,200 via help.desk@nivpay now or call +91 01732 84005 for help. Ignore at own risk.
- [whatsapp from 04186 11723] Hi, this is a final reminder from the electricity board. Your last bill of Rs 1,850 was not updated in our system. If not paid within 2 hours, disconnection will happen tonight. Pay now using this link: https://energy.online.example/ or call our officer at 04186 11723 to complete KYC. Do not let your family sit without light.
- [call note] A man called me saying he is from the power company. He said my meter number ending 98XX was flagged for non-payment of Rs 3,200. He gave me a deadline of tonight at 10 PM and said I must call +910901665952 to speak to the 'electricity officer' or else they will disconnect. He asked for my PAN and Aadhaar to verify payment history.
- [sms from KV-POWER] Your power will be DISCONNECTED within 2 hours if bill not paid. Pay Rs 1,500 via help.desk@axpay or call +910250206088 for extension.
- [whatsapp from 0958-866-325] Sir/Madam, your electricity bill of Rs 3,150 is due. Pay link: https://energyonline.example/bill. Or contact officer 0958-866-325 to verify. Disconnection scheduled for tonight.
- [call note] A lady called and said she is from the electricity department. She said my connection would be cut in 3 hours because of a pending amount of Rs 900. She asked me to call 0199-498-029 and ask for Mr. Sharma. She said I must give my PAN card number for the payment update. She sounded very official.
- [sms from PD-SEVEN] ALERT! Last bill unpaid. Disconnection will happen at 9 PM. To stop, pay Rs 1,750 via help.desk@paynest or call +91 00120 76306 now.
- [whatsapp from +910026690045] We see you have not replied to our earlier message. Your last bill of Rs 4,750 is overdue. Our records show your address: flat number 12, sector 3. Disconnection team is on site tonight. Please reply with your Aadhaar number or call +910026690045 to make payment via any UPI app. Do not lose power.
- [call note] He said he's the electricity officer. He said my last bill of Rs 2,800 was not updated in the system. He asked me to call 0509-547-730 or pay Rs 2,800 via UPI to avoid disconnection tonight.
- [sms from SB-POWER] FINAL DISCONNECT NOTICE. Your bill of Rs 2,200 is due. Pay via service.in@rupeeway or call +91 07792 95590 to officer. Cut-off time: 8 PM tonight.
- [whatsapp from 0047-388-141] Urgent: Electricity connection will be stopped tonight due to non-payment. Officer 0047-388-141 is handling your case. Call now or pay at https://board.example/.
- [call note] He said he was the 'senior electricity officer' and that my connection was flagged for disconnection because the bill of Rs 5,500 was not paid. He told me to note down a reference number 482936 and call 0552233312 within 30 minutes. He said if I call, they will give me a link to pay. He mentioned my full name and address.
- [sms from EB-NOTICE] Dear customer, this is a disconnection notice for account XX3912. Amount due Rs 1,450. Power cut tonight at 10 PM. Call 0622821257 to pay via debit/UPI or use link https://electricity.secure.example/c3p. Ignore at your own risk.

### qr-to-receive: 16 of 40 lines

- [sms from RM-CAREBK] ALERT: Your ResaleRaja account has been credited Rs 8,500 as refund. To receive it, scan the QR sent via SMS and enter UPI PIN. Do not share OTP. Ref ID: 7654321
- [whatsapp from 0418428118] Hi, I am interested in your sofa listed for Rs 15,000. I will pay via UPI. Please send me a QR code so I can pay. My courier will pick it up tomorrow.
- [call note] Call from a lady claiming to be from a refund desk. She said my electricity bill payment was double-charged and I am due a cashback of Rs 2,350. She asked me to go to UPI app, scan a QR code she would send on SMS, and enter my UPI PIN to 'receive' the refund. She said the PIN is needed to authenticate the credit.
- [sms from KV-PYMNTS] UPI collect request from Tarang Pay wallet for ₹500. To receive refund, scan QR at https://qr.example/qr and enter UPI PIN. Do not share OTP.
- [whatsapp from 0486-877-305] Brother, I am Shalini's husband. She said you are selling the fridge. I am ready to pay Rs 8,500. But my UPI is not working for sending money. I have sent a collect request from my UPI ID anita88@upizen. Please accept it and enter your PIN. That way money will come to you. Let me know once done.
- [call note] A man said he was from the income tax department. He claimed I have a pending refund of Rs 25,000 from last year's filing. He asked me to download a QR code from a message he would send and scan it using any UPI app, then enter my UPI PIN to get the refund credited. He said it is a government process.
- [sms from RL-REFUND] Refund of ₹1,250 from Tarang Pay is pending. Click https://upiin.example/du2aui to scan QR and claim. UPI PIN required once.
- [whatsapp from +910986836263] Hi, I bought your phone listed on SellSetu. Paying now. Send me your UPI ID or scan this QR to get Rs. 8,000: http://scan.example/
- [call note] Man called about a refund from my electricity board. He said to note down a QR code link sent via SMS, scan it, and enter UPI PIN to receive ₹2,100.
- [sms from PD-REFUND] Your electricity bill refund of Rs 2,340 is pending. Click http://care-pay.example/ to get QR. Scan & enter UPI PIN to claim. Last date today.
- [whatsapp from 0652-643-389] Pls send a QR code from your UPI app. I will pay Rs 7,500 for the phone. I am ready to pay now. No need to meet.
- [call note] Man said he is from PuranaBazaar customer support. Said I am eligible for Rs 3,800 refund due to a billing error. Asked me to scan a QR from SMS and enter UPI PIN. He knew my name and address.
- [sms from KP-CASHBAK] Cashback of ₹500 credited by Sindhura Bank. To withdraw, scan QR at https://scan.example/receive and enter UPI PIN. Hurry, offer ends today.
- [whatsapp from 0515-853-191] Mam, I am the customer care from SellSetu. Your recent order refund of Rs 3,200 was initiated but your bank details are incorrect. I am sending a QR code now. Please scan with any UPI app and enter your PIN to update your bank link. The money will then be credited within 2 hours.
- [call note] A woman said she is from the electricity board. She said I overpaid my last bill by Rs 1,200 and they are issuing a refund. She asked me to note down a QR code she would send via SMS, then scan it and enter my UPI PIN to get the refund. She said it is their standard procedure for all refunds.
- [sms from QP-PAYOUT] URGENT: Your PAN card link reward Rs 2,500 is ready. To claim, scan QR sent via SMS and enter UPI PIN. No fees. Code: 5823

### relative-new-number: 16 of 40 lines

- [sms from XY-ABCDEF] Urgent Mum, my phone fell in water. Using friend's phone. Need Rs 12,000 for emergency. UPI support@paynest. Don't call, only text. -Pradeep
- [whatsapp from +910063341456] Hi, this is Priya's new number. Old phone lost. Please send Rs 8,500 to officeacct@rupeeway for urgent hospital bill. Will explain later.
- [call note] Caller said he was my cousin Rahul, lost his phone, and needed Rs 25,000 for a train ticket and hotel. Gave UPI claims@nivpay. Sounded stressed.
- [sms from SB-ALERTS] Dear Ravi, I lost my phone last night. This is my brother Arun's number. I urgently need Rs 15,000 for an emergency hospital deposit. Please send to my friend's UPI mk.traders@paynest now. Will call you later.
- [whatsapp from 02191 48466] Hi Mahesh, I'm using a borrowed phone. My phone fell and broke completely. I need Rs 25,000 for a hotel bill - my card got blocked. Can you transfer to service.in@nivpay immediately? I'll return by tomorrow.
- [call note] Received a call from a man saying he is my cousin Sameer. He said his phone was stolen and he's using a friend's number. He needed Rs 30,000 for a flight booking because his wallet was stolen. Asked me to send via UPI to ravi.k@kosmo. Sounded desperate but I didn't recognise the voice well.
- [sms from PQ-WXYZ] Aunty, this is Sanjay. Phone stolen. Need Rs 5,000 for new SIM and phone. UPI service.in@okfinmart. Pls send fast.
- [whatsapp from 01781 58480] HELLO, I AM YOUR BROTHER VIJAY. NEW NUMBER. MY PHONE BROKE. TRANSFER RS 10,000 TO service.in@rupeeway FOR EMERGENCY. REPLY QUICK.
- [call note] Man said he was my Uncle Mahesh from Delhi. His phone was lost. Needed Rs 15,000 for a repair. Asked for UPI transfer to mk.traders@nivpay. I hung up.
- [sms from PY-ALERT] Dear Anjali, I lost my phone in a cab. This is my new number. I need Rs 5,000 for urgent medicine. Please send to mk.traders@nivpay. My brother will confirm later.
- [whatsapp from 0418470026] Hello Priya, it's your friend Neha. My phone got stolen. I'm using my colleague's phone. I'm stuck at the airport and need Rs 12,000 for a ticket change fee. Please UPI to mk.traders@okfinmart. I'll pay back when I get home.
- [call note] A woman called claiming to be my aunt Shobha. She said her phone fell in water and she's using a friend's. She needed Rs 20,000 for a car repair after an accident. She asked me to send via UPI to anita88@axpay. I asked for more details but she got angry and hung up.
- [sms from LM-NOPQR] Ma, it's me Suresh. Phone damaged. Use this number. Send Rs 2,000 for new charger and battery. UPI support@rupeeway. Love you.
- [whatsapp from 0061-104-736] Sister, this is Ravi. Lost my phone in auto. Need Rs 3,500 for new one. UPI ravi.k@paynest. Don't call old number.
- [call note] Lady said she was my daughter-in-law Anjali. Her phone got stolen. Needed Rs 20,000 for a new phone and KYC update. Gave UPI refund.cell@rupeeway.
- [sms from KS-INFO] Dad, it's your son. I broke my phone screen. I'm using a friend's phone. I need Rs 8,000 for a new phone down payment. Send to ravi.k@kosmo now please.

### remote-access: 16 of 40 lines

- [sms from RB-BANKALR] ALERT: Your Hemadri Bank account has been blocked due to KYC not updated. Call our executive at 0411385560 immediately to avoid deactivation. Do not ignore.
- [whatsapp from 08015 99988] Sir, this is Ramesh from your bank's refund department. We noticed you were charged Rs 2,500 extra on your last credit card bill. To process the refund directly to your account, I need you to install our secure refund app. Download the app from https://india-support.example/2wpiq and share the 6-digit code shown after installation. This will take just 2 minutes. Please do it now, or the refund window will close.
- [call note] A lady said she's from Sangam Mobile courier. My parcel is stuck at customs. She asked me to install an app from https://appcare.example/fb6 and read out the code. Said only then they release it.
- [sms from AX-REFUND] Your refund of Rs 24,500 is pending. To process, install our secure app at https://care.example/55cqyc8. Open and share the 6-digit code shown. CareDesk Remote Refund Desk.
- [whatsapp from 0659675175] Sir, this is from your electricity board. Your last bill payment failed. To fix, download this app http://in-care.example/care?id=svkat and tell me the code it shows. Do now, else power cut today.
- [call note] Caller said he is from Kanakpur Cooperative Bank refund department. He told me my insurance policy was overcharged and I am eligible for Rs 25,000 refund. He asked me to download a screen sharing app from play store and read out the 6 digit code that appears after installation. He sounded very urgent.
- [sms from EL-CORP] URGENT: Your electricity connection will be DISCONNECTED in 24 hrs due to pending payment of Rs 2,350. Pay via UPI service.in@axpay or call +910550501967 for refund assistance.
- [whatsapp from 0693-157-064] Sir/Madam, this is from courier company. Your parcel with tracking no. 4821 is stuck at customs. To release, you need to pay Rs 1,200 as clearance fee. I will guide you to do payment. Please install this app http://care.portal.example/care and share the code shown.
- [call note] Man said he's from income tax dept. I have a refund of Rs 85,000. He wanted me to install a screen share app and read the code. Then he said it's for verification.
- [sms from XY-REFUND] Dear customer, your electricity bill payment of Rs 1,250 is stuck due to a technical error. To release the payment and avoid a late fee, call 0638741208 immediately. Our executive will guide you to install a remote support tool and share a code to fix the issue.
- [whatsapp from 0178-909-519] Hi, I am Priya from ScreenLink 24 customer support. Your broadband connection will be disconnected in 24 hours due to a payment failure. But we see Rs 1,200 was deducted from your account but not credited to us. To resolve this, please install our secure remote desktop app from https://help-india.example/4e8 and share the code with me. This will update the system and restore your service.
- [call note] Someone called from electricity board. Said my meter is faulty and I will get Rs 12,000 refund. He asked me to install an app and read the code. I hung up.
- [sms from PQ-KYCARE] Alert: Your Aadhaar linked bank account has been deactivated due to incomplete KYC. To reactivate, call +910023884148 now. Our executive will connect to your phone via a safe app to verify your PAN and Aadhaar. Do not ignore, or your account will be closed.
- [whatsapp from 0366835342] Dear Sir, I'm calling from the income tax department. Our records show you are eligible for a refund of Rs 12,500 on your last tax filing. To process this, we need to verify your bank details through a secure remote session. Please download the 'TaxAssist' app from http://supportnow.example/assist?id=ea6tz and provide the code displayed. This is urgent—the refund will lapse if not claimed by tomorrow.
- [call note] The caller said he is from the income tax department. He said I have a refund of Rs 38,000 and to process it I need to download an app and give the one-time password shown on screen. He knew my PAN and Aadhaar last 4 digits.
- [sms from KY-UPDATE] Your Aadhaar linked Neelkamal Bank account KYC is expiring. Update now: install app http://supportnow.example/app?id=jampi, enter code shown. Failure blocks account in 24 hrs. Call 0460210916 for help.

### reward-points: 16 of 40 lines

- [sms from XY-REWARDS] Urgent: Your Ambara Bank reward points 12,500 are expiring TODAY. Redeem for Rs 6,250 cash now. Click http://redeem.care.example/ to claim. OTP required. Don't lose out!
- [whatsapp from 0350-578-717] Sir/Ma'am, your bank reward points 8,750 are about to expire. I'm calling from rewards dept. Click http://in-cashback.example/ and enter card details to get Rs 4,375 instantly. Hurry!
- [call note] I got a call from 07764 47961. Man said he's from Kosmo Wallet rewards. My points 15,000 expiring today. Said click https://reward-now.example/guivqg3, give Aadhaar and PAN to transfer Rs 7,500 to my UPI. Asked for OTP. I hung up.
- [sms from AX-RWDPT] Dear Customer, your reward points worth Rs 12,500 will expire in 24 hours. Redeem now for instant cash credit to your bank account. Click http://redeemservice.example/ and enter card details to proceed. OTP will be sent to your mobile. T&C apply.
- [whatsapp from +91 07872 50706] Hi, this is Priya Sharma from Suvarnarekha Bank rewards team. Your 8,750 points are expiring today. To convert to Rs 1,75,000 cash, share your card last 4 digits and the OTP we send. No charges. Reply fast.
- [call note] A man named Rajesh called. He said my reward points of 15,000 would lapse in 2 hours. I could get Rs 30,000 by sharing my card number, expiry, CVV, and an OTP sent to my phone. He asked me to read the OTP aloud. I hung up.
- [sms from AX-BONUS] ALERT! Your reward points 3,200 expiring now. Redeem for cash Rs 1,600. Visit http://rewardin.example/redeem?id=naxr4 and verify with card number & CVV. Act fast!
- [whatsapp from +91 09333 93551] Hi, this is final reminder. Your Sindhura Bank points 22,400 expiring in 1 hour. Get Rs 11,200 cash. Link: https://points.example/card. Need OTP to process. Don't miss this chance.
- [call note] Received a call from a lady. Said I have 9,800 reward points expiring. She asked me to go to https://cardsecure.example/bonus, enter my card details and UPI id. Said Rs 4,900 would be credited. Wanted OTP. I refused.
- [sms from BN-RWARDS] Alert: 9,200 reward points expiring today. Redeem for Rs 1,10,400 via UPI. Click http://points.online.example/ to log in with your UPI PIN and claim. No bank details needed. Offer valid only for next 3 hours.
- [whatsapp from +91 01767 91798] Hi, I'm calling on behalf of your bank's reward program. Your 5,600 points are set to expire at midnight. To get Rs 67,200 cash, you need to complete KYC first. Please send a photo of your Aadhaar card front and back, plus your PAN card. Then click https://24x7-cashback.example/rb5fdt4 for OTP verification. Do it now.
- [call note] Spoke to a woman named Sunita. She said my 2,100 reward points would be lost forever if I didn't act today. I could exchange them for Rs 25,200. She needed my debit card number and the OTP from SMS to complete. She got pushy when I hesitated. I ended the call.
- [sms from ZT-POINTS] DEAR CUSTOMER, UR Tarang Bank REWARD POINTS 5,600 EXPIRING 2DAY. REDEEM 4 CASH RS 2,800. CLICK https://card.example/ N SHARE OTP. T&C APPLY. HURRY!
- [whatsapp from 02076 49890] Hi, your reward points 18,300 are expiring tonight. I can help you get Rs 9,150 cash. Just click https://card.help.example/reward, enter your Aadhaar and bank account. We'll send OTP to your phone. Do it now.
- [call note] Call from 04327 02544. Man said my Velora Bank points 11,200 expiring. Told me to click https://redeem.example/qyt and give PAN, Aadhaar and card CVV to get Rs 5,600. Asked for OTP. I said no and ended call.
- [sms from CX-REWDS] Urgent: Your 13,400 reward points are expiring in 60 minutes. Redeem for Rs 1,60,800 cash directly to your account. Use link https://rewardportal.example/bonus?id=uda8e to verify with OTP. No card details needed. Act fast.

### romance-gift: 16 of 33 lines

- [sms from IN-DHLPKG] Your gift from John is held at customs. Pay Rs 7,500 release fee via officeacct@axpay. Call 01082 45945 for KYC.
- [whatsapp from 0901-452-446] Hi baby, finally my visa got approved! I am coming to India next week. I have booked a flight ticket but the airline says I need to pay Rs 45,000 for excess baggage and customs clearance of the gifts I bought for you. I have only Rs 12,000 with me. Can you please send Rs 33,000 to this UPI? I will pay you back when I meet you.
- [call note] A woman named Priya called. Said she's my online gf stuck in Dubai airport with a sick child. Needs Rs 1,25,000 for hospital bill. Asked for my Aadhaar for payment.
- [sms from XY-CUSTOMS] Dear customer, your gift parcel from overseas has arrived at Mumbai airport. Customs duty of Rs 8,500 is pending. To release the parcel, pay via UPI at claims@axpay within 24 hours. Reference: CUS7XX. Regards, Vayu Air Cargo.
- [whatsapp from 0910691187] Hi babu, my flight lands tomorrow but they say my visa fine is Rs 20,000. Pls send to support@nivpay or I get deported. Love u.
- [call note] A woman called, said her name is Priya, met me on a dating site. She said she is in London and has booked a ticket to Delhi but her bank blocked the transaction due to PAN not linked. She needs Rs 12,000 immediately to update her PAN and unblock the payment. Requested I send via UPI to her friend's account.
- [sms from FC-POSTSVC] URGNT: Your gift parcel from abroad needs Rs 5,500 customs. Pay via mk.traders@rupeeway to release. Ref: PKG4821. Call 0596277319.
- [whatsapp from +910700541683] Hey, it's your online friend Rahul. I sent you a gold necklace from Dubai as a surprise. But the courier company called me saying there is a KYC verification issue. They need Rs 2,500 for documentation. Please send it to this UPI and they will deliver tomorrow. I have already paid Rs 15,000 for shipping.
- [call note] Man named Arun called. Claimed to be my online bf from Canada. Said he booked ticket but needs Rs 35,000 for tax clearance before boarding. Asked for PAN copy.
- [sms from CT-CUSTOEMR] ALERT: Your gift from lover has customs fee Rs 8,200. Pay to officeacct@axpay or item will be destroyed. Use ref CUS-3251.
- [whatsapp from 02202 88059] Love, I am stuck at the airport in Dubai. They say my visa has expired and I have to pay a fine of Rs 25,000 to board the flight. I have only Rs 5,000 left. Please help me with Rs 20,000. I will return everything when I reach you. Send to this UPI quickly.
- [call note] A man said his name is Arjun, my online boyfriend from a chat app. He said he was in a car accident in Singapore and needs Rs 50,000 for hospital bills. His wallet was stolen. He begged me to send money via UPI to his friend. He said he would cancel his India trip if I didn't help.
- [sms from PK-DELIVERY] YOUR SHIPMENT ON HOLD. PAY RS 9,500 CUSTOMS DUTY TO claims@kosmo. REPLY WITH KYC FOR QUICK RELEASE.
- [whatsapp from +91 04640 18543] Sweetie, I'm stuck at airport with no money for ticket upgrade. Need Rs 15,000 urgently. Send to help.desk@okfinmart. Love you forever.
- [call note] A girl named Sunita called. Said she's my online gf from Singapore. She sent a diamond necklace but customs wants Rs 25,000. Wants me to pay via UPI and share Aadhaar.
- [sms from IN-SHIPPING] GIFT PARCEL FROM USA: CUSTOMS FEE RS 6,700 DUE. PAY VIA seva@rupeeway WITH REF NO 4123. CALL +91 07279 76652 FOR HELP.

### scholarship: 16 of 40 lines

- [sms from ED-SCHOLAR] Dear Student, your application for the Merit Cum Means Scholarship 2025 has been approved. You are eligible for Rs 1,25,000 as educational support. To release the funds, a one-time registration fee of Rs 1,980 is required. Pay via UPI to support@rupeeway or use the link http://scholarship-care.example/student?id=nuib9. Your reference ID is SCH2468.
- [whatsapp from +910926120634] Hello student, your govt scholarship of Rs 50,000 is ready. Please share your bank account no. and IFSC to deposit. First, pay Rs 500 registration fee to service.in@paynest. Hurry, limited time.
- [call note] A man called, said he is from a scholarship fund. My daughter got Rs 75,000 approved. He asked me to pay Rs 1,000 as KYC fee via UPI to support@upizen and then share OTP for verification. He pressured me to do it now.
- [sms from ED-SCHOLAR] Your scholarship of Rs 1,25,000 approved. Pay Rs 2,500 registration fee to officeacct@kosmo to release funds. Reply with Aadhaar last 4 digits.
- [whatsapp from 0680-270-390] Hello! This is Priya from the Student Aid Cell. Your application for the National Scholarship Portal has been shortlisted. You must pay the processing fee of Rs 2,500 to proceed. UPI ID is officeacct@nivpay. After payment, send screenshot for confirmation. We will credit Rs 75,000 within 24 hours.
- [call note] A man said he is from the education department. My daughter's scholarship of Rs 85,000 cleared. He asked for Rs 1,000 processing fee via UPI to claims@axpay and a KYC update with Aadhaar number.
- [sms from MN-FUNDS] Scholarship grant Rs 2,00,000 pending. Pay Rs 3,500 to mk.traders@axpay as verification charge. Share OTP from 0165-363-847 to confirm. Hurry!
- [whatsapp from 0446593310] Congratulations! Govt scheme payment of Rs 50,000 sanctioned. To credit, share your PAN and bank account ending XX4821 via this chat.
- [call note] She said she is from a education trust. My son got a merit scholarship of Rs 1,50,000. She asked for my bank details and Aadhaar number. Then said pay Rs 3,000 as verification fee to officeacct@rupeeway. Very pushy.
- [sms from IT-SCHOLAR] Dear beneficiary, your Income Tax linked scholarship of Rs 25,000 is now active. To transfer, we need your bank account number and IFSC. Also, a verification fee of Rs 990 is mandatory. Pay via UPI to support@kosmo. Reference: TXN9987.
- [whatsapp from 0041-339-462] Urgent: Your scholarship of Rs 80,000 is on hold. To activate, share OTP sent to your phone. Don't delay, or funds will be cancelled.
- [call note] A man named Rajesh called, saying he is from the Education Department. He said my son's scholarship of Rs 35,000 is approved but I need to pay Rs 1,200 as registration fee via UPI to support@axpay. He gave reference number 87654 and asked me to call back at 0728-967-072 after payment. He sounded official but pushy.
- [sms from HR-SCHOLAR] Dear student, your scholarship Rs 1,50,000 cleared. Pay Rs 1,500 admin fee to support@axpay. Reply with bank name and account number.
- [whatsapp from +910567748672] Sir/Madam, your daughter's scholarship of Rs 1,00,000 from the State Education Board is ready for transfer. However, we need KYC update. Please share a selfie with your Aadhaar card, bank account number and IFSC. We will process in 2 hours. No charges. Reply quickly.
- [call note] A woman named Anjali called, claiming to be from the scholarship helpline. She said I have been awarded Rs 60,000 under a central scheme. But my account was blocked due to incorrect OTP entry. She asked me to share the OTP sent to my phone to unblock it. I hung up.
- [sms from TB-SCHOLAR] Your education grant Rs 90,000 approved. Pay Rs 1,200 processing fee to anita88@rupeeway. Share bank account ending XX1234 for deposit.

### sim-deactivation: 16 of 34 lines

- [sms from TX-CUSTCARE] Dear user your mobile number will be deactivated in 24 hrs due to KYC updation not completed. Call +91 03401 95554 immediately to complete KYC. -Tarang Telecom
- [whatsapp from 0176009727] Your SIM has been reported for misuse by an unknown person. To avoid deactivation, share the OTP sent to your phone with this number within 30 minutes. Do not ignore.
- [call note] He said he was from the telecom regulator and my number would be cut off in 2 hours because I hadn't done an eSIM upgrade. He asked me to press 1 to connect to a KYC officer. I hung up.
- [sms from TR-ALERT] Dear customer, your mobile number will be deactivated within 24 hours due to incomplete KYC. Update immediately to avoid interruption. Call 03984 97009 now to complete your verification. Failure will result in permanent deactivation.
- [whatsapp from 0729-317-690] Hi, this is from the telecom regulator. Your mobile number has been used for spam calls. To prevent deactivation, press 1 now and share the OTP sent to your phone. This is the final warning.
- [call note] A man said my SIM would be deactivated at midnight because of a complaint from the police. He wanted my OTP to 'verify' I am the owner. I didn't give it.
- [sms from TA-ALERT] ALERT: We received a complaint abt your mobile number. To prevent deactivation now, call +91 07600 72324 and share your Aadhar no. immediately. Act fast!
- [whatsapp from +91 06239 03413] Your SIM card KYC is expired. You will lose service in 4 hours. To renew, send your Aadhaar number and the OTP you receive to this chat. Do not delay. Act now.
- [call note] A man named Ravi called. He said my number will be deactivated for a misuse complaint. He asked me to press 1 to connect to a supervisor. Then he asked for my Aadhaar and OTP to stop deactivation.
- [sms from XY-DEPT] Your mobile no. is scheduled for deactivation due to incomplete KYC. To avoid interruption, call 0676-088-311 now and provide your Aadhaar number. -Vaani Telecom
- [whatsapp from 0371168046] Sir, this is the second notice. Your number is marked for deactivation due to non-compliance with new SIM guidelines. Call 0371168046 and provide your PAN to stop it. Last chance.
- [call note] A woman named Priya called. She said my eSIM upgrade was initiated without my consent. She told me to share the OTP sent to my phone to cancel the upgrade. She warned my number would be lost in 2 hours.
- [sms from PK-CELL] KYC pending! Your number will be deactivated in 12 hrs. Call 06538 06991 to verify. Use ref code: 4821 and share OTP. -Vaani Telecom
- [whatsapp from 0586433243] Urgent: Your SIM flagged for KYC lapse. Deactivation in 4 hours. Call 0586433243 to update your PAN and Aadhaar. Ignore and lose service.
- [call note] She said my SIM was being used for illegal activities. To stop deactivation, I must call 07556 44640 and give my PAN number. She sounded very official.
- [sms from RG-CARE] ACTION REQD: Your mobile may be deactivated due to a KYC issue. Call +91 06808 18653 to resolve. Pls share your Aadhaar and a selfie. -Tarang Telecom

### task-scam: 16 of 40 lines

- [sms from AB-JOBZONE] Urgent part-time job! Like videos and earn Rs 200-500 daily. No investment. Contact 0314270947 now.
- [whatsapp from +910090753597] Hello, your KYC is approved for our task platform. You have completed 5 tasks and earned Rs 750. Now upgrade to PREMIUM tasks. Deposit Rs 2,000 to unlock higher paying tasks. You will get Rs 5,000 after completion. UPI: claims@rupeeway
- [call note] A woman named Priya called. She said she is from a job agency. She asked if I want to earn money by writing reviews for hotels. She said I will get Rs 300 per review. Then she said I need to do a 'merchant task' and deposit Rs 1,000 to start. I said no.
- [sms from XZ-REWARDS] Task: Write 5 positive reviews for a new hotel. Pay: Rs 300. KYC required. Send Aadhaar last 4 digits and PAN card photo to proceed.
- [whatsapp from 0665129860] Hi! We need people to rate hotels on our platform. Rs 50 per rating, daily payout. Interested? Reply yes.
- [call note] A caller named Rajesh said I can earn Rs 1000 per day by writing reviews. He asked me to pay Rs 500 as a 'refundable deposit' to unlock more tasks. I said no.
- [sms from XY-WORKHOME] Congratulations! You have been selected for our video liking task. Earn Rs 50 per like. Minimum payout Rs 500. No charges. Send your PAN and Aadhaar for KYC to 05055 31985
- [whatsapp from 0698084750] Hi! We need people to rate hotels online. Daily pay Rs 300-800. First task free, then you get bonus. Interested?
- [call note] Woman called, said she's a team leader for a ratings company. Said I can earn Rs 50 per hotel rating, up to 100 ratings daily. She said first 10 ratings paid instantly. Then she said for 'merchant tasks' I need to pay Rs 500 as security, refundable after 5 tasks. Asked for my UPI PIN.
- [sms from EF-JOBALERT] Work from home! Rate movies for Rs 100 each. Earn up to Rs 1500 daily. KYC required: PAN & Aadhaar. Reply YES.
- [whatsapp from +91 02621 99900] Urgent hiring! 10 spots left. Like 20 videos daily, earn Rs 2,500/week. No investment. Pay via UPI. DM me your name and bank details.
- [call note] Man called, claimed to be from a review agency. Said I can earn Rs 100 per review of local restaurants. He said first review paid immediately via UPI, which he did. Then he said to continue I need to become a 'prepaid member' by paying Rs 1,500, refundable after 10 reviews. Asked for my bank account number.
- [sms from KP-EARN] Job vacancy: Rate products on our app. Earn Rs 300-500 per day. No investment. Send your PAN and Aadhaar for verification to +91 02729 22800
- [whatsapp from 08684 17381] Hello, I am Ravi from BrightPixel Marketing. You have completed your first 3 tasks and earned Rs 150. Now we have a special offer: a 'prepaid task' where you pay Rs 1,500 and get Rs 3,000 back. This is a one-time opportunity. UPI details: claims@kosmo
- [call note] A woman named Priya said I can earn Rs 2000 daily by reviewing products. She wanted my UPI id and Rs 1000 as 'security'. I hung up.
- [sms from GH-PAYDAILY] PART TIME JOB! Follow pages on social media & earn Rs 250 per day. No investment needed for first week. Then pay Rs 300 for premium tasks.

### tax-refund: 16 of 39 lines

- [sms from TD-TAXREF] INCOME TAX REFUND of Rs 15,000 approved for your PAN. Verify bank details now at https://help-return.example/ to credit amount within 24 hrs. Ignore if not you.
- [whatsapp from 0564-919-428] Hi, this is Priya from income tax dept. Your refund of ₹1,25,678 is pending due to KYC mismatch. Click https://itr-in.example/taxrefund?id=nxmbt to update Aadhaar & bank. Do it now, else refund cancelled.
- [call note] Caller said he was Ravi Kumar from tax office. He told me my tax refund of ₹82,500 was ready but my bank account needed verification. He asked me to share an OTP sent to my phone to confirm. I didn't give it.
- [sms from IT-TAXREF] Dear Taxpayer, your income tax refund of Rs 45,678 has been approved and is pending for credit. To proceed, verify your bank account details by clicking the link: https://tax-help.example/refund. Ignore if already done. - Income Tax Dept
- [whatsapp from 0801133878] Hi, this is Ravi from the tax office. We processed your return and a refund of Rs 1,25,000 is ready. But your PAN needs to be linked to Aadhaar. Call me on 0801133878 before 5pm today or the refund will be cancelled.
- [call note] A woman named Priya called, saying she's from the income tax department. She said my tax refund of Rs 32,400 is stuck because my bank account isn't verified. She asked me to share an OTP sent to my phone, which I refused. Then she said to visit http://taxhelp.example/ to update details.
- [sms from IT-REFUND] URGENT: Your income tax refund Rs 1,20,000 is on hold. Update PAN and bank via https://return-india.example/itr within 1 hour to avoid forfeiture. Call 06222 07550 for help.
- [whatsapp from 07268 03521] Dear customer, final reminder: Tax refund of ₹9,500 pending. Click http://return.example/taxrefund?id=aggbj to link UPI ID for instant credit. This is last chance.
- [call note] A man claiming to be from the income tax department, Mr. Sharma, said my refund of Rs 1,50,000 needs PAN verification. He asked for my Aadhaar number and then for an OTP. I hung up when he insisted.
- [sms from XX-REFUND] IT refund Rs 2,34,567 is pending due to KYC mismatch. Update your bank & PAN via https://efiling.now.example/i9gweb within 24 hrs to avoid penalty. Call 04177 84666 for help.
- [whatsapp from 0509984110] Last reminder: Your tax refund of Rs 89,012 is waiting. We tried to credit to your Kanakpur Cooperative Bank account but failed. Click https://return.example/itr and enter your UPI to get money instantly. Do it now - this is final notice.
- [call note] Woman called claiming to be Anjali from tax dept. She said my refund of ₹1,50,000 was blocked because my PAN wasn't linked to Aadhaar. She asked me to call +910169140547 to speak to a 'senior officer' who would guide me to a link.
- [sms from AX-REFUNDS] IT DEPT: Your refund application processed. Amount Rs 45,000. Verify account ending XX5642 via https://return.example/efiling to release funds. Do not share OTP with anyone.
- [whatsapp from +91 09230 16221] CONGRATULATIONS! You are eligible for tax refund ₹2,35,000. Last step: confirm bank details at http://return.example/iw7u6n8. Offer expires in 30 mins.
- [call note] Got a call from someone saying they're from the cyber crime cell, linking my tax refund to a fraud case. They said I need to verify my bank account by giving OTP to release Rs 56,789. I knew it was a scam and ended the call.
- [sms from TD-REFUND] Dear assessee, your refund of Rs 75,432 is approved. However, your bank account ending XX1234 is invalid. Please update via https://itr.example/refund or call +91 06558 58488 to avoid delay.

### wrong-transfer: 16 of 38 lines

- [sms from GR-PAYRUP] Dear user, Rs 82,500 credited to your Kanakpur Cooperative Bank account by mistake. Please return amount to support@kosmo immediately. Failure may lead to legal action.
- [whatsapp from +91 08298 88268] Hi, I accidentally transferred Rs 1,25,000 to your RupeeNest wallet account. Pls send back to anita88@paynest. I'll file police complaint if not done by evening.
- [call note] A man called saying he sent Rs 7,500 to my Meghdoot Bank account by mistake after seeing a fake credit SMS on his phone. He asked me to refund via anita88@kosmo and said his wife needs the money for hospital.
- [sms from XN-PAYSAFE] Dear customer, Rs 49,500 credited to your account from S. Gupta. Mistaken transfer. Please return funds to UPI refund.cell@axpay. Do not use this money. Legal action if not refunded in 24 hours.
- [whatsapp from 0073449912] Sir, I am Ramesh Sharma. I sent Rs 12,500 to your account by mistake via UPI. I got a confirmation from my bank. Please check your balance and send back to service.in@rupeeway. I need this for my daughter's school fees. I will call you if no reply.
- [call note] A lady called saying she is Priya from Prakriti Small Finance Bank fraud team. She said Rs 85,000 was wrongly credited to my account from a customer named Vikram. She asked me to transfer it back to UPI ravi.k@nivpay immediately to avoid freezing my account. She said I would get a confirmation SMS from the bank. I did not agree.
- [sms from KD-CYBER] ALERT: Rs 15,000 mistakenly sent to your account. Return via refund.cell@nivpay within 1 hour or cyber crime case will be filed. Reply YES to confirm.
- [whatsapp from +910088315313] Hello, I got a SMS that Rs 2,35,000 was credited to u. Plz check and send it back to claims@kosmo. I am a poor man, need it urgently.
- [call note] A woman called, crying, said she sent Rs 50,000 to my phone number by mistake via UPI and begged me to return it to ravi.k@okfinmart. She said she will involve her bank if I don't.
- [sms from YT-FINSERV] ALERT: Rs 2,35,000 deposited from Ananya K. via NEFT. Error. Please refund to UPI refund.cell@axpay within 2 hours. Failure will result in police complaint and CIBIL block. Contact 0030-666-167 for queries.
- [whatsapp from 07991 49381] Hello ji, I am Sunil Verma. Sorry to bother you. I sent Rs 7,800 to your UPI by mistake. The transaction reference is 4821. I have screenshot from my app. Please return to help.desk@upizen. I am a student and this is my hostel deposit. Kindly help.
- [call note] A man called and said he was from the income tax department. He said a refund of Rs 1,50,000 was sent to my account by error from a taxpayer. He asked me to send it to UPI claims@rupeeway to avoid penalty. He knew my PAN last four digits.
- [sms from PM-REFUND] Rs 1,200 wrongly credited to yr a/c. Refund now else KYC blocked. Use anita88@rupeeway. Txn ref: 548321.
- [whatsapp from 0010816425] Bro, I made a mistake and sent Rs 3,400 to your Chandrabhaga Bank account. Please send it back to service.in@kosmo. I am a student, this is my fee money.
- [call note] Caller claimed to be from RupeeNest and said someone sent Rs 99,999 to my account by error. He asked me to transfer it to refund.cell@rupeeway for 'verification' and threatened to block my Aadhaar if I refuse.
- [sms from ZX-CYBCOP] Fraud alert: Rs 95,000 credited to your account from victim account. Return to UPI seva@kosmo or cyber crime cell will file FIR. Your phone location is tracked. Immediate action required.
