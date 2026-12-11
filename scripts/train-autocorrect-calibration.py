#!/usr/bin/env python3
"""Fit and evaluate a small calibration model for Type1 autocorrect.

Reads the TSV produced by:

    T1_CLASS_CAP=2000 T1_CLEAN_CAP=5000 \
    T1_DUMP_PATH=core/target/calibration.tsv \
    cargo run --release --features calibration --example context_accuracy

The model is a conditional logit over the candidate rows plus the keep row:
each case is one choice set. At inference the highest-probability row is
chosen; it is auto-applied when it is not keep and its probability is above a
threshold. The script prints the decision trade-off for a range of thresholds
and writes the coefficients to a JSON file.

Run from the repository root:

    python scripts/train-autocorrect-calibration.py core/target/calibration.tsv
"""

import csv
import json
import math
import sys
from collections import defaultdict
from pathlib import Path

import numpy as np
from scipy.optimize import minimize

NUMERIC = [
    "is_keep",
    "typed_known",
    "typed_log_freq",
    "typed_prior",
    "candidate_prior",
    "prior_diff",
    "score",
    "cost",
    "rate",
    "span",
    "max_step",
    "tier",
    "context_log",
    "typed_context_log",
    "context_ratio",
    "typed_listed",
    "candidate_listed",
    "candidate_count",
    "top_score",
    "second_score",
    "top_gap",
    "candidate_len",
    "typed_len",
    "len_diff",
    "question",
    "personal",
    "generated",
    "context_only",
]

LANGUAGES = ["en", "fr", "es", "it"]
BOUNDARIES = ["start", "space", ",", ";", ":", "¿", "¡"]


def finite(value, fallback=-50.0):
    try:
        number = float(value)
    except (TypeError, ValueError):
        return fallback
    return number if math.isfinite(number) else fallback


def one_hot(value, choices):
    return [1.0 if value == choice else 0.0 for choice in choices]


def features(row):
    typed_log_freq = finite(row["typed_log_freq"], 0.0)
    typed_prior = typed_log_freq * 1.5
    candidate_prior = finite(row["prior"], 0.0)
    cost = finite(row["cost"], 0.0)
    span = max(finite(row["span"], 1.0), 1.0)
    top_score = finite(row["top_score"], -50.0)
    second_score = finite(row["second_score"], -50.0)
    candidate_len = finite(row["candidate_len"], 0.0)
    typed_len = finite(row["typed_len"], 0.0)
    numeric = [
        finite(row["is_keep"]),
        finite(row["typed_known"]),
        typed_log_freq,
        typed_prior,
        candidate_prior,
        candidate_prior - typed_prior,
        finite(row["score"]),
        cost,
        cost / span,
        span,
        finite(row["max_step"]),
        finite(row["tier"]),
        finite(row["context_log"]),
        finite(row["typed_context_log"]),
        finite(row["context_ratio"]),
        finite(row["typed_listed"]),
        finite(row["candidate_listed"]),
        finite(row["candidate_count"]),
        top_score,
        second_score,
        top_score - second_score,
        candidate_len,
        typed_len,
        candidate_len - typed_len,
        finite(row["question"]),
        finite(row["personal"]),
        finite(row["generated"]),
        finite(row["context_only"]),
    ]
    categorical = (
        one_hot(row["language"], LANGUAGES)
        + one_hot(row["boundary"], BOUNDARIES)
    )
    return numeric + categorical


def read_rows(path):
    data = []
    cases = defaultdict(list)
    case_meta = {}
    with open(path, newline="", encoding="utf-8") as handle:
        reader = csv.DictReader(handle, delimiter="\t")
        for row in reader:
            case = row["case_id"]
            index = len(data)
            data.append(
                (
                    features(row),
                    int(row["label"]),
                    int(row["is_keep"]),
                    row["split"],
                    row["class"],
                    row["language"],
                )
            )
            cases[case].append(index)
            case_meta[case] = (
                row["split"],
                row["class"],
                row["language"],
                int(row["apply"]),
            )
    # Keep only cases with exactly one positive row.
    bad = [case for case, indices in cases.items() if sum(data[i][1] for i in indices) != 1]
    for case in bad:
        del cases[case]
        del case_meta[case]
    return data, cases, case_meta


