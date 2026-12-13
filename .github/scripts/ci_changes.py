"""Select CI jobs from the complete pull request diff; non-PR runs always run all jobs."""
import os
import subprocess
from pathlib import Path


def classify(paths):
    code = docs = False
    for path in paths:
        if path in ('.github/workflows/ci.yml', '.github/workflows/website.yml'):
            code = docs = True
        elif path.startswith('website/'):
            continue
        elif path.startswith(('docs/', 'spec/', 'skills/')) or path.endswith('.md') or path == 'LICENSE':
            docs = True
        else:
            code = True
    return code, docs


def main():
    if os.environ['EVENT_NAME'] == 'pull_request':
        base = os.environ['BASE_SHA']
        if not base:
            raise ValueError('missing pull request base SHA')
        result = subprocess.run(['git', 'diff', '--name-only', '--no-renames', '-z', base, 'HEAD'], check=True, stdout=subprocess.PIPE)
        code, docs = classify(os.fsdecode(path) for path in result.stdout.split(b'\0') if path)
    else:
        code = docs = True
    with Path(os.environ['GITHUB_OUTPUT']).open('a', encoding='utf-8') as output:
        output.write(f'code={str(code).lower()}\ndocs={str(docs).lower()}\n')


if __name__ == '__main__':
    main()
