#!/usr/bin/env python3
"""Tests for the brand filter, the text helpers and the API call of
tools/generate/generate.py.

Run with the standard library only, from the repository root:

    python3 -I tools/generate/test_generate.py

The brand rules are a mirror of core/src/brands.rs (near-miss, escape
readings, digit fold), whose lists are read from that file, and the corpus
test core/tests/corpus.rs stays the authority that rejects anything the
filter lets through. These tests pin the mirror's side of that agreement:
a misspelling is caught, an exception word is not, a path with a backslash
is caught, and the ordinary words that stay flagged are caught.

The call tests use a stub in place of urllib.request.urlopen: no network
request is made and no real key is used.
"""
from __future__ import annotations

import argparse
import contextlib
import http.client
import importlib.util
import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent

sys.dont_write_bytecode = True  # keep the worktree free of __pycache__
_spec = importlib.util.spec_from_file_location("clarity_generate", HERE / "generate.py")
gen = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(gen)


class NormalizeTests(unittest.TestCase):
    """normalize mirrors clarity_core::normalize, digit fold included."""

    def test_lowercases_and_collapses_whitespace(self) -> None:
        self.assertEqual(gen.normalize("  Your  ACCOUNT\n\tis blocked "), "your account is blocked")

    def test_reads_digits_inside_words_as_letters(self) -> None:
        self.assertEqual(gen.normalize("acc0unt"), "account")
        self.assertEqual(gen.normalize("BL0CKED"), "blocked")
        self.assertEqual(gen.normalize("t0day"), "today")
        self.assertEqual(gen.normalize("cred1ted"), "credited")
        self.assertEqual(gen.normalize("s3curity"), "security")
        self.assertEqual(gen.normalize("ax1s"), "axis")

    def test_one_between_letters_keeps_the_i_reading(self) -> None:
        self.assertEqual(gen.normalize("detai1s"), "detaiis")

    def test_real_digits_are_never_rewritten(self) -> None:
        self.assertEqual(gen.normalize("Rs 3,250"), "rs 3,250")
        self.assertEqual(gen.normalize("482913 is your OTP"), "482913 is your otp")
        self.assertEqual(gen.normalize("A/c XX4521"), "a/c xx4521")
        self.assertEqual(gen.normalize("2nd floor"), "2nd floor")


class StripEscapesTests(unittest.TestCase):
    """strip_escapes mirrors brands::strip_escapes."""

    def test_a_letter_escape_is_read_as_a_space(self) -> None:
        self.assertEqual(gen.strip_escapes("\\bsebi"), " sebi")
        self.assertEqual(gen.strip_escapes("C:\\sbi\\kyc.exe"), "C: bi yc.exe")

    def test_an_escaped_backslash_starts_no_escape(self) -> None:
        self.assertEqual(gen.strip_escapes("a\\bb\\\\c"), "a b\\\\c")
        self.assertEqual(gen.strip_escapes("\\\\bapply"), "\\\\bapply")

    def test_text_without_escapes_is_unchanged(self) -> None:
        self.assertEqual(gen.strip_escapes("your bank account"), "your bank account")


class OneEditTests(unittest.TestCase):
    """one_edit mirrors brands::one_edit: the length decides the edit."""

    def test_short_marks_take_insertions_only(self) -> None:
        self.assertTrue(gen.one_edit("cisf", "cisef"))
        self.assertTrue(gen.one_edit("sebi", "bsebi"))
        self.assertTrue(gen.one_edit("cisf", "cisfs"))
        self.assertFalse(gen.one_edit("cisf", "csf"))
        self.assertFalse(gen.one_edit("cisf", "cicf"))
        self.assertFalse(gen.one_edit("cisf", "icsf"))

    def test_long_marks_take_all_four_edits(self) -> None:
        self.assertTrue(gen.one_edit("paytm", "paytym"))  # insertion
        self.assertTrue(gen.one_edit("paytm", "patm"))  # deletion
        self.assertTrue(gen.one_edit("paytm", "paydm"))  # substitution
        self.assertTrue(gen.one_edit("paytm", "pyatm"))  # adjacent swap
        self.assertFalse(gen.one_edit("paytm", "paytm"))  # equal: exact's job
        self.assertFalse(gen.one_edit("paytm", "ptyam"))  # two edits
        self.assertFalse(gen.one_edit("paytm", "cif"))


