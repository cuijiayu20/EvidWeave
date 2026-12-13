#!/usr/bin/env python3
"""Read a UTF-8 CSV of paired categorical predictions. No joins, guessing or writes."""
import argparse
import csv
import gzip
import json
import sys
from pathlib import Path
from zlib import error as ZlibError


def require(ok, message):
    if not ok:
        raise ValueError(message)


def check_label(value, line):
    require(value.strip() and value.casefold() not in {"na", "n/a", "nan", "null", "none", "?", "-"},
            f"第 {line} 行含空值或疑似缺失标记，请核实类别或筛选值")
    require(value == value.strip(), f"第 {line} 行的类别或筛选值带首尾空白，请先确认含义")


def analyze(stream, args):
    filters = {}
    for item in args.where:
        name, sep, value = item.partition("=")
        require(sep and name.strip() and value.strip(), "筛选条件应为 列名=值")
        require(name not in filters, "同一列只能设置一个筛选值")
        filters[name] = value

    reader = csv.reader(stream, strict=True)
    header = next(reader, [])
    require(header and all(h.strip() for h in header), "第 1 行缺少有效表头")
    require(len(set(header)) == len(header), "第 1 行有重复列名")
    labels = [args.truth, args.before, args.after]
    cols = args.key + labels
    require(len(set(cols)) == len(cols), "样本键、真值及两组预测需用互不重复的列")
    for name in cols + list(filters):
        require(name in header, f"第 1 行缺少指定列 {name!r}")

    seen = {}
    counts = dict(gained=0, lost=0, both_correct=0, both_wrong=0)
    cases = {"gained": [], "lost": [], "both_wrong": []}
    rows = changed = 0
    while True:
        line = reader.line_num + 1
        try:
            fields = next(reader, None)
        except csv.Error as error:
            raise ValueError(f"第 {line} 行的 CSV 格式有误") from error
        if fields is None:
            break
        rows += 1
        require(len(fields) == len(header), f"第 {line} 行列数与表头不符")
        row = dict(zip(header, fields))
        for col in filters:
            check_label(row[col], line)
        if any(row[col] != val for col, val in filters.items()):
            continue

        # A composite key is a tuple of original strings, never stripped or cast.
        key = tuple(row[col] for col in args.key)
        require(all(k.strip() for k in key), f"第 {line} 行缺少样本键")
        if key in seen:
            raise ValueError(f"第 {seen[key]} 行与第 {line} 行的样本键重复，请核实配对粒度")
        seen[key] = line
        for col in labels:
            check_label(row[col], line)
        truth, before, after = (row[col] for col in labels)
        if before == truth:
            outcome = "both_correct" if after == truth else "lost"
        else:
            outcome = "gained" if after == truth else "both_wrong"
        counts[outcome] += 1
        if before != after:
            changed += 1
            if len(cases[outcome]) < 12:
                cases[outcome].append(dict(key=key, truth=truth, before=before, after=after, line=line))

    n = len(seen)
    require(n, "没有符合条件的样本，请核对筛选条件")
    # Alternate improvements and regressions so neither is hidden by the other.
    examples = [group[i] for i in range(12) for group in (cases["gained"], cases["lost"])
                if i < len(group)]
    return dict(rows=rows, n=n, changed=changed, **counts,
                before_correct=counts["both_correct"] + counts["lost"],
                after_correct=counts["both_correct"] + counts["gained"],
                delta_pp=100 * (counts["gained"] - counts["lost"]) / n,
                examples=(examples + cases["both_wrong"])[:12])


def main():
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    if hasattr(sys.stderr, "reconfigure"):
        sys.stderr.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser(description="只读核算每行同一目标的两组首位类别预测")
    p.add_argument("csv", type=Path, help="UTF-8 CSV 或 gzip 压缩的 CSV")
    p.add_argument("--key", action="append", required=True, help="样本键列，可重复")
    for option in ("--truth", "--before", "--after"):
        p.add_argument(option, required=True)
    p.add_argument("--where", action="append", default=[], metavar="列名=值", help="多项取交集")
    args = p.parse_args()
    try:
        with args.csv.open("rb") as raw:
            compressed = raw.read(2) == b"\x1f\x8b"
        opener = gzip.open if compressed else open
        with opener(args.csv, "rt", encoding="utf-8-sig", newline="") as stream:
            result = analyze(stream, args)
    except (OSError, EOFError, ZlibError, ValueError, csv.Error) as error:
        sys.exit(f"未计算差异。{error}")
    print(json.dumps(result, ensure_ascii=False, allow_nan=False))


if __name__ == "__main__":
    main()
