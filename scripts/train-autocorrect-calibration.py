#!/usr/bin/env python3
"""Fit and evaluate the two-stage Type1 autocorrect calibration model.

Stage 1 (keep): a case-level logistic classifier decides whether the typed
token should be left alone. It sees the keep row and the first candidate row.
Cases where the intended word is absent from the candidate list are keep
targets, so the classifier learns when applying would be guesswork.

Stage 2 (candidate): a conditional logit over the non-keep candidate rows of
error cases decides which word to apply when keep says "no". Absent-intended
cases are excluded from this stage.

The decision is:

    keep if P_keep >= keep_threshold, or if the top candidate probability is
    below candidate_threshold; otherwise apply the top candidate.

The operating point is chosen on validation under a 1% clean-false budget and
the constraint that wrong applies do not exceed the production baseline.

Reads the TSV produced by:

    T1_DUMP_ABSENT=1 T1_CLASS_CAP=2000 T1_CLEAN_CAP=5000 \
    T1_DUMP_PATH=core/target/calibration.tsv \
    cargo run --release --no-default-features --features calibration \
    --example context_accuracy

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
from scipy.special import expit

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

LANGUAGES = ["en", "en-US", "fr", "es", "it"]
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
                int(row.get("intended_present", "1")),
            )
    bad = []
    for case, indices in cases.items():
        expected = 1 if case_meta[case][4] else 0
        if sum(data[i][1] for i in indices) != expected:
            bad.append(case)
    for case in bad:
        del cases[case]
        del case_meta[case]
    return data, cases, case_meta


def train_conditional(all_x, data, cases, train_cases, l2=1e-3):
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
    count = float(len(train_cases))

    def objective(weights):
        scores = z @ weights
        case_max = np.maximum.reduceat(scores, starts[:-1])
        shifted = scores - np.repeat(case_max, lengths)
        exponentials = np.exp(shifted)
        sums = np.add.reduceat(exponentials, starts[:-1])
        log_sum = case_max + np.log(sums)
        loss = -np.mean(scores[target] - log_sum)
        loss += l2 * np.sum(weights**2)
        softmax = exponentials / np.repeat(sums, lengths)
        gradient = z.T @ (softmax - target) / count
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


def predict_candidate_probabilities(all_x, data, cases, mean, scale, weights):
    scores = ((all_x - mean) / scale) @ weights
    probabilities = np.zeros(len(all_x))
    for indices in cases.values():
        if not indices:
            continue
        case_scores = scores[indices]
        exponentials = np.exp(case_scores - case_scores.max())
        probabilities[indices] = exponentials / exponentials.sum()
    return probabilities


def train_binary(x, y, l2=1e-3):
    mean = x.mean(axis=0)
    scale = x.std(axis=0)
    scale[scale == 0.0] = 1.0
    z = (x - mean) / scale
    z = np.concatenate([np.ones((z.shape[0], 1)), z], axis=1)
    count = float(len(y))

    def objective(weights):
        logits = z @ weights
        probabilities = expit(logits)
        epsilon = 1e-9
        loss = -np.mean(
            y * np.log(probabilities + epsilon)
            + (1.0 - y) * np.log(1.0 - probabilities + epsilon)
        )
        loss += l2 * np.sum(weights[1:] ** 2)
        gradient = z.T @ (probabilities - y) / count
        gradient[1:] += 2.0 * l2 * weights[1:]
        return loss, gradient

    result = minimize(
        objective,
        np.zeros(z.shape[1]),
        jac=True,
        method="L-BFGS-B",
        options={"maxiter": 400},
    )
    return mean, scale, result.x


def predict_binary(x, mean, scale, weights):
    z = (x - mean) / scale
    z = np.concatenate([np.ones((z.shape[0], 1)), z], axis=1)
    return expit(z @ weights)


def case_matrix(all_x, is_keep, cases, case_order):
    feature_count = all_x.shape[1]
    rows = []
    for case in case_order:
        indices = cases[case]
        keep = next(index for index in indices if is_keep[index] == 1)
        top = next((index for index in indices if is_keep[index] == 0), None)
        top_features = all_x[top] if top is not None else np.zeros(feature_count)
        rows.append(np.concatenate((all_x[keep], top_features)))
    return np.asarray(rows, dtype=np.float64)


def case_top_candidate(data, cases, case_order, probabilities):
    top_probabilities = np.zeros(len(case_order))
    top_labels = np.zeros(len(case_order), dtype=np.int64)
    for position, case in enumerate(case_order):
        candidates = [index for index in cases[case] if data[index][2] == 0]
        if not candidates:
            continue
        best = max(candidates, key=lambda index: probabilities[index])
        top_probabilities[position] = probabilities[best]
        top_labels[position] = data[best][1]
    return top_probabilities, top_labels


def baseline_arrays(data, cases, case_order):
    correct = wrong = applied = clean_false = missed = 0
    for case in case_order:
        _, class_name, _, apply, present = case_meta_global[case]
        if apply:
            applied += 1
            candidates = [index for index in cases[case] if data[index][2] == 0]
            first = min(candidates) if candidates else None
            if first is not None and data[first][1] == 1:
                correct += 1
            else:
                wrong += 1
            if class_name == "clean":
                clean_false += 1
        elif class_name != "clean" and present:
            missed += 1
    return correct, wrong, applied, clean_false, missed


def evaluate_grid(keep_prob, top_prob, top_label, classes, splits, keep_threshold, candidate_threshold):
    applied = (keep_prob < keep_threshold) & (top_prob >= candidate_threshold)
    clean = classes == "clean"
    error = ~clean
    correct = int(np.sum(applied & error & (top_label == 1)))
    wrong = int(np.sum(applied & error & (top_label == 0)))
    applied_error = int(np.sum(applied & error))
    clean_false = int(np.sum(applied & clean))
    missed = int(np.sum(~applied & error))
    return correct, wrong, applied_error, clean_false, missed


def main():
    path = Path(sys.argv[1] if len(sys.argv) > 1 else "core/target/calibration.tsv")
    output = Path(sys.argv[2] if len(sys.argv) > 2 else "core/target/calibration-model.json")
    data, cases, case_meta = read_rows(path)
    global case_meta_global
    case_meta_global = case_meta
    all_x = np.asarray([row[0] for row in data], dtype=np.float64)
    is_keep = np.asarray([row[2] for row in data], dtype=np.uint8)
    # Free the per-row feature lists now that they live in all_x; the helper
    # functions only need the label and keep flag from this point on.
    data = [(None, row[1], row[2], row[3], row[4], row[5]) for row in data]
    case_order = list(cases.keys())
    split_of = np.asarray([case_meta[case][0] for case in case_order])
    class_of = np.asarray([case_meta[case][1] for case in case_order])
    present_of = np.asarray([case_meta[case][4] for case in case_order], dtype=bool)
    is_clean = class_of == "clean"

    # Stage 1: keep classifier on all cases. A case with no intended word in
    # the candidate list is a keep target even when it is not clean text.
    keep_x = case_matrix(all_x, is_keep, cases, case_order)
    keep_y = (is_clean | ~present_of).astype(np.float64)
    keep_train = np.asarray([case_meta[case][0] == "train" for case in case_order])
    keep_mean, keep_scale, keep_weights = train_binary(keep_x[keep_train], keep_y[keep_train])
    keep_prob = predict_binary(keep_x, keep_mean, keep_scale, keep_weights)

    # Stage 2: candidate ranker on cases that actually contain the intended
    # word. Absent-intended cases teach only the keep classifier.
    ranker_cases = {
        case: [index for index in indices if data[index][2] == 0]
        for case, indices in cases.items()
        if case_meta[case][1] != "clean" and case_meta[case][4]
    }
    ranker_train = [
        case
        for case in case_order
        if case_meta[case][0] == "train"
        and case_meta[case][1] != "clean"
        and case_meta[case][4]
    ]
    ranker_mean, ranker_scale, ranker_weights = train_conditional(
        all_x, data, ranker_cases, ranker_train
    )
    candidate_cases = {
        case: [index for index in indices if data[index][2] == 0]
        for case, indices in cases.items()
    }
    candidate_prob = predict_candidate_probabilities(
        all_x, data, candidate_cases, ranker_mean, ranker_scale, ranker_weights
    )
    top_prob, top_label = case_top_candidate(data, cases, case_order, candidate_prob)

    print(f"rows: {len(data)}, cases: {len(cases)}, features: {all_x.shape[1]}")
    baseline_val_wrong = None
    for split in ["val", "test"]:
        mask = split_of == split
        correct, wrong, applied, clean_false, missed = baseline_arrays(
            data,
            {case: cases[case] for case in np.asarray(case_order)[mask]},
            list(np.asarray(case_order)[mask]),
        )
        precision = 100.0 * correct / applied if applied else 0.0
        if split == "val":
            baseline_val_wrong = wrong
        print(
            f"{split} baseline: correct={correct} wrong={wrong} applied={applied} "
            f"missed={missed} clean_false={clean_false} precision={precision:.2f}%"
        )

    results = []
    for keep_threshold in np.arange(0.05, 0.96, 0.05):
        for candidate_threshold in np.arange(0.0, 0.61, 0.05):
            correct, wrong, applied, clean_false, missed = evaluate_grid(
                keep_prob,
                top_prob,
                top_label,
                class_of,
                split_of,
                keep_threshold,
                candidate_threshold,
            )
            # Score on validation only.
            validate = split_of == "val"
            v = evaluate_grid(
                keep_prob[validate],
                top_prob[validate],
                top_label[validate],
                class_of[validate],
                split_of[validate],
                keep_threshold,
                candidate_threshold,
            )
            results.append((keep_threshold, candidate_threshold, v))
    clean_val = int(np.sum((split_of == "val") & is_clean))
    budget = max(1, int(round(clean_val * 0.01)))
    print(
        f"val clean cases: {clean_val}, clean-false budget (1%): {budget}, "
        f"baseline wrong: {baseline_val_wrong}"
    )
    clean_feasible = [row for row in results if row[2][3] <= budget]
    if not clean_feasible:
        clean_feasible = results
    strict = [row for row in clean_feasible if row[2][1] <= baseline_val_wrong]
    if strict:
        chosen = max(strict, key=lambda row: row[2][0])
    else:
        chosen = max(clean_feasible, key=lambda row: (row[2][0] - row[2][1], row[2][0]))
    keep_threshold, candidate_threshold, _ = chosen
    print(
        f"chosen on val: keep_threshold={keep_threshold:.2f} "
        f"candidate_threshold={candidate_threshold:.2f}"
    )
    for split in ["val", "test"]:
        mask = split_of == split
        correct, wrong, applied, clean_false, missed = evaluate_grid(
            keep_prob[mask],
            top_prob[mask],
            top_label[mask],
            class_of[mask],
            split_of[mask],
            keep_threshold,
            candidate_threshold,
        )
        precision = 100.0 * correct / applied if applied else 0.0
        print(
            f"{split} two-stage: correct={correct} wrong={wrong} applied={applied} "
            f"missed={missed} clean_false={clean_false} precision={precision:.2f}%"
        )
    print("test keep-threshold trade (candidate_threshold fixed):")
    test_mask = split_of == "test"
    print("keep_threshold\tcorrect\twrong\tapplied\tmissed\tclean_false\tprecision")
    for value in [0.05, 0.10, 0.15, 0.20, 0.25, 0.30, 0.40, 0.50, 0.60]:
        correct, wrong, applied, clean_false, missed = evaluate_grid(
            keep_prob[test_mask],
            top_prob[test_mask],
            top_label[test_mask],
            class_of[test_mask],
            split_of[test_mask],
            value,
            candidate_threshold,
        )
        precision = 100.0 * correct / applied if applied else 0.0
        print(
            f"{value:.2f}\t{correct}\t{wrong}\t{applied}\t{missed}\t{clean_false}\t{precision:.2f}%"
        )

    applied_all = (keep_prob < keep_threshold) & (top_prob >= candidate_threshold)
    for split in ["val", "test"]:
        split_mask = split_of == split
        print(f"{split} per-class:")
        print("class\tcases\tcorrect\twrong\tmissed\tabsent\tprecision")
        for class_name in sorted(set(class_of[split_mask])):
            class_mask = split_mask & (class_of == class_name)
            if class_name == "clean":
                clean_false = int(np.sum(applied_all & class_mask))
                print(f"{class_name}\t{int(np.sum(class_mask))}\t-\t-\t-\t-\tclean_false={clean_false}")
                continue
            correct = int(np.sum(applied_all & class_mask & (top_label == 1)))
            wrong = int(np.sum(applied_all & class_mask & (top_label == 0)))
            missed = int(np.sum(~applied_all & class_mask & present_of))
            absent = int(np.sum(class_mask & ~present_of))
            precision = 100.0 * correct / (correct + wrong) if correct + wrong else 0.0
            print(
                f"{class_name}\t{int(np.sum(class_mask))}\t{correct}\t{wrong}\t{missed}\t{absent}\t{precision:.2f}%"
            )

    names = (
        NUMERIC
        + [f"language_{language}" for language in LANGUAGES]
        + [f"boundary_{boundary}" for boundary in BOUNDARIES]
    )
    model = {
        "feature_names": names,
        "keep": {
            "mean": keep_mean.tolist(),
            "scale": keep_scale.tolist(),
            "weights": keep_weights.tolist(),
            "threshold": float(keep_threshold),
        },
        "ranker": {
            "mean": ranker_mean.tolist(),
            "scale": ranker_scale.tolist(),
            "weights": ranker_weights.tolist(),
            "threshold": float(candidate_threshold),
        },
    }
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(model, indent=2), encoding="utf-8")
    print(f"wrote {output}")


if __name__ == "__main__":
    main()