class BrandFindTests(unittest.TestCase):
    """brand_find mirrors brands::find on the same lists, read from brands.rs."""

    def setUp(self) -> None:
        self.hyg = gen.Hygiene()

    def test_exact_marks_are_reported_as_matched(self) -> None:
        self.assertEqual(self.hyg.brand_find("Your SBI account"), "sbi")
        self.assertEqual(self.hyg.brand_find("cisf recruitment fee"), "cisf")
        self.assertEqual(self.hyg.brand_find("zomato order"), "zomato")

    def test_a_misspelling_one_edit_from_a_fuzzy_mark_is_caught(self) -> None:
        self.assertEqual(self.hyg.brand_find("cisef personnel buying"), "cisef (near cisf)")
        self.assertEqual(self.hyg.brand_find("paytym wallet"), "paytym (near paytm)")
        self.assertEqual(self.hyg.brand_find("paypall"), "paypall (near paypal)")
        self.assertEqual(self.hyg.brand_find("kotok"), "kotok (near kotak)")
        self.assertEqual(self.hyg.brand_find("C1SEF personnel"), "cisef (near cisf)")

    def test_an_exception_word_is_not_flagged(self) -> None:
        self.assertIsNone(self.hyg.brand_find("tomato"))
        self.assertIsNone(self.hyg.brand_find("tomato soup"))
        self.assertIsNone(self.hyg.brand_find("the papal visit"))
        self.assertIsNone(self.hyg.brand_find("payal filed the complaint"))
        self.assertIsNone(self.hyg.brand_find("jaypal filed the complaint"))
        self.assertIsNone(self.hyg.brand_find("a train to kota"))
        self.assertIsNone(self.hyg.brand_find("PAPAL"))
        self.assertIsNone(self.hyg.brand_find("Kota"))
        self.assertIsNone(self.hyg.brand_find("k0ta"))

    def test_ordinary_words_that_stay_flagged_are_caught(self) -> None:
        self.assertEqual(self.hyg.brand_find("phoneme"), "phoneme (near phonepe)")
        self.assertEqual(self.hyg.brand_find("besom"), "besom (near bescom)")
        self.assertEqual(self.hyg.brand_find("twiggy"), "twiggy (near swiggy)")
        self.assertEqual(self.hyg.brand_find("udai"), "udai (near uidai)")
        self.assertEqual(self.hyg.brand_find("sebin"), "sebin (near sebi)")

    def test_ordinary_words_are_not_flagged(self) -> None:
        for text in [
            "your bank account", "a parcel from canada", "delivery is pending",
            "apply for the loan", "a new phone", "send an email", "a wise choice",
            "airtelling", "a public notice", "cis gender", "csf sample",
        ]:
            self.assertIsNone(self.hyg.brand_find(text), text)

    def test_a_word_with_a_glued_combining_mark_is_one_non_ascii_token(self) -> None:
        # The near-miss pass splits into words on non-alphanumerics, and the
        # regex-crate alphabetics include combining marks: "sebiiि" is one
        # non-ASCII word and is skipped, not the near-miss "sebii".
        self.assertIsNone(self.hyg.brand_find("sebiiि"))
        self.assertIsNone(self.hyg.brand_find("paytmiि"))
        self.assertEqual(self.hyg.brand_find("sebii"), "sebii (near sebi)")

    def test_a_path_with_a_backslash_is_caught(self) -> None:
        self.assertEqual(self.hyg.brand_find("C:\\sbi\\kyc.exe"), "sbi")
        self.assertEqual(self.hyg.brand_find("C:\\paytm\\kyc.exe"), "paytm")
        self.assertEqual(self.hyg.brand_find("C:\\paytym\\kyc.exe"), "paytym (near paytm)")
        self.assertEqual(self.hyg.brand_find("pay \\kotak bank today"), "kotak")

    def test_a_regex_escape_does_not_hide_a_mark(self) -> None:
        self.assertEqual(self.hyg.brand_find("\\bsebi"), "sebi")
        self.assertEqual(self.hyg.brand_find("\\brbi\\b"), "rbi")
        self.assertEqual(self.hyg.brand_find("\\bcisef"), "cisef (near cisf)")

    def test_an_exact_mark_is_reported_ahead_of_a_near_miss_word(self) -> None:
        self.assertEqual(self.hyg.brand_find("cisef and paytm"), "paytm")
        self.assertEqual(self.hyg.brand_find("cisef sbi"), "sbi")
        self.assertEqual(self.hyg.brand_find("C:\\sbi\\kyc.exe cisef"), "sbi")
        self.assertEqual(self.hyg.brand_find("\\bcity union bank"), "union bank")

    def test_the_empty_string_is_clean(self) -> None:
        self.assertIsNone(self.hyg.brand_find(""))

    def test_a_no_character_next_to_a_mark_is_not_a_word_character(self) -> None:
        # The regex crate's \w is Alphabetic, Nd, Pc and the join controls: a
        # character of category No (superscripts, vulgar fractions, circled
        # numerals) is not a word character, so core's \b falls before and
        # after a mark beside one. Roman numerals (Nl) are Alphabetic and do
        # end no word. Mirrored by is_word_char.
        self.assertEqual(self.hyg.brand_find("sbi\u00b2"), "sbi")
        self.assertEqual(self.hyg.brand_find("rbi\u00b3"), "rbi")
        self.assertEqual(self.hyg.brand_find("\u00b2sbi"), "sbi")
        self.assertEqual(self.hyg.brand_find("paytm\u00b2s"), "paytm")
        self.assertEqual(self.hyg.brand_find("kotak\u00b2"), "kotak")
        self.assertIsNone(self.hyg.brand_find("sbi\u2163"))

    def test_a_surviving_non_alphabetic_mark_glued_to_a_word_is_a_known_difference(self) -> None:
        # core's near-miss split (char::is_alphanumeric) separates a combining
        # mark that survives NFC and is not itself alphabetic (Other_Alphabetic)
        # from the word: "irada" + U+035C is the near-miss "irada (near irda)"
        # there, and "irdax" + U+035C is "irdax (near irda)". The mirror keeps
        # every surviving mark inside the word and passes both, because
        # Python's unicodedata cannot see which marks are alphabetic and the
        # property table is not copied into this stdlib-only script. The
        # difference is stated in tools/generate/README.md; core/tests/corpus.rs
        # is the authority and fails the gate on a line the filter lets
        # through. No committed corpus line, sender, test-set text or benign
        # line holds the shape. Marks that are alphabetic stay inside the word
        # on both sides (irdax + a Devanagari aa matra).
        self.assertIsNone(self.hyg.brand_find("irada\u035c"))
        self.assertIsNone(self.hyg.brand_find("irdax\u035c"))
        self.assertIsNone(self.hyg.brand_find("irdax\u093e"))

    def test_indic_marks_ending_in_a_combining_mark_are_matched_whole_word(self) -> None:
        # Python's \b is no boundary between a combining mark and anything
        # (a Devanagari vowel sign is not alphanumeric to it), so फोनपे would
        # end "mid-word" there; the regex crate's \w includes combining marks,
        # and brands::matcher relies on that. The mirror checks the boundary
        # itself, with the regex crate's word characters.
        self.assertEqual(self.hyg.brand_find("फोनपे"), "फोनपे")
        self.assertEqual(self.hyg.brand_find("जियो"), "जियो")
        self.assertEqual(self.hyg.brand_find("आपका पेटीएम खाता"), "पेटीएम")
        self.assertIsNone(self.hyg.brand_find("xफोनपे"))
        self.assertIsNone(self.hyg.brand_find("फोनपेx"))


