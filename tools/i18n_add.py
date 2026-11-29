#!/usr/bin/env python3
"""把 `src/i18n_en.rs` 里的现有译文**抽回 JSON**，再补上新条目 ⇒ 重新生成。

⚠️ **为什么要这么绕**：`tools/i18n.py translate` 要调 LLM API（本机没有）
⇒ 译文只能**人工给** ⇒ 但 `src/i18n_en.rs` 是**生成物**（别手改）
⇒ 于是：从生成物里把旧译文**抽出来** → 补新的 → `i18n.py gen` **重新生成**
⇒ 既保住「生成物」的身份，又不用手改生成物。
"""
import json
import re
import sys

SRC = 'src/i18n_en.rs'
OUT = '/tmp/i18n_en.json'


def unescape_rust(s: str) -> str:
    out = []
    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c == '\\' and i + 1 < n:
            nxt = s[i + 1]
            simple = {
                'n': '\n', 't': '\t', 'r': '\r', '"': '"',
                '\\': '\\', '0': '\0', "'": "'",
            }
            if nxt in simple:
                out.append(simple[nxt])
                i += 2
                continue
            if nxt == 'u':
                m = re.match(r'\\u\{([0-9a-fA-F]+)\}', s[i:])
                if m:
                    out.append(chr(int(m.group(1), 16)))
                    i += m.end()
                    continue
            if nxt == 'x':
                m = re.match(r'\\x([0-9a-fA-F]{2})', s[i:])
                if m:
                    out.append(chr(int(m.group(1), 16)))
                    i += m.end()
                    continue
            out.append(c)
            i += 1
            continue
        out.append(c)
        i += 1
    return ''.join(out)


def main() -> int:
    src = open(SRC, encoding='utf-8').read()
    pat = re.compile(r'^    \("((?:[^"\\]|\\.)*)", "((?:[^"\\]|\\.)*)"\),$', re.M)
    tr = {}
    for m in pat.finditer(src):
        tr[unescape_rust(m.group(1))] = unescape_rust(m.group(2))
    print('解析到', len(tr), '条')

    extra = json.load(open(sys.argv[1], encoding='utf-8'))
    added = 0
    for k, v in extra.items():
        if k in tr:
            print('已存在，跳过：', k)
            continue
        tr[k] = v
        added += 1
    print('新增', added, '条 ⇒ 共', len(tr))
    json.dump(tr, open(OUT, 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
    return 0


if __name__ == '__main__':
    sys.exit(main())
