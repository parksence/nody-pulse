"""docs/REGRESSIONS.md에 적은 문제가 다시 들어오지 않았는지 확인한다. CI에서 먼저 돌아간다.

사용법: python3 scripts/check_regressions.py
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
REGISTRY = ROOT / "docs/REGRESSIONS.md"
REQUIRED = [f"REG-{n:03}" for n in range(1, 16)]
TEXT = {".rs", ".swift", ".py", ".sh", ".md", ".toml", ".yml"}
problems = []


def read(path):
    return path.read_text("utf-8")


def fail(where, what):
    problems.append(f"{where}: {what}")


def public_files():
    for top in ("crates", "macos", "docs", "scripts"):
        yield from (p for p in sorted((ROOT / top).rglob("*")) if p.suffix in TEXT and "target" not in p.parts)
    yield ROOT / "README.md"


def check_registry():
    """항목마다 원인과 검사가 있고, 적힌 검사가 실제 파일에 남아 있어야 한다."""
    if not REGISTRY.exists():
        return fail("docs/REGRESSIONS.md", "파일이 없음")
    parts = re.split(r"^## (REG-\d{3})\b", read(REGISTRY), flags=re.M)
    ids = parts[1::2]
    if len(ids) != len(set(ids)):
        fail("docs/REGRESSIONS.md", "번호가 겹침")
    for missing in set(REQUIRED) - set(ids):
        fail("docs/REGRESSIONS.md", f"{missing} 항목이 없음")
    for name, body in zip(ids, parts[2::2]):
        for field in ("증상", "원인 (Root Cause)", "수정 (Fix)"):
            if not re.search(rf"^- {re.escape(field)}: \S", body, re.M):
                fail(name, f"'{field}'이 비어 있음")
        lines = re.findall(r"^- 자동 검사 \(Guard\):(.*)$", body, re.M)
        if not lines:
            fail(name, "자동 검사가 없음")
        for line in lines:
            guard = re.fullmatch(r" `([^`]+)` → `([^`]+)`", line)
            if not guard:
                fail(name, f"검사 형식이 잘못됨:{line}")
                continue
            path = ROOT / guard[1]
            if not path.exists() or guard[2] not in read(path):
                fail(name, f"{guard[1]}에 '{guard[2]}' 검사가 없음")


def check_forbidden():
    """개인 경로, 비밀 값, 망가진 낱말이 공개 파일에 없어야 한다."""
    rules = {
        "개인 폴더 경로": r"/Users/\w+|/home/(?!runner\b)\w+/|[A-Za-z]:\\+Users\\+\w+",
        "비밀 값": r"gh[pousr]_\w{20,}|github_pat_\w{20,}|\bsk-[\w-]{20,}|\bhf_\w{20,}|\bAKIA[0-9A-Z]{16}\b|\bxox[abpr]-[\w-]{10,}"
        r"|-----BEGIN [A-Z ]*PRIVATE KEY",
        "실제 연결 코드": r"nodypulse://[0-9a-f]{48}@",
        "망가진 낱말": "숨" + "장비",
    }
    for path in public_files():
        for n, line in enumerate(read(path).splitlines(), 1):
            for what, pattern in rules.items():
                if re.search(pattern, line):
                    fail(f"{path.relative_to(ROOT)}:{n}", what)


def check_markdown():
    """닫는 `**` 바로 뒤에 한글이 붙거나 짝이 맞지 않으면 별표가 그대로 보인다."""
    for path in [ROOT / "README.md", *sorted((ROOT / "docs").glob("*.md"))]:
        code = False
        for n, line in enumerate(read(path).splitlines(), 1):
            if line.lstrip().startswith("```"):
                code = not code
                continue
            if code:
                continue
            pieces = re.sub(r"`[^`]*`", "", line).split("**")
            where = f"{path.relative_to(ROOT)}:{n}"
            if len(pieces) % 2 == 0:
                fail(where, "`**` 짝이 맞지 않음")
            if any(re.match(r"[가-힣]", after) for after in pieces[2::2]):
                fail(where, "닫는 `**` 바로 뒤에 한글이 붙음")


def check_images():
    """README가 가리키는 그림이 저장소에 있어야 한다."""
    for image in re.findall(r'src="([^":]+)"|!\[[^\]]*\]\(([^):]+)\)', read(ROOT / "README.md")):
        name = image[0] or image[1]
        if not (ROOT / name).is_file():
            fail("README.md", f"{name} 그림이 없음")


def balanced(source, start):
    """`start`에 있는 여는 괄호부터 짝이 맞는 닫는 괄호까지."""
    depth = 0
    for i in range(start, len(source)):
        depth += {"(": 1, ")": -1}.get(source[i], 0)
        if depth == 0:
            return source[start:i + 1]
    return source[start:]


def check_reentrancy():
    """메시지를 바로 보내는 Win32 함수를 창 상태를 빌린 채 부르지 않아야 한다."""
    sync = (r"\b(SetWindowPos|MoveWindow|ShowWindow|DestroyWindow|CreateWindowExW|SendMessageW|UpdateWindow|TrackPopupMenu"
            r"|MessageBoxW|SetForegroundWindow|SetFocus|SetWindowTextW|ReleaseCapture|IsDialogMessageW)\s*\(")
    for name in ("app.rs", "settings.rs"):
        source = re.sub(r"//[^\n]*", "", read(ROOT / "crates/win-widget/src" / name))
        calls = list(re.finditer(r"\bwith(?:_app)?(\()\|", source))
        if not calls:
            fail(name, "창 상태를 빌리는 코드를 찾지 못함")
        for call in calls:
            if bad := re.search(sync, balanced(source, call.start(1))):
                fail(f"{name}:{source.count(chr(10), 0, call.start()) + 1} 부근", f"빌린 채 {bad[1]}를 부름")


def check_teardown():
    """종료할 때 창이 살아 있는 동안 그리기 객체와 트레이 아이콘을 정리해야 한다."""
    source = read(ROOT / "crates/win-widget/src/app.rs")
    body = source.partition("WM_DESTROY => {")[2].partition("PostQuitMessage")[0]
    if ".take()" not in body or "tray.remove()" not in body:
        fail("app.rs", "WM_DESTROY에서 창 상태나 트레이 아이콘을 정리하지 않음")


if __name__ == "__main__":
    for check in (check_registry, check_forbidden, check_markdown, check_images, check_reentrancy, check_teardown):
        before = len(problems)
        check()
        print("ok  " if len(problems) == before else "FAIL", check.__doc__.splitlines()[0])
    if problems:
        sys.exit("\n" + "\n".join(problems))
    print("PASS")