class EmbeddedAndHeaderTests(unittest.TestCase):
    """embedded_find and header_find mirror brands::find_embedded/find_header."""

    def setUp(self) -> None:
        self.hyg = gen.Hygiene()

    def test_a_mark_glued_into_a_word_is_caught(self) -> None:
        self.assertEqual(self.hyg.embedded_find("pay 500USDT now"), "usdt")
        self.assertEqual(self.hyg.embedded_find("Alert from CityKotak Bank"), "kotak")
        self.assertIsNone(self.hyg.embedded_find("your bank account"))

    def test_a_short_mark_in_a_sender_header_is_caught(self) -> None:
        self.assertEqual(self.hyg.header_find("AX-SBIINB"), "sbi")
        self.assertIsNone(self.hyg.header_find("AX-INFOBK"))

    def test_a_distinctive_mark_glued_into_a_header_is_caught(self) -> None:
        # hdfc is not a BLOCKED_HEADER mark: a header is checked through
        # brands::find_embedded first, as corpus.rs does with every sender.
        self.assertEqual(self.hyg.embedded_find("VM-HDFCBK"), "hdfc")
        self.assertIsNone(self.hyg.header_find("VM-HDFCBK"))


class ListReadingTests(unittest.TestCase):
    """The lists are read from core/src/brands.rs, comments and all."""

    def setUp(self) -> None:
        self.hyg = gen.Hygiene()

    def test_a_quoted_word_in_a_comment_is_not_a_list_entry(self) -> None:
        # BLOCKED's comment says bare "wise" is left out on purpose, and a
        # BLOCKED_EMBEDDED comment quotes "500USDT" as an example. Reading
        # those quotes as entries made this filter flag "a wise choice",
        # which brands::find passes.
        blocked = gen.rust_str_list(gen.BRANDS_RS, "BLOCKED")
        self.assertNotIn("wise", blocked)
        self.assertNotIn(
            "500usdt", [gen.normalize(m) for m in gen.rust_str_list(gen.BRANDS_RS, "BLOCKED_EMBEDDED")]
        )
        self.assertIsNone(self.hyg.brand_find("a wise choice"))

    def test_the_lists_are_read_whole(self) -> None:
        # The extraction stops at the first `];`, so a comment or a string
        # inside a list that holds one would silently truncate the list at
        # generation time and the filter would miss every mark after the cut
        # (the corpus test would catch it at the gate, but late). The five
        # lengths are the compiled lists' as counted against clarity-core
        # when this test was written; a mark added to brands.rs changes its
        # count here on purpose, with the list.
        for name, count in [
            ("BLOCKED", 219),
            ("BLOCKED_EMBEDDED", 20),
            ("BLOCKED_HEADER", 9),
            ("BLOCKED_FUZZY", 38),
            ("NEAR_MISS_ORDINARY", 5),
        ]:
            self.assertEqual(len(gen.rust_str_list(gen.BRANDS_RS, name)), count, name)

    def test_the_lists_still_read_their_marks(self) -> None:
        for mark in ["sbi", "paytm", "cisf", "sebi"]:
            self.assertIn(mark, gen.rust_str_list(gen.BRANDS_RS, "BLOCKED"))
        self.assertIn("usdt", [gen.normalize(m) for m in gen.rust_str_list(gen.BRANDS_RS, "BLOCKED_EMBEDDED")])
        self.assertIn("sbi", [gen.normalize(m) for m in gen.rust_str_list(gen.BRANDS_RS, "BLOCKED_HEADER")])
        self.assertEqual(
            self.hyg.fuzzy, gen.rust_str_list(gen.BRANDS_RS, "BLOCKED_FUZZY")
        )


