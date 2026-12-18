"""Validate an experiment CSV and rebuild the coverage chart and summary (Python 3.10+)."""

import csv
import itertools
import statistics
from pathlib import Path


HERE = Path(__file__).resolve().parent
STRATEGIES = ["S0", "S1", "S2", "S3", "S4"]
DELTAS = [0, 10, 25, 50]


def load():
    with (HERE / "matrix.csv").open(encoding="utf-8", newline="") as stream:
        rows = list(csv.DictReader(stream))
    index = {
        (r["seed"], int(r["ge_loss_ppm"]), int(r["secondary_delta_ms"]),
         r["primary_blackhole"], r["strategy"]): r
        for r in rows
    }
    seeds = {r["seed"] for r in rows}
    expected = set(itertools.product(seeds, [5000, 20000, 50000], DELTAS,
                                     ["true", "false"], STRATEGIES))
    assert rows and len(rows) == len(index) and set(index) == expected
    for key, r in index.items():
        def count(field):
            return int(r[field])

        base = index[(*key[:-1], "S0")]
        assert count("delivered_frames") <= count("complete_frames") <= count("frames")
        assert count("total_bytes") == count("primary_bytes") + count("secondary_bytes")
        ratio = count("total_bytes") / int(base["total_bytes"])
        assert abs(float(r["byte_ratio_vs_s0"]) - ratio) < 1e-6
        assert float(r["p50_ms"]) <= float(r["p95_ms"]) <= float(r["p99_ms"])
        assert key[-1] != "S4" or float(r["secondary_peak_100ms_mbps"]) <= 12
        assert key[-1] != "S0" or count("secondary_bytes") == 0
        assert key[-1] != "S1" or count("secondary_bytes") == count("primary_bytes")
        assert count("input_delivered") <= count("input_sent")
        assert count("audio_delivered") <= count("audio_sent")
    print(f"Verified {len(rows)} runs, {sum(int(r['frames']) for r in rows)} frames")
    return rows


def mean(rows, field):
    return statistics.mean(float(row[field]) for row in rows)


def summarize(rows):
    columns = [
        "effective_coverage_pct", "p50_ms", "p95_ms", "p99_ms", "stalls",
        "stall_ms", "idr_requests", "forced_idrs", "idr_recoveries", "byte_ratio_vs_s0",
    ]
    with (HERE / "summary.csv").open("w", newline="", encoding="utf-8") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(["strategy", "runs", *["mean_" + c for c in columns],
                         "max_secondary_peak_100ms_mbps", "input_pct", "audio_pct"])
        for s in STRATEGIES:
            group = [r for r in rows if r["strategy"] == s]
            writer.writerow([
                s, len(group), *[f"{mean(group, c):.6f}" for c in columns],
                max(float(r["secondary_peak_100ms_mbps"]) for r in group),
                *[round(mean(group, c + "_delivered") * 100 / mean(group, c + "_sent"), 6)
                  for c in ("input", "audio")],
            ])


def chart(rows):
    svg = [
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 930 460" role="img">',
        '<title>Effective frame coverage by secondary one-way delay difference</title>',
        '<rect width="930" height="460" rx="16" fill="#f5f8fc"/>',
        '<g font-family="Segoe UI,Arial,sans-serif" fill="#172945" font-size="16">',
        '<text x="36" y="44" font-size="24" font-weight="700">Effective frame coverage</text>',
        '<text x="36" y="74">Secondary path delay above primary · mean across seeds, loss levels and outage modes</text>',
    ]
    names = ["Single path", "Full mirror", "Critical only", "Split FEC", "Adaptive"]
    for col, delta in enumerate(DELTAS):
        x = 300 + 165 * col
        svg.append(f'<text x="{x}" y="115" text-anchor="middle">{delta} ms</text>')
        for row, (s, name) in enumerate(zip(STRATEGIES, names)):
            y = 128 + row * 54
            if not col:
                svg.append(f'<text x="36" y="{y+31}" font-weight="600">{s}   {name}</text>')
            sample = [r for r in rows if r["strategy"] == s and int(r["secondary_delta_ms"]) == delta]
            pct = mean(sample, "effective_coverage_pct")
            color = ["#fff0cd", "#e1ecfa", "#b5e3e5", "#1f737c", "#104659"][
                sum(pct >= t for t in [96, 97, 98, 99])
            ]
            ink = "#ffffff" if pct >= 98 else "#172945"
            svg.append(f'<rect x="{x-79}" y="{y}" width="158" height="48" rx="6" fill="{color}"/>')
            svg.append(f'<text x="{x}" y="{y+31}" font-weight="600" fill="{ink}" text-anchor="middle">{pct:.2f}%</text>')
    svg.append('<text x="36" y="433" font-size="14">S0 uses only the primary. A frame counts only if usable before its deadline. Virtual time, 60 fps.</text>')
    svg.append('</g></svg>')
    (HERE / "coverage.svg").write_bytes(("\n".join(svg) + "\n").encode("utf-8"))


if __name__ == "__main__":
    data = load()
    summarize(data)
    chart(data)