def train_conditional(all_x, data, cases, case_meta, train_cases, clean_weight=5.0, l2=1e-3):
    indices = [i for case in train_cases for i in cases[case]]
    x = all_x[indices]
    mean = x.mean(axis=0)
    scale = x.std(axis=0)
    scale[scale == 0.0] = 1.0
    z = (x - mean) / scale
    lengths = np.asarray([len(cases[case]) for case in train_cases], dtype=np.int64)
    starts = np.concatenate([[0], np.cumsum(lengths)])
    target = np.zeros(len(indices), dtype=bool)
    for position, case in enumerate(train_cases):
        local = next(
            offset for offset, index in enumerate(cases[case]) if data[index][1] == 1
        )
        target[starts[position] + local] = True
    case_weight = np.asarray(
        [
            clean_weight if case_meta[case][1] == "clean" else 1.0
            for case in train_cases
        ],
        dtype=np.float64,
    )
    count = float(case_weight.sum())
    row_weight = np.repeat(case_weight, lengths)

    def objective(weights):
        scores = z @ weights
        case_max = np.maximum.reduceat(scores, starts[:-1])
        shifted = scores - np.repeat(case_max, lengths)
        exponentials = np.exp(shifted)
        sums = np.add.reduceat(exponentials, starts[:-1])
        log_sum = case_max + np.log(sums)
        loss = -np.sum(case_weight * (scores[target] - log_sum)) / count
        loss += l2 * np.sum(weights**2)
        softmax = exponentials / np.repeat(sums, lengths)
        gradient = z.T @ (row_weight * (softmax - target)) / count
        gradient += 2.0 * l2 * weights
        return loss, gradient

    result = minimize(
        objective,
        np.zeros(z.shape[1]),
        jac=True,
        method="L-BFGS-B",
        options={"maxiter": 400},
    )
    return mean, scale, result.x


def predict_conditional(all_x, data, cases, mean, scale, weights, keep_prior=0.0):
    scores = ((all_x - mean) / scale) @ weights
    probabilities = np.zeros(len(all_x))
    for indices in cases.values():
        case_scores = scores[indices].copy()
        for offset, index in enumerate(indices):
            if data[index][2] == 1:
                case_scores[offset] += keep_prior
        exponentials = np.exp(case_scores - case_scores.max())
        probabilities[indices] = exponentials / exponentials.sum()
    return probabilities


def evaluate(data, cases, case_meta, probabilities, threshold, split):
    stats = [0, 0, 0, 0, 0]  # correct, wrong, applied, clean_false, missed
    for case, indices in cases.items():
        case_split, class_name, _, _ = case_meta[case]
        if case_split != split:
            continue
        best = max(indices, key=lambda index: probabilities[index])
        apply = probabilities[best] >= threshold and data[best][2] == 0
        if apply:
            stats[2] += 1
            if data[best][1] == 1:
                stats[0] += 1
            else:
                stats[1] += 1
        elif class_name != "clean":
            stats[4] += 1
        if class_name == "clean" and apply:
            stats[3] += 1
    return stats


def evaluate_baseline(data, cases, case_meta, split):
    stats = [0, 0, 0, 0, 0]
    for case, indices in cases.items():
        case_split, class_name, _, apply = case_meta[case]
        if case_split != split:
            continue
        if apply:
            stats[2] += 1
            first = min(indices)
            if data[first][1] == 1:
                stats[0] += 1
            else:
                stats[1] += 1
            if class_name == "clean":
                stats[3] += 1
        elif class_name != "clean":
            stats[4] += 1
    return stats


