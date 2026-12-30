"""Check GitHub Actions token permissions and third-party action references."""
import json
import re
import subprocess
import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github" / "workflows"


def _workflows():
    for path in sorted(WORKFLOWS.iterdir()):
        if path.suffix in (".yml", ".yaml"):
            # Parse YAML so comments and shell commands cannot count as workflow keys.
            data = subprocess.check_output(
                ["ruby", "--disable-gems", "-ryaml", "-rjson", "-e",
                 "puts JSON.generate(YAML.safe_load(STDIN.read))"],
                input=path.read_bytes(),
            )
            yield path.name, json.loads(data)


def _permission_errors(workflow):
    default = workflow.get("permissions")
    if default == "write-all":
        yield "workflow uses write-all"
    for name, job in workflow["jobs"].items():
        if job.get("permissions", default) is None:
            yield f"{name} inherits repository permissions"
        if job.get("permissions") == "write-all":
            yield f"{name} uses write-all"


class WorkflowPermissionsTest(unittest.TestCase):
    def test_explicit_permissions(self):
        for name, workflow in _workflows():
            with self.subTest(workflow=name):
                self.assertEqual([], list(_permission_errors(workflow)))

    def test_permission_scopes(self):
        jobs = {"build": {"permissions": {}}, "test": {}}
        self.assertEqual(["test inherits repository permissions"], list(_permission_errors({"jobs": jobs})))
        workflow = {"jobs": jobs, "permissions": {"contents": "read"}}
        self.assertEqual([], list(_permission_errors(workflow)))
        jobs["test"]["permissions"] = "read-all"
        self.assertEqual([], list(_permission_errors({"jobs": jobs})))
        jobs["test"]["permissions"] = "write-all"
        self.assertEqual(["test uses write-all"], list(_permission_errors(workflow)))
        workflow["permissions"] = "write-all"
        self.assertIn("workflow uses write-all", list(_permission_errors(workflow)))


def _unpinned_actions(workflow):
    for job in workflow["jobs"].values():
        for step in [job, *job.get("steps", [])]:
            action = step.get("uses")
            if not action or action.startswith(("actions/", "./")):
                continue
            if not re.fullmatch(r"[^@]+@[0-9a-fA-F]{40}", action):
                yield action


class WorkflowActionsTest(unittest.TestCase):
    def test_third_party_actions_are_pinned(self):
        for name, workflow in _workflows():
            with self.subTest(workflow=name):
                self.assertEqual([], list(_unpinned_actions(workflow)), "unpinned third-party actions")

    def test_action_references(self):
        bad = ["other/tool@v2", "other/tool@abcdef", "other/tool@" + "z" * 40]
        good = ["actions/checkout@v7", "./local", "other/tool@" + "a" * 40]
        steps = [{"uses": ref} for ref in good + bad]
        self.assertEqual(bad, list(_unpinned_actions({"jobs": {"build": {"steps": steps}}})))
