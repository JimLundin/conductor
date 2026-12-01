import os
import re
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
QUEUED = "a" * 40
LANDED = "b" * 40
REPOSITORY = "example/project"
OLD_RUN = f"https://github.com/{REPOSITORY}/actions/runs/12"
NEW_RUN = f"https://github.com/{REPOSITORY}/actions/runs/13"


def step(workflow, name):
    source = (ROOT / ".github" / "workflows" / f"{workflow}.yml").read_text()
    block = re.search(
        rf"(?m)^      - (?:id: [^\n]+\n        )?name: {re.escape(name)}\n"
        r"(?:^        .+\n)*?^        run: \|\n(?P<body>(?:^          .*\n|\n)+)",
        source,
    )
    if block is None:
        raise ValueError(f"Cannot find run block for {workflow}/{name}")
    return textwrap.dedent(block["body"])


class LandingTests(unittest.TestCase):
    def setUp(self):
        target = ROOT / "target"
        target.mkdir(exist_ok=True)
        self.scratch = Path(self.enterContext(tempfile.TemporaryDirectory(dir=target)))
        self.output = self.scratch / "output"
        self.api_log = self.scratch / "api"
        self.add_command("git", "exit 0")

    def add_command(self, name, script):
        command = self.scratch / name
        command.write_text("#!/usr/bin/env bash\n" + textwrap.dedent(script))
        command.chmod(0o755)

    def run_step(self, workflow, name, **env):
        self.output.unlink(missing_ok=True)
        result = subprocess.run(
            ["bash", "-e", "-o", "pipefail", "-c", step(workflow, name)],
            env={
                **os.environ,
                "PATH": f"{self.scratch}:{os.environ['PATH']}",
                "GITHUB_OUTPUT": str(self.output),
                "GITHUB_STEP_SUMMARY": str(self.scratch / "summary"),
                "GITHUB_SERVER_URL": "https://github.com",
                "GITHUB_REPOSITORY": REPOSITORY,
                "GITHUB_REF_NAME": "queue/topic",
                "QUEUED": QUEUED,
                "LANDED": LANDED,
                "API_LOG": str(self.api_log),
                **env,
            },
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_queue_cannot_report_success_after_dispatch_alone(self):
        self.add_command("gh", 'printf "%s\\n" "$*" >>"$API_LOG"')
        self.run_step(
            "queue", "Report on the queued commit and leave the queue",
            DISPATCH="success", SETTLED="", RUN_URL=OLD_RUN, MAIN=LANDED,
            FAILING="", CI="success", REBASE="success", UNITS="success", VERIFY="success",
        )
        self.assertFalse(self.api_log.exists())

    def test_queue_requires_deployment_confirmed_receipt(self):
        self.add_command(
            "gh",
            '''
            case "$*" in
              *'/commits/'*'/status '*)
                jq -nr --arg description "$RECEIPT"                   '{statuses:[{context:"queue",state:"success",description:$description}]} | '"${*: -1}"
                ;;
              *'/statuses/'*) printf '%s\n' "$*" >>"$API_LOG" ;;
            esac
            ''',
        )
        self.run_step(
            "queue", "Check for a completed deployment",
            RECEIPT=f"landed at {LANDED}", RUN_URL=NEW_RUN,
        )
        self.assertFalse(self.output.exists())
        self.assertIn("-f state=pending", self.api_log.read_text())
        self.api_log.unlink()
        self.run_step(
            "queue", "Check for a completed deployment",
            RECEIPT=f"landed at {LANDED}, Pages deployed", RUN_URL=NEW_RUN,
        )
        self.assertEqual(self.output.read_text(), "settled=true\n")
        self.assertFalse(self.api_log.exists())

    def test_repeat_failure_updates_one_rework_task(self):
        self.add_command(
            "gh",
            """
            printf '%s\\n' "$*" >>"$API_LOG"
            case "$*" in
              *'/commits/'*'/status '*) printf 'failure\\t%s\\t%s\\n' "${LATEST_RUN:-$RUN_URL}" "$DESCRIPTION" ;;
              *'issues?state=all'*)
                if [[ -f "$API_LOG.issue" ]]; then
                  state=$(cat "$API_LOG.issue")
                  printf '[[{"number":42,"state":"%s","title":"Rework landing of %s","html_url":"https://github.com/example/project/issues/42"}]]\\n' "$state" "$QUEUED"
                else
                  echo '[]'
                fi
                ;;
              *'POST '*'issues -f title='*) echo closed >"$API_LOG.issue"; echo issue ;;
              *'/issues/42/comments?per_page=100'*) cat "$API_LOG.comments" 2>/dev/null || echo '[]' ;;
              *'POST '*'issues/42/comments '*) jq -nc --arg body "${6#body=}" '[[{body: $body}]]' >"$API_LOG.comments" ;;
              *'PATCH '*'issues/42 '*) echo open >"$API_LOG.issue" ;;
            esac
            """,
        )
        for failure, run in [("failed: lint", OLD_RUN), ("failed: web-step", NEW_RUN), ("failed: web-step", NEW_RUN)]:
            self.run_step("rework", "Record the failed unit and run", DESCRIPTION=failure, RUN_URL=run)
        self.run_step(
            "rework", "Record the failed unit and run",
            DESCRIPTION="failed: stale", RUN_URL=OLD_RUN, LATEST_RUN=NEW_RUN,
        )
        calls = self.api_log.read_text()
        self.assertEqual(calls.count("--method POST repos/example/project/issues -f title="), 1)
        self.assertEqual(calls.count("--method POST repos/example/project/issues/42/comments"), 1)
        self.assertIn(f"failed: web-step. [Failed run]({NEW_RUN})", calls)
        self.assertEqual(calls.count("--method PATCH repos/example/project/issues/42 -f state=open"), 1)


if __name__ == "__main__":
    unittest.main()
