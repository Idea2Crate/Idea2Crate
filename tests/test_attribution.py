import unittest

from hooks.check_attribution import credits


class AttributionTests(unittest.TestCase):
    def test_human_coauthors_do_not_replace_the_ai_declaration(self):
        human = "Co-authored-by: Jane Doe <jane@example.org>"
        agent = "Co-authored-by: Tool Name (Model 1) <agent@example.org>"
        self.assertEqual(credits("PR", f"{human}\n{agent}"), {agent})
        self.assertEqual(credits("PR", f"{human}\nAI-Assisted: no"), set())
        no_model = agent.replace("Model 1", " ")
        for invalid in ("", human, no_model, f"{agent}\nAI-Assisted: no"):
            with self.subTest(invalid=invalid), self.assertRaises(SystemExit):
                credits("PR", invalid)
