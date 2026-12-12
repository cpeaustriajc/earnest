"""Checks for the differential runner's verdict and diagnostic handling."""

from pathlib import Path
import runpy
from subprocess import CompletedProcess
import unittest


comparison = runpy.run_path(str(Path(__file__).with_name("compare.py")))


def report(output):
    return comparison["outcome"](CompletedProcess([], 75, output))


class ComparisonTests(unittest.TestCase):
    def test_initial_candidate_includes_continuations_and_subsequent_variables(self):
        text = (
            "Error: TLC expected a boolean value, but did not find one. "
            "line 3, col 5 to line 3, col 6 of module Model\n"
            "While working on the initial state:\n"
            "/\\ x = <<1,\n        2>>\n/\\ y = 3\n"
        )
        expected = report(text)
        self.assertNotEqual(expected, report(text.replace("2>>", "9>>")))
        self.assertNotEqual(expected, report(text.replace("y = 3", "y = 7")))
        self.assertEqual(expected, report(text + "\nError: The error occurred when TLC was evaluating the nested\n"))

    def test_evaluation_diagnostics_include_arguments_and_exception_wrappers(self):
        text = (
            "Error: Attempted to apply function:\n<<1, 2>>\n"
            "to argument 3, which is not in the domain of the function.\n"
        )
        self.assertNotEqual(report(text), report(text.replace("argument 3", "argument 4")))
        self.assertNotEqual(report(text), report("Error: TLC threw an unexpected exception.\n" + text))

    def test_unsupported_features_and_aborts_prevent_matches(self):
        for code, message in [
            (75, "Error: The current version of TLC does not support action composition."),
            (75, "Error: TLC threw an unexpected exception.\n: The current version of TLC does not support action composition."),
            (75, "Error: TLC cannot handle the temporal formula"),
            (75, "Error: Incomplete: reached the state limit"),
            (75, "java.lang.StackOverflowError"),
            (101, ""),
            (255, ""),
            (-9, ""),
        ]:
            with self.subTest(code=code, message=message):
                self.assertTrue(comparison["incomplete_reason"](CompletedProcess([], code, message)))


if __name__ == "__main__":
    unittest.main()