class HygieneCheckTests(unittest.TestCase):
    """check() applies the brand rules first, exactly as corpus.rs does."""

    def setUp(self) -> None:
        self.hyg = gen.Hygiene()

    def test_brand_rules_fire_before_the_rest(self) -> None:
        self.assertEqual(self.hyg.check("Your SBI account"), "brand")
        self.assertEqual(self.hyg.check("cisef personnel"), "brand")
        self.assertEqual(self.hyg.check("C:\\sbi\\kyc.exe"), "brand")

    def test_a_clean_line_passes(self) -> None:
        self.assertIsNone(self.hyg.check("tomato soup"))
        self.assertIsNone(self.hyg.check("your bank account"))

    def test_a_sender_header_is_checked_when_it_is_a_sender(self) -> None:
        self.assertEqual(self.hyg.check("AX-SBIINB", sender=True), "embedded_mark")
        self.assertIsNone(self.hyg.check("AX-INFOBK", sender=True))


class _Response:
    """The small part of urlopen's response call() reads."""

    def __init__(self, body: bytes) -> None:
        self.body = body

    def read(self) -> bytes:
        return self.body

    def __enter__(self) -> "_Response":
        return self

    def __exit__(self, *exc) -> bool:
        return False


def _answer() -> bytes:
    return json.dumps(
        {
            "choices": [{"message": {"content": "[]"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5},
        }
    ).encode()


class CallTransportTests(unittest.TestCase):
    """call() treats a dropped connection as a failed attempt, not a crash."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.raw = self.root / "raw"
        self.raw.mkdir()
        self.recipe = gen.load_recipe("kyc_block")
        self.key = "sk-test-0123456789abcdef"
        self.sleep = mock.patch.object(gen.time, "sleep", lambda _s: None)
        self.sleep.start()
        self.addCleanup(self.sleep.stop)

    def _ledger(self, name: str = "ledger.json") -> gen.Ledger:
        return gen.Ledger(self.root / name, 100, 10.0, 600.0)

    def test_a_dropped_connection_is_retried(self) -> None:
        calls = []

        def urlopen(_req, timeout=None):
            calls.append(timeout)
            if len(calls) == 1:
                raise http.client.RemoteDisconnected("closed without a response")
            return _Response(_answer())

        logs = []
        with mock.patch.object(gen.urllib.request, "urlopen", urlopen):
            res = gen.call(self.recipe, 0, self.key, self._ledger(), self.raw, logs.append)
        self.assertIn("payload", res)
        self.assertEqual(len(calls), 2)
        self.assertTrue(any("RemoteDisconnected" in line for line in logs), logs)

    def test_every_ordinary_transport_failure_is_retried(self) -> None:
        cases = {
            "RemoteDisconnected": http.client.RemoteDisconnected("closed"),
            "IncompleteRead": http.client.IncompleteRead(b"partial"),
            "ConnectionResetError": ConnectionResetError("reset"),
        }

        def failing(exc):
            calls = []

            def urlopen(_req, timeout=None):
                calls.append(timeout)
                if len(calls) == 1:
                    raise exc
                return _Response(_answer())

            return urlopen, calls

        for name, exc in cases.items():
            with self.subTest(name):
                urlopen, calls = failing(exc)
                logs = []
                with mock.patch.object(gen.urllib.request, "urlopen", urlopen):
                    res = gen.call(
                        self.recipe, 0, self.key, self._ledger(f"{name}.json"), self.raw, logs.append
                    )
                self.assertIn("payload", res, name)
                self.assertEqual(len(calls), 2, name)

    def test_a_response_that_is_not_utf8_is_retried(self) -> None:
        calls = []

        def urlopen(_req, timeout=None):
            calls.append(timeout)
            if len(calls) == 1:
                return _Response(b"\xff\xfe")
            return _Response(_answer())

        logs = []
        with mock.patch.object(gen.urllib.request, "urlopen", urlopen):
            res = gen.call(self.recipe, 0, self.key, self._ledger(), self.raw, logs.append)
        self.assertIn("payload", res)
        self.assertEqual(len(calls), 2)
        self.assertTrue(any("UnicodeDecodeError" in line for line in logs), logs)

    def test_every_attempt_failing_returns_an_error(self) -> None:
        calls = []

        def urlopen(_req, timeout=None):
            calls.append(timeout)
            raise http.client.RemoteDisconnected("closed without a response")

        logs = []
        ledger = self._ledger()
        with mock.patch.object(gen.urllib.request, "urlopen", urlopen):
            res = gen.call(self.recipe, 0, self.key, ledger, self.raw, logs.append)
        self.assertEqual(res, {"error": "retries exhausted"})
        self.assertEqual(len(calls), 3)
        self.assertEqual(ledger.d["failures"], 3)


class CallErrorBodyTests(unittest.TestCase):
    """A remote error body is scrubbed of the key before it is logged."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.raw = self.root / "raw"
        self.raw.mkdir()
        self.recipe = gen.load_recipe("kyc_block")
        self.key = "sk-test-0123456789abcdef"

    def _log_for(self, body: bytes) -> list[str]:
        errors = []

        def urlopen(_req, timeout=None):
            err = gen.urllib.error.HTTPError(
                gen.API, 401, "Unauthorized", {}, io.BytesIO(body)
            )
            errors.append(err)
            raise err

        logs = []
        ledger = gen.Ledger(self.root / "ledger.json", 100, 10.0, 600.0)
        try:
            with mock.patch.object(gen.urllib.request, "urlopen", urlopen):
                res = gen.call(self.recipe, 0, self.key, ledger, self.raw, logs.append)
        finally:
            for err in errors:
                err.close()
        self.assertEqual(res, {"error": "http 401"})
        return logs

    def test_the_key_is_replaced_and_the_status_kept(self) -> None:
        logs = self._log_for(("rejected key " + self.key + " by the service").encode())
        joined = "\n".join(logs)
        self.assertNotIn(self.key, joined)
        self.assertIn("[redacted]", joined)
        self.assertIn("HTTP 401", joined)

    def test_a_key_across_the_cut_is_scrubbed_whole(self) -> None:
        # The body is cut to 300 characters after scrubbing: a key that starts
        # near the cut would leave its first half in the log if the cut came
        # first. This body puts the key at character 285.
        body = ("z" * 285 + self.key + " tail").encode()
        logs = self._log_for(body)
        joined = "\n".join(logs)
        self.assertNotIn(self.key, joined)
        self.assertNotIn(self.key[:15], joined)
        self.assertIn("[redacted]", joined)


class RunIsolationTests(unittest.TestCase):
    """One batch's unexpected failure does not end the run or drop the rest."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def _args(self) -> argparse.Namespace:
        return argparse.Namespace(
            scratch=str(self.root),
            dry_run=False,
            no_write=True,
            batches=1,
            concurrency=1,
            max_requests=100,
            max_cost=10.0,
            max_hours=1.0,
        )

    def test_a_failed_batch_is_recorded_and_the_rest_is_kept(self) -> None:
        item = {
            "text": "Your parcel is held. Pay the fee at {URL} today.",
            "channel": "sms",
        }

        def fake_call(recipe, _batch, _key, _ledger, _raw, _log):
            if recipe["name"] == "kyc_block":
                raise RuntimeError("connection lost")
            return {
                "payload": {
                    "choices": [
                        {"message": {"content": json.dumps([item])}, "finish_reason": "stop"}
                    ],
                    "usage": {"prompt_tokens": 10, "completion_tokens": 5},
                },
                "seconds": 0.1,
                "cost": None,
                "estimate": 0.0,
            }

        out, err = io.StringIO(), io.StringIO()
        with (
            mock.patch.dict(os.environ, {"FEATHERLESS_API_KEY": "sk-test"}),
            mock.patch.object(gen, "call", fake_call),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(err),
        ):
            rc = gen.run(["kyc_block", "challan"], self._args())

        self.assertEqual(rc, 0, err.getvalue())
        self.assertIn("failed_batch", out.getvalue())
        self.assertIn("RuntimeError", err.getvalue())
        kept = (self.root / "challan.jsonl").read_text(encoding="utf-8")
        self.assertIn("Your parcel is held", kept)
        self.assertEqual((self.root / "kyc_block.jsonl").read_text(encoding="utf-8"), "")


if __name__ == "__main__":
    unittest.main(verbosity=2)
