"""Check GitHub Actions token permissions."""
import json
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