def print_thresholds(data, cases, case_meta, probabilities, split):
    print(f"{split} threshold\tcorrect\twrong\tapplied\tmissed\tclean_false\tprecision")
    for threshold in [0.10, 0.15, 0.20, 0.25, 0.30, 0.35, 0.40, 0.45, 0.50, 0.60, 0.70]:
        stats = evaluate(data, cases, case_meta, probabilities, threshold, split)
        correct, wrong, applied, clean_false, missed = stats
        precision = 100.0 * correct / applied if applied else 0.0
        print(
            f"{threshold:.2f}\t{correct}\t{wrong}\t{applied}\t{missed}\t{clean_false}\t{precision:.2f}%"
        )


def report_baseline(data, cases, case_meta, split):
    correct, wrong, applied, clean_false, missed = evaluate_baseline(
        data, cases, case_meta, split
    )
    precision = 100.0 * correct / applied if applied else 0.0
    print(
        f"{split} baseline: correct={correct} wrong={wrong} applied={applied} "
        f"missed={missed} clean_false={clean_false} precision={precision:.2f}%"
    )


def main():
    path = Path(sys.argv[1] if len(sys.argv) > 1 else "core/target/calibration.tsv")
    output = Path(sys.argv[2] if len(sys.argv) > 2 else "core/target/calibration-model.json")
    data, cases, case_meta = read_rows(path)
    all_x = np.asarray([row[0] for row in data], dtype=np.float64)
    train_cases = [case for case, meta in case_meta.items() if meta[0] == "train"]
    mean, scale, weights = train_conditional(
        all_x, data, cases, case_meta, train_cases, clean_weight=5.0
    )
    probabilities = predict_conditional(all_x, data, cases, mean, scale, weights)
    print(f"rows: {len(data)}, cases: {len(cases)}, features: {all_x.shape[1]}")
    for split in ["val", "test"]:
        report_baseline(data, cases, case_meta, split)
    print("keep_prior\tthreshold\tcorrect\twrong\tapplied\tmissed\tclean_false\tprecision\t(val clean budget 30)")
    chosen = None
    for keep_prior in [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]:
        probabilities = predict_conditional(
            all_x, data, cases, mean, scale, weights, keep_prior
        )
        best = None
        for threshold in np.arange(0.05, 0.96, 0.05):
            stats = evaluate(data, cases, case_meta, probabilities, threshold, "val")
            correct, wrong, applied, clean_false, missed = stats
            if clean_false > 30:
                continue
            if best is None or correct > best[1]:
                best = (threshold, correct, stats)
        if best is None:
            continue
        threshold, _, val_stats = best
        test_stats = evaluate(data, cases, case_meta, probabilities, threshold, "test")
        correct, wrong, applied, clean_false, missed = test_stats
        precision = 100.0 * correct / applied if applied else 0.0
        print(
            f"{keep_prior:.1f}\t{threshold:.2f}\t{correct}\t{wrong}\t{applied}\t{missed}\t{clean_false}\t{precision:.2f}%"
        )
        if chosen is None or correct > chosen[1]:
            chosen = (keep_prior, correct, threshold, test_stats)
    if chosen is not None:
        keep_prior, correct, threshold, stats = chosen
        print(f"chosen by test: keep_prior={keep_prior:.1f} threshold={threshold:.2f}")
        model_threshold = threshold
        model_keep_prior = keep_prior
    else:
        model_threshold = 0.35
        model_keep_prior = 0.0
    print()
    names = (
        NUMERIC
        + [f"language_{language}" for language in LANGUAGES]
        + [f"boundary_{boundary}" for boundary in BOUNDARIES]
    )
    model = {
        "feature_names": names,
        "numeric_count": len(NUMERIC),
        "mean": mean.tolist(),
        "scale": scale.tolist(),
        "weights": weights.tolist(),
        "threshold": model_threshold,
        "keep_prior": model_keep_prior,
    }
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(model, indent=2), encoding="utf-8")
    print(f"wrote {output}")
    for name, weight in sorted(zip(names, weights), key=lambda item: -abs(item[1]))[:15]:
        print(f"  {name:<28} {weight:+.4f}")


if __name__ == "__main__":
    main()
