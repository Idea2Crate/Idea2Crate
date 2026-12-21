"""用 Git 解析尾注，核对 PR、分支提交和合并后的 main 提交。"""

import json
import re
import subprocess
import sys
from pathlib import Path

NAME = r"[^\s<>()]+(?: [^\s<>()]+)*"
CREDIT = re.compile(rf"Co-authored-by: {NAME} \({NAME}\) <[^<>\s@]+@[^<>\s@]+>")


def credits(source, trailers):
    lines = trailers.splitlines()
    authors = {line for line in lines if CREDIT.fullmatch(line)}
    if "AI-Assisted: no" in lines:
        if authors:
            raise SystemExit(f"{source} 同时声明了有 AI 和无 AI 参与。")
    elif not authors:
        raise SystemExit(
            f"{source} 缺少尾注 Co-authored-by: 工具 (模型) <邮箱> 或 AI-Assisted: no。"
        )
    return authors


def check(event):
    pr = event.get("pull_request")
    if pr:
        base, head = pr["base"]["sha"], pr["head"]["sha"]
    else:
        base, head = event["before"], event["after"]

    history = subprocess.check_output(
        ["git", "log", "-z", "--format=%h%n%(trailers:only,unfold)", f"{base}..{head}"],
        text=True,
    )
    if not history:
        raise SystemExit("没有可检查的提交。")
    authors = set()
    for entry in history.rstrip("\0").split("\0"):
        commit, _, trailers = entry.partition("\n")
        authors.update(credits(commit, trailers))

    if pr:
        trailers = subprocess.check_output(
            ["git", "interpret-trailers", "--parse", "--no-divider"],
            input=(pr["body"] or "").replace("\r\n", "\n"),
            text=True,
        )
        if not authors.issubset(credits("PR", trailers)):
            raise SystemExit("请在 PR 末尾保留分支提交中的所有工具和模型署名。")


if __name__ == "__main__":
    check(json.loads(Path(sys.argv[1]).read_text(encoding="utf-8")))
