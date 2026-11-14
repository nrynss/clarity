# Probe: write two Clarity families

This is a probe of the definitions pipeline. From the evidence below, write **exactly two families**, with exactly these ids: `courier-fee` and `kyc-block`. The T2.2 rules in brief:

- English only. Give every field of the response schema, using `[]` for an empty list, and no other field. Write detection signatures and the warning, never a complete scam message.
- `id`: kebab-case, no underscores, no counters. `impersonates`: a generic category (`courier`, `bank`), never a brand, company or agency name or acronym.
- `phrases`: lowercase plain English the scammer actually uses, 3 to 80 characters each, at most 12, prefer two to five words. `regex`: Rust `regex` syntax, at most 4, each at most 300 characters, every alternative needs a required literal, bound every gap (`[^.]{0,40}`, not `.*`); the phone matches text lowercased with single spaces, and reads a digit between two letters as a letter (`acc0unt` becomes `account`), so match digits only as their own tokens (`rs\.? ?[0-9][0-9,]*`).
- `sender_patterns`: at most 3, usually empty; a header's shape is no evidence. `min_hits`: 1 to 6, default 2. `severity`: `high` only for unmistakable patterns, `medium` otherwise, `low` when genuine messages share the words.
- Hygiene, everywhere: no brand or agency name; no literal number of 5 or more digits (use `[0-9]{6}`); no e-mail; no URL outside `.example`; no line break or tab; no `|` in id, impersonates, name or explanation.
- Never copy an organisation, person, number, link, UPI handle or sender header from the evidence into a pattern; generalise from the wording around it.
- Precision over recall: genuine banks and couriers also write "KYC", "blocked", "delivery" and fees with due dates. Bind the ask to the pretext ("pay the redelivery fee", "share aadhaar and pan to unblock"), so no genuine notice would match. The projected line (`id | name | impersonates | asks | explanation`) should be about 160 characters; the explanation about 80.

Answer with `{"families": [...]}` containing exactly the two families and nothing else.

## Evidence

A sample of Clarity's synthetic corpus (English, set in India; every name, number and link is invented). `call note` lines are the receiver's own note of what a caller said.

### courier-fee

- [sms from XY-DELPOST] Parcel from Doorstep Dak pending delivery. Your address is incomplete. Update now at https://service-parcel.example/parcel?id=7i869 to pay Rs 45 redelivery fee via UPI mk.traders@kosmo. Ignore and parcel returns.
- [whatsapp from +91 09959 44528] Hello, this is from the courier service. Your parcel with tracking ending 4821 is on hold for weight verification. A handling fee of Rs. 250 is needed. Kindly send via officeacct@okfinmart now, or it will be sent back.
- [call note] Man called saying he is from courier company. Said my parcel from my sister is stuck because KYC not done. Asked me to pay Rs 200 via UPI seva@axpay for address update. Told me to do it now or parcel will be sent back.

### kyc-block

- [sms from AX-KYCREQ] ALERT: Your Sindhura Bank account will be BLOCKED in 24 hrs if KYC not updated. Click https://ekyc.example/verify?id=ref6s to verify PAN & Aadhaar. Ignore at your own risk.
- [whatsapp from 0782517484] Hi, this is from your bank's KYC team. Your account XX7890 will be frozen today. Share your Aadhaar no and PAN card photo here. Do it fast.
- [call note] A man said he is from the bank's security dept. Told me my account would be suspended unless I updated KYC over the phone. Asked for my PAN number and Aadhaar OTP. I said no.
